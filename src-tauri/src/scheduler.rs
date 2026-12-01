//! Collection scheduler.
//!
//! Spec §9: per-source rate limiting, one request per batch, backoff on
//! failure, no request storms. `collect_once` is the single implementation used
//! by both the background loop and the manual "refresh now" command, so the two
//! paths can never drift apart.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard};

use crate::alerts;
use crate::db::Database;
use crate::market::build_views;
use crate::models::AppSettings;
use crate::sources::{normalize, MarketDataAdapter, SinaAdapter, SourceRequest};
use crate::util::{local_date, now_ms};

/// Serializes collection passes and enforces the source's minimum request
/// interval. Both the background loop and the manual refresh go through
/// `collect_once`, so this single gate covers both paths.
pub struct RateGate {
    slot: AsyncMutex<()>,
    last: std::sync::Mutex<Option<Instant>>,
}

impl RateGate {
    pub const fn new() -> Self {
        Self {
            slot: AsyncMutex::const_new(()),
            last: std::sync::Mutex::new(None),
        }
    }

    /// Waits for the previous pass to finish, then for the remaining interval.
    pub async fn enter(&self, min_interval: Duration) -> MutexGuard<'_, ()> {
        let guard = self.slot.lock().await;
        let wait = {
            let last = self.last.lock().unwrap_or_else(|error| error.into_inner());
            last.map(|at| min_interval.saturating_sub(at.elapsed()))
        };
        if let Some(wait) = wait.filter(|value| !value.is_zero()) {
            tokio::time::sleep(wait).await;
        }
        if let Ok(mut last) = self.last.lock() {
            *last = Some(Instant::now());
        }
        guard
    }
}

static RATE_GATE: RateGate = RateGate::new();

/// Exponential-ish backoff with a hard ceiling, so a failing source cannot keep
/// the app in a tight retry loop.
pub fn backoff_secs(failures: u32, base: u64) -> u64 {
    if failures == 0 {
        return 0;
    }
    base.saturating_mul(failures.min(5) as u64).min(300)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotesPayload {
    pub quotes: Vec<crate::models::QuoteView>,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectorPayload {
    pub source_id: String,
    pub ok: bool,
    pub error: Option<String>,
    pub at_ms: i64,
    pub count: usize,
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(8))
            .user_agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
            )
            .build()
            .unwrap_or_default()
    })
}

/// One collection pass. Returns how many quotes were written.
pub async fn collect_once(
    app: &AppHandle,
    db: &Database,
    settings: &AppSettings,
) -> Result<usize, String> {
    if !settings.accept_unverified_license {
        return Err("未启用未核实许可的数据源".into());
    }
    let collectables = db.collectable().map_err(|e| e.message())?;
    if collectables.is_empty() {
        return Ok(0);
    }

    let requests: Vec<SourceRequest> = collectables
        .iter()
        .map(|c| SourceRequest {
            instrument_id: c.instrument_id.clone(),
            source_symbol: c.source_symbol.clone(),
            currency: c.currency.clone(),
            unit: c.unit.clone(),
            quote_type: c.quote_type.clone(),
        })
        .collect();

    let sina = SinaAdapter::default();
    let started = now_ms();

    // Hold the gate for the whole pass: a second caller cannot start a request
    // while this one is in flight, and the next one waits out the interval.
    let _gate = RATE_GATE
        .enter(Duration::from_secs(sina.min_poll_interval_secs().max(1)))
        .await;

    match sina.fetch_quotes(http_client(), &requests).await {
        Ok(raws) => {
            let fetched = now_ms();
            let mut touched = 0usize;
            // Instruments with a successful, timed quote from *this* pass. Only
            // these are eligible to fire or re-arm an alert.
            let mut fresh: HashSet<String> = HashSet::new();
            for raw in raws {
                let Some(request) = requests.iter().find(|r| r.source_symbol == raw.source_symbol)
                else {
                    continue;
                };
                let Some(quote) =
                    normalize(request, "sina", raw, fetched, sina.freshness_ttl_secs())
                else {
                    continue;
                };

                if let (Some(prev), Some(kind)) = (
                    quote.prev_close_text.as_deref(),
                    quote.prev_close_type.as_deref(),
                ) {
                    let date = local_date(quote.market_time_ms);
                    let _ = db.upsert_reference(
                        &quote.instrument_id,
                        &date,
                        prev,
                        kind,
                        "sina",
                        quote.market_time_ms,
                    );
                }

                match db.upsert_quote(&quote) {
                    Ok(_) => {
                        touched += 1;
                        fresh.insert(quote.instrument_id.clone());
                    }
                    Err(error) => {
                        tracing::warn!("quote write failed for {}: {error}", quote.instrument_id)
                    }
                }
            }

            let _ = db.mark_source_result("sina", true, None);
            let _ = db.record_run(
                "sina",
                started,
                now_ms(),
                requests.len() as i64,
                touched as i64,
                None,
                None,
            );

            if let Ok(instruments) = db.instruments() {
                if let Ok(views) = build_views(db, &instruments) {
                    let _ = app.emit(
                        "quotes:updated",
                        QuotesPayload {
                            quotes: views.clone(),
                            at_ms: now_ms(),
                        },
                    );
                    if let Err(error) = alerts::evaluate(db, app, &instruments, &views, &fresh) {
                        tracing::warn!("alert evaluation failed: {error}");
                    }
                }
            }
            let _ = app.emit(
                "collector:status",
                CollectorPayload {
                    source_id: "sina".into(),
                    ok: true,
                    error: None,
                    at_ms: now_ms(),
                    count: touched,
                },
            );
            Ok(touched)
        }
        Err(error) => {
            let code = error.code();
            let _ = db.mark_source_result("sina", false, Some(code));
            let _ = db.record_run(
                "sina",
                started,
                now_ms(),
                requests.len() as i64,
                0,
                Some(code),
                Some(&error.to_string()),
            );
            let _ = app.emit(
                "collector:status",
                CollectorPayload {
                    source_id: "sina".into(),
                    ok: false,
                    error: Some(format!("{code}: {error}")),
                    at_ms: now_ms(),
                    count: 0,
                },
            );
            Err(format!("{code}: {error}"))
        }
    }
}

pub struct Collector {
    stop: Arc<AtomicBool>,
}

impl Collector {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

pub fn spawn(
    app: AppHandle,
    db: Arc<Database>,
    settings: Arc<RwLock<AppSettings>>,
) -> Collector {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();

    tauri::async_runtime::spawn(async move {
        let mut consecutive_failures = 0u32;

        loop {
            if stop_flag.load(Ordering::SeqCst) {
                tracing::info!("collector stopped");
                return;
            }

            let snapshot = settings.read().map(|s| s.clone()).unwrap_or_default();

            if !snapshot.accept_unverified_license {
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }

            match collect_once(&app, &db, &snapshot).await {
                Ok(_) => consecutive_failures = 0,
                Err(_) => consecutive_failures = consecutive_failures.saturating_add(1),
            }

            let base = snapshot
                .poll_interval_secs
                .max(5)
                .clamp(5, 600);
            let backoff = backoff_secs(consecutive_failures, base);
            let wait = Duration::from_secs(base + backoff);
            let mut remaining = wait;
            while !stop_flag.load(Ordering::SeqCst) && !remaining.is_zero() {
                let step = remaining.min(Duration::from_millis(400));
                tokio::time::sleep(step).await;
                remaining = remaining.saturating_sub(step);
            }
        }
    });

    Collector { stop }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn t13_rate_gate_is_single_flight_and_enforces_interval() {
        let gate = Arc::new(RateGate::new());
        let interval = Duration::from_millis(120);
        let start = Instant::now();

        let first_gate = gate.clone();
        let first = tokio::spawn(async move {
            let guard = first_gate.enter(interval).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
            drop(guard);
        });
        tokio::time::sleep(Duration::from_millis(5)).await;

        let second_gate = gate.clone();
        let second = tokio::spawn(async move {
            let _guard = second_gate.enter(interval).await;
            Instant::now()
        });

        first.await.unwrap();
        let entered = second.await.unwrap();
        assert!(
            entered.duration_since(start) >= interval - Duration::from_millis(10),
            "second pass entered after {:?}, expected >= {:?}",
            entered.duration_since(start),
            interval
        );
    }

    #[test]
    fn t14_backoff_is_capped_and_zero_after_success() {
        assert_eq!(backoff_secs(0, 10), 0);
        assert_eq!(backoff_secs(1, 10), 10);
        assert_eq!(backoff_secs(3, 10), 30);
        assert_eq!(backoff_secs(9, 10), 50, "failures cap at five steps");
        assert_eq!(backoff_secs(100, 10), 50);
        assert_eq!(backoff_secs(5, 600), 300, "hard ceiling is 300s");
    }
}

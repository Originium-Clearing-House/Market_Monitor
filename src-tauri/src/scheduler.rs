//! Collection scheduler.
//!
//! Spec §9: per-source rate limiting, one request per batch, backoff on
//! failure, no request storms. `collect_once` is the single implementation used
//! by both the background loop and the manual "refresh now" command, so the two
//! paths can never drift apart.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::alerts;
use crate::db::Database;
use crate::market::build_views;
use crate::models::AppSettings;
use crate::sources::{normalize, MarketDataAdapter, SinaAdapter, SourceRequest};
use crate::util::{local_date, now_ms};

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

    match sina.fetch_quotes(http_client(), &requests).await {
        Ok(raws) => {
            let fetched = now_ms();
            let mut touched = 0usize;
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
                    Ok(_) => touched += 1,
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
                    if let Err(error) = alerts::evaluate(db, app, &instruments, &views) {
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
            let backoff = if consecutive_failures == 0 {
                0
            } else {
                (consecutive_failures.min(5) as u64) * base
            };
            let wait = Duration::from_secs(base + backoff.min(300));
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

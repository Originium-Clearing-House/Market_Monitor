//! Local bar aggregation.
//!
//! No source we have been able to verify provides a licensed native K-line
//! series, so every bar here is marked `local`: it is aggregated from the
//! quotes this application actually observed (spec §5.2). Gaps stay gaps —
//! nothing is forward-filled.

use rust_decimal::Decimal;

use crate::db::{as_decimal, Database};
use crate::errors::AppResult;
use crate::models::Bar;
use crate::util::{bucket_start, canonical_timeframe, timeframe_secs};

pub const MAX_BARS: usize = 4000;

pub fn bars(
    db: &Database,
    instrument_id: &str,
    source_id: &str,
    timeframe: &str,
    from_ms: i64,
    to_ms: i64,
) -> AppResult<Vec<Bar>> {
    let Some(tf) = canonical_timeframe(timeframe) else {
        return Ok(Vec::new());
    };
    let rows = db.quotes_between(instrument_id, source_id, from_ms, to_ms)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    if tf == "tick" {
        let mut out: Vec<Bar> = rows
            .into_iter()
            .filter_map(|(ms, price, volume)| {
                let value = as_decimal(&price)?;
                Some(Bar {
                    time_ms: ms,
                    open: value.to_string(),
                    high: value.to_string(),
                    low: value.to_string(),
                    close: value.to_string(),
                    volume,
                    bar_origin: "local".into(),
                })
            })
            .collect();
        if out.len() > MAX_BARS {
            out.drain(0..out.len() - MAX_BARS);
        }
        return Ok(out);
    }

    let Some(_secs) = timeframe_secs(tf) else {
        return Ok(Vec::new());
    };

    let mut out: Vec<Bar> = Vec::new();
    let mut current_bucket: Option<i64> = None;
    let mut open = Decimal::ZERO;
    let mut high = Decimal::ZERO;
    let mut low = Decimal::ZERO;
    let mut close = Decimal::ZERO;
    let mut volume_total = Decimal::ZERO;
    let mut volume_seen = false;
    let mut volume_complete = true;
    // The source reports a *cumulative* day volume. Summing the snapshots would
    // multiply the real turnover, so only the increment is added.
    let mut last_cumulative: Option<Decimal> = None;

    for (ms, price_text, volume_text) in rows {
        let Some(price) = as_decimal(&price_text) else {
            continue;
        };
        let bucket = bucket_start(ms, tf);
        if current_bucket != Some(bucket) {
            if let Some(prev) = current_bucket {
                out.push(Bar {
                    time_ms: prev,
                    open: open.to_string(),
                    high: high.to_string(),
                    low: low.to_string(),
                    close: close.to_string(),
                    volume: if volume_seen && volume_complete {
                        Some(volume_total.to_string())
                    } else {
                        None
                    },
                    bar_origin: "local".into(),
                });
            }
            current_bucket = Some(bucket);
            open = price;
            high = price;
            low = price;
            close = price;
            volume_total = Decimal::ZERO;
            volume_seen = false;
            volume_complete = true;
        } else {
            if price > high {
                high = price;
            }
            if price < low {
                low = price;
            }
            close = price;
        }
        match volume_text.as_deref().and_then(as_decimal) {
            Some(value) => {
                volume_seen = true;
                let delta = match last_cumulative {
                    // Monotonic cumulative counter: the difference is the new
                    // turnover in this interval.
                    Some(previous) if value >= previous => value - previous,
                    // A drop means a new session (or a reset); the reported
                    // value is then the turnover since that reset.
                    Some(_) => value,
                    // First observation: the baseline is unknown, so do not
                    // invent it as turnover.
                    None => Decimal::ZERO,
                };
                volume_total += delta;
                last_cumulative = Some(value);
            }
            // One missing sample makes the whole interval's delta unprovable.
            None => volume_complete = false,
        }
    }
    if let Some(prev) = current_bucket {
        out.push(Bar {
            time_ms: prev,
            open: open.to_string(),
            high: high.to_string(),
            low: low.to_string(),
            close: close.to_string(),
            volume: if volume_seen && volume_complete {
                Some(volume_total.to_string())
            } else {
                None
            },
            bar_origin: "local".into(),
        });
    }

    if out.len() > MAX_BARS {
        out.drain(0..out.len() - MAX_BARS);
    }
    Ok(out)
}

/// Range that a timeframe should look back by default, in milliseconds.
pub fn default_lookback_ms(timeframe: &str) -> i64 {
    match timeframe {
        "1m" => 6 * 3_600_000,
        "5m" => 24 * 3_600_000,
        "15m" => 3 * 86_400_000,
        "1h" => 7 * 86_400_000,
        "1d" => 180 * 86_400_000,
        "1w" => 730 * 86_400_000,
        "1M" => 3650 * 86_400_000,
        _ => 24 * 3_600_000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::NormalizedQuote;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "btmm-ds03-{tag}-{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn quote(at: i64, volume: Option<&str>) -> NormalizedQuote {
        NormalizedQuote {
            instrument_id: "xauusd".into(),
            source_id: "sina".into(),
            market_time_ms: at,
            fetched_at_ms: at,
            price_text: "2000".into(),
            currency: "CNY".into(),
            unit: "吨".into(),
            bid_text: None,
            ask_text: None,
            volume_text: volume.map(|value| value.to_string()),
            open_text: None,
            high_text: None,
            low_text: None,
            quote_type: "spot".into(),
            data_status: "UPDATED_UNVERIFIED".into(),
            declared_delay_secs: None,
            raw_hash: format!("hash-{at}"),
            raw_payload: None,
            prev_close_text: None,
            prev_close_type: None,
            source_name: None,
        }
    }

    #[test]
    fn t16_cumulative_volume_is_differenced_not_summed() {
        let temp = TempDir::new("t16a");
        let db = Database::open(&temp.path().join("bars.db")).unwrap();
        let base = 1_700_000_000_000i64;
        for (offset, volume) in [(0i64, "100"), (1_000, "110"), (2_000, "120")] {
            db.upsert_quote(&quote(base + offset, Some(volume))).unwrap();
        }

        let out = bars(&db, "xauusd", "sina", "1m", base - 60_000, base + 60_000).unwrap();
        assert_eq!(out.len(), 1, "three ticks in one minute are one bar");
        assert_eq!(
            out[0].volume.as_deref(),
            Some("20"),
            "100 -> 110 -> 120 adds 20, not 330"
        );
    }

    #[test]
    fn t16_daily_reset_does_not_produce_negative_or_duplicated_volume() {
        let temp = TempDir::new("t16b");
        let db = Database::open(&temp.path().join("bars.db")).unwrap();
        let base = 1_700_000_000_000i64;
        db.upsert_quote(&quote(base, Some("100"))).unwrap();
        db.upsert_quote(&quote(base + 1_000, Some("120"))).unwrap();
        let next_day = base + 86_400_000;
        db.upsert_quote(&quote(next_day, Some("5"))).unwrap();

        let out = bars(
            &db,
            "xauusd",
            "sina",
            "1d",
            base - 60_000,
            next_day + 60_000,
        )
        .unwrap();
        assert_eq!(out.len(), 2, "two local days");
        assert_eq!(out[0].volume.as_deref(), Some("20"));
        assert_eq!(
            out[1].volume.as_deref(),
            Some("5"),
            "a counter drop starts a new session at the reported value"
        );
    }

    #[test]
    fn t16_missing_volume_sample_yields_no_volume() {
        let temp = TempDir::new("t16c");
        let db = Database::open(&temp.path().join("bars.db")).unwrap();
        let base = 1_700_000_000_000i64;
        db.upsert_quote(&quote(base, Some("100"))).unwrap();
        db.upsert_quote(&quote(base + 1_000, None)).unwrap();
        db.upsert_quote(&quote(base + 2_000, Some("120"))).unwrap();

        let out = bars(&db, "xauusd", "sina", "1m", base - 60_000, base + 60_000).unwrap();
        assert_eq!(out.len(), 1);
        assert!(
            out[0].volume.is_none(),
            "a gap makes the delta unprovable, so it must not be shown"
        );
    }
}

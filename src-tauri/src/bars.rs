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
    let mut has_volume = false;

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
                    volume: if has_volume {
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
            has_volume = false;
        } else {
            if price > high {
                high = price;
            }
            if price < low {
                low = price;
            }
            close = price;
        }
        if let Some(v) = volume_text.as_deref().and_then(as_decimal) {
            volume_total += v;
            has_volume = true;
        }
    }
    if let Some(prev) = current_bucket {
        out.push(Bar {
            time_ms: prev,
            open: open.to_string(),
            high: high.to_string(),
            low: low.to_string(),
            close: close.to_string(),
            volume: if has_volume {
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

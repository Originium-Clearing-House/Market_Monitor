//! Time / decimal / hashing helpers shared by the collector pipeline.

use chrono::{DateTime, Datelike, Local, TimeZone, Utc};
use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn to_local(ms: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Local::now)
}

/// `YYYY-MM-DD` in the machine's local timezone (the market calendar is local
/// for the CN instruments; OPEN-MKT-01 is still unanswered, so this is recorded
/// as a local-observation rule, not an exchange calendar).
pub fn local_date(ms: i64) -> String {
    let d = to_local(ms);
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

pub fn parse_decimal(text: &str) -> Option<Decimal> {
    let trimmed = text.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    Decimal::from_str_exact(trimmed)
        .or_else(|_| Decimal::from_str(trimmed))
        .ok()
}

pub fn dec_to_text(value: Decimal) -> String {
    value.normalize().to_string()
}

/// FNV-1a over the normalized payload: a deterministic fingerprint that does
/// not depend on fetch time or on unrelated whitespace.
pub fn fingerprint(parts: &[&str]) -> String {
    let mut hasher = DefaultHasher::new();
    for part in parts {
        part.hash(&mut hasher);
        0x1fu8.hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

pub fn sha_like(payload: &str) -> String {
    fingerprint(&[payload])
}

/// Normalize a timeframe token to the canonical storage key.
pub fn canonical_timeframe(raw: &str) -> Option<&'static str> {
    match raw {
        "1m" | "1min" => Some("1m"),
        "5m" => Some("5m"),
        "15m" => Some("15m"),
        "1h" => Some("1h"),
        "1d" | "1D" => Some("1d"),
        "1w" => Some("1w"),
        "1M" | "1mon" => Some("1M"),
        "tick" | "line" => Some("tick"),
        _ => None,
    }
}

pub fn timeframe_secs(tf: &str) -> Option<i64> {
    match tf {
        "1m" => Some(60),
        "5m" => Some(300),
        "15m" => Some(900),
        "1h" => Some(3600),
        "1d" => Some(86_400),
        "1w" => Some(604_800),
        "1M" => Some(2_592_000),
        _ => None,
    }
}

/// Floor a millisecond timestamp to the start of its bucket, using UTC buckets
/// for intraday frames and local-calendar buckets for daily and above.
pub fn bucket_start(ms: i64, tf: &str) -> i64 {
    match tf {
        "1d" | "1w" | "1M" => {
            let local = to_local(ms);
            let date = local.date_naive();
            let midnight = local
                .timezone()
                .from_local_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"));
            midnight
                .single()
                .map(|d| d.timestamp_millis())
                .unwrap_or(ms)
        }
        _ => {
            let secs = timeframe_secs(tf).unwrap_or(60);
            let step = secs * 1000;
            ms.div_euclid(step) * step
        }
    }
}

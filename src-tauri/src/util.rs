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

/// Floor a millisecond timestamp to the start of its bucket.
///
/// Intraday frames use UTC-aligned steps. Daily, weekly and monthly frames use
/// *local calendar* boundaries — Monday for weeks, the 1st for months — because
/// the source is a local observation, not an exchange calendar (OPEN-MKT-01).
/// The previous implementation floored week and month to midnight, so every
/// "weekly" bar was really one day.
pub fn bucket_start(ms: i64, tf: &str) -> i64 {
    match tf {
        "1d" => local_midnight(to_local(ms).date_naive()),
        "1w" => {
            let local = to_local(ms);
            let date = local.date_naive();
            let monday = date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64);
            local_midnight(monday)
        }
        "1M" => {
            let local = to_local(ms);
            let first = chrono::NaiveDate::from_ymd_opt(local.year(), local.month(), 1)
                .unwrap_or_else(|| local.date_naive());
            local_midnight(first)
        }
        _ => {
            let secs = timeframe_secs(tf).unwrap_or(60);
            let step = secs * 1000;
            ms.div_euclid(step) * step
        }
    }
}

fn local_midnight(date: chrono::NaiveDate) -> i64 {
    Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"))
        .earliest()
        .map(|value| value.timestamp_millis())
        .unwrap_or_else(|| {
            // A DST gap can make local midnight nonexistent; fall back to a UTC
            // anchor rather than to zero (which would collapse all buckets).
            Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"))
                .timestamp_millis()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u32, day: u32, hour: u32) -> i64 {
        Local
            .with_ymd_and_hms(year, month, day, hour, 0, 0)
            .single()
            .expect("valid local time")
            .timestamp_millis()
    }

    #[test]
    fn t15_week_buckets_span_days_and_split_at_monday() {
        // 2026-11-30 is a Monday.
        let monday = at(2026, 11, 30, 9);
        let tuesday = at(2026, 12, 1, 10);
        let sunday = at(2026, 12, 6, 23);
        let next_monday = at(2026, 12, 7, 0);

        assert_eq!(bucket_start(monday, "1w"), bucket_start(tuesday, "1w"));
        assert_eq!(bucket_start(tuesday, "1w"), bucket_start(sunday, "1w"));
        assert_ne!(bucket_start(sunday, "1w"), bucket_start(next_monday, "1w"));
        // A weekly bucket is not the same as a daily one (Monday's own bucket
        // legitimately coincides with its week start, so compare a Tuesday).
        assert_ne!(bucket_start(tuesday, "1w"), bucket_start(tuesday, "1d"));
    }

    #[test]
    fn t15_month_buckets_span_days_and_handle_leap_and_year_rollover() {
        let dec_first = at(2026, 12, 1, 0);
        let dec_last = at(2026, 12, 31, 23);
        let jan_first = at(2027, 1, 1, 0);
        assert_eq!(bucket_start(dec_first, "1M"), bucket_start(dec_last, "1M"));
        assert_ne!(bucket_start(dec_last, "1M"), bucket_start(jan_first, "1M"));

        // 2028 is a leap year: Feb 29 belongs to the same month as Feb 1.
        let feb_first = at(2028, 2, 1, 0);
        let feb_29 = at(2028, 2, 29, 12);
        let mar_first = at(2028, 3, 1, 0);
        assert_eq!(bucket_start(feb_first, "1M"), bucket_start(feb_29, "1M"));
        assert_ne!(bucket_start(feb_29, "1M"), bucket_start(mar_first, "1M"));

        // A month is not a fixed 30 days.
        assert_ne!(
            bucket_start(at(2026, 1, 1, 0), "1M"),
            bucket_start(at(2026, 2, 1, 0), "1M")
        );
    }
}

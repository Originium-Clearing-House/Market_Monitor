//! Quote view assembly: latest row + reference price -> display-ready numbers.
//!
//! Every derived number carries the reference type that produced it, so the UI
//! can label "参考：昨结算" instead of pretending it is an exchange close
//! (spec §4.2).

use rust_decimal::Decimal;

use crate::db::{as_decimal, Database, QuoteRow};
use crate::errors::AppResult;
use crate::models::{FxSpread, Instrument, QuoteView};
use crate::util::now_ms;

/// True when the quote's market timestamp is older than the source's TTL.
///
/// This is deliberately recomputed from the clock on each read: a stored
/// `UPDATED_UNVERIFIED` row from yesterday must not keep looking fresh.
pub fn is_stale(market_time_ms: i64, stale_after_secs: i64, now_ms: i64) -> bool {
    now_ms - market_time_ms > stale_after_secs.max(1) * 1000
}

pub fn view_for(
    db: &Database,
    instrument: &Instrument,
    row: &QuoteRow,
    stale_after_secs: i64,
) -> AppResult<QuoteView> {
    let reference = db.latest_reference(&instrument.instrument_id)?;
    let (reference_price, reference_type) = match reference {
        Some((_date, price, ref_type)) => (Some(price), Some(ref_type)),
        None => (None, None),
    };

    let price = as_decimal(&row.price);
    let ref_dec = reference_price.as_deref().and_then(as_decimal);

    let (change, change_pct) = match (price, ref_dec) {
        (Some(p), Some(r)) if r > Decimal::ZERO => {
            let diff = p - r;
            let pct = diff / r * Decimal::from(100);
            (
                Some(format_dec(diff, instrument.price_scale)),
                Some(format_dec(pct, 2)),
            )
        }
        _ => (None, None),
    };

    // Staleness is recomputed on every read. The stored status only describes
    // the moment the row was written; a feed that died an hour ago must not keep
    // showing a fresh badge (or feed the alert engine).
    let age_ms = now_ms() - row.market_time_ms;
    let data_status = if is_stale(row.market_time_ms, stale_after_secs, now_ms()) {
        "STALE".to_string()
    } else {
        row.data_status.clone()
    };

    Ok(QuoteView {
        instrument_id: row.instrument_id.clone(),
        source_id: row.source_id.clone(),
        market_time_ms: row.market_time_ms,
        fetched_at_ms: row.fetched_at_ms,
        price: format_dec(price.unwrap_or_default(), instrument.price_scale),
        currency: row.currency.clone(),
        unit: row.unit.clone(),
        quote_type: row.quote_type.clone(),
        data_status,
        bid: row.bid.clone().map(|v| format_dec_str(&v, instrument.price_scale)),
        ask: row.ask.clone().map(|v| format_dec_str(&v, instrument.price_scale)),
        volume: row.volume.clone(),
        open: row.open_price.clone().map(|v| format_dec_str(&v, instrument.price_scale)),
        high: row.high_price.clone().map(|v| format_dec_str(&v, instrument.price_scale)),
        low: row.low_price.clone().map(|v| format_dec_str(&v, instrument.price_scale)),
        reference_price,
        reference_type,
        change,
        change_pct,
        age_ms,
        stale_after_secs,
    })
}

pub fn build_views(db: &Database, instruments: &[Instrument]) -> AppResult<Vec<QuoteView>> {
    let mut out = Vec::new();
    for instrument in instruments {
        let Some(source_id) = instrument.source_id.as_deref() else {
            continue;
        };
        if let Some(row) = db.latest_quote(&instrument.instrument_id, source_id)? {
            let ttl = db.freshness_ttl_for(source_id)?;
            out.push(view_for(db, instrument, &row, ttl)?);
        }
    }
    Ok(out)
}

pub fn fx_spread(db: &Database, instruments: &[Instrument], window_secs: u64) -> AppResult<FxSpread> {
    let find = |id: &str| instruments.iter().find(|i| i.instrument_id == id);
    let onshore = find("usdcny");
    let offshore = find("usdcnh");
    let mut result = FxSpread {
        onshore_instrument_id: "usdcny".into(),
        offshore_instrument_id: "usdcnh".into(),
        onshore_price: None,
        offshore_price: None,
        spread: None,
        synchronized: false,
        time_diff_ms: None,
        window_ms: (window_secs as i64) * 1000,
        status: "UNAVAILABLE".into(),
    };

    let (Some(on), Some(off)) = (onshore, offshore) else {
        return Ok(result);
    };
    let (Some(on_src), Some(off_src)) = (on.source_id.as_deref(), off.source_id.as_deref()) else {
        return Ok(result);
    };
    let on_row = db.latest_quote("usdcny", on_src)?;
    let off_row = db.latest_quote("usdcnh", off_src)?;
    let (Some(on_row), Some(off_row)) = (on_row, off_row) else {
        return Ok(result);
    };

    result.onshore_price = Some(format_dec_str(&on_row.price, 4));
    result.offshore_price = Some(format_dec_str(&off_row.price, 4));

    let diff = (off_row.market_time_ms - on_row.market_time_ms).abs();
    result.time_diff_ms = Some(diff);

    // A spread is only meaningful when both legs are fresh and close in time.
    // Showing a number across a closed session or a dead feed would present an
    // arbitrage that does not exist.
    let now = now_ms();
    let on_fresh = !is_stale(on_row.market_time_ms, db.freshness_ttl_for(&on_row.source_id)?, now);
    let off_fresh = !is_stale(
        off_row.market_time_ms,
        db.freshness_ttl_for(&off_row.source_id)?,
        now,
    );
    result.synchronized = diff <= result.window_ms && on_fresh && off_fresh;

    if result.synchronized {
        if let (Some(on_p), Some(off_p)) = (as_decimal(&on_row.price), as_decimal(&off_row.price)) {
            result.spread = Some(format_dec(off_p - on_p, 4));
        }
    }
    result.status = if !on_fresh || !off_fresh {
        "STALE".into()
    } else if result.synchronized {
        "SYNCED".into()
    } else {
        "UNSYNCED".into()
    };
    Ok(result)
}

pub fn format_dec(value: Decimal, scale: i64) -> String {
    let dp = scale.clamp(0, 8) as u32;
    let rounded = value.round_dp(dp);
    let mut text = rounded.to_string();
    if dp > 0 {
        let dot = text.find('.');
        let decimals = dot.map(|d| text.len() - d - 1).unwrap_or(0);
        if decimals < dp as usize {
            if dot.is_none() {
                text.push('.');
            }
            for _ in decimals..dp as usize {
                text.push('0');
            }
        }
    }
    text
}

fn format_dec_str(text: &str, scale: i64) -> String {
    match as_decimal(text) {
        Some(value) => format_dec(value, scale),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::NormalizedQuote;

    #[test]
    fn t10_old_unverified_quote_is_stale_on_read() {
        let now = 1_700_000_000_000;
        assert!(
            is_stale(now - 86_400_000, 90, now),
            "a day-old UPDATED_UNVERIFIED row must read as STALE"
        );
        assert!(is_stale(now - 120_000, 90, now));
        assert!(!is_stale(now - 30_000, 90, now));
        // A small clock skew into the future is not staleness.
        assert!(!is_stale(now + 1_000, 90, now));
        // TTL is never treated as zero.
        assert!(!is_stale(now - 500, 0, now));
    }

    fn fx_quote(id: &str, at: i64, price: &str) -> NormalizedQuote {
        NormalizedQuote {
            instrument_id: id.into(),
            source_id: "sina".into(),
            market_time_ms: at,
            fetched_at_ms: at,
            price_text: price.into(),
            currency: "CNY".into(),
            unit: "1美元".into(),
            bid_text: None,
            ask_text: None,
            volume_text: None,
            open_text: None,
            high_text: None,
            low_text: None,
            quote_type: "fx".into(),
            data_status: "UPDATED_UNVERIFIED".into(),
            declared_delay_secs: None,
            raw_hash: format!("fx-{id}-{at}"),
            raw_payload: None,
            prev_close_text: None,
            prev_close_type: None,
            source_name: None,
        }
    }

    fn fx_case(tag: &str) -> (std::path::PathBuf, Database) {
        let dir = std::env::temp_dir().join(format!("btmm-ds03-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(&dir.join("fx.db")).unwrap();
        (dir, db)
    }

    #[test]
    fn t17_fx_spread_requires_both_legs_fresh_and_in_window() {
        let (dir, db) = fx_case("t17a");
        let instruments = db.instruments().unwrap();
        let now = now_ms();

        db.upsert_quote(&fx_quote("usdcny", now, "7.1000")).unwrap();
        db.upsert_quote(&fx_quote("usdcnh", now - 1_000, "7.1200"))
            .unwrap();
        let synced = fx_spread(&db, &instruments, 60).unwrap();
        assert_eq!(synced.status, "SYNCED");
        assert_eq!(synced.spread.as_deref(), Some("0.0200"));

        // Outside the window but still fresh: both prices stay visible and the
        // spread is withheld.
        let (dir2, db2) = fx_case("t17b");
        let instruments2 = db2.instruments().unwrap();
        db2.upsert_quote(&fx_quote("usdcny", now, "7.1000")).unwrap();
        db2.upsert_quote(&fx_quote("usdcnh", now - 2_000, "7.1200"))
            .unwrap();
        let unsynced = fx_spread(&db2, &instruments2, 1).unwrap();
        assert_eq!(unsynced.status, "UNSYNCED");
        assert!(unsynced.onshore_price.is_some());
        assert!(unsynced.offshore_price.is_some());
        assert!(
            unsynced.spread.is_none(),
            "a stale window must not show a spread"
        );

        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }

    #[test]
    fn t17_fx_stale_or_missing_leg_shows_no_spread() {
        let (dir, db) = fx_case("t17b");
        let instruments = db.instruments().unwrap();
        let now = now_ms();

        // One leg is a day old: both timestamps differ, and the row is stale.
        db.upsert_quote(&fx_quote("usdcny", now, "7.1000")).unwrap();
        db.upsert_quote(&fx_quote("usdcnh", now - 86_400_000, "7.1200"))
            .unwrap();
        let stale = fx_spread(&db, &instruments, 60).unwrap();
        assert_eq!(stale.status, "STALE");
        assert!(stale.spread.is_none());

        // Missing leg: unavailable rather than a half-computed number.
        let (dir2, db2) = fx_case("t17c");
        let instruments2 = db2.instruments().unwrap();
        db2.upsert_quote(&fx_quote("usdcny", now, "7.1000")).unwrap();
        let missing = fx_spread(&db2, &instruments2, 60).unwrap();
        assert_eq!(missing.status, "UNAVAILABLE");
        assert!(missing.spread.is_none());
        assert!(missing.offshore_price.is_none());

        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }
}



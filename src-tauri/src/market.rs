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
    result.synchronized = diff <= result.window_ms;

    if let (Some(on_p), Some(off_p)) = (as_decimal(&on_row.price), as_decimal(&off_row.price)) {
        result.spread = Some(format_dec(off_p - on_p, 4));
    }
    result.status = if result.synchronized {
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
}



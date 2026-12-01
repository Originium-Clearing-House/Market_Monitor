//! Alert state machine (spec §6.3).
//!
//! Armed -> triggered once while the condition holds; re-armed only after the
//! condition returns to normal. Stale/error quotes never fire and never re-arm,
//! so a dead feed cannot silently consume a rule.

use std::collections::HashSet;

use rust_decimal::Decimal;
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

use crate::db::as_decimal;
use crate::db::Database;
use crate::errors::AppResult;
use crate::models::{AlertEvent, Instrument, QuoteView};
use crate::util::now_ms;

/// Pure predicate so the state machine can be tested without a Tauri handle.
pub fn condition_met(
    kind: &str,
    threshold: Decimal,
    price: Decimal,
    change: Option<Decimal>,
    change_pct: Option<Decimal>,
) -> Option<bool> {
    match kind {
        "price_above" => Some(price > threshold),
        "price_below" => Some(price < threshold),
        "change_amount_up" => change.map(|c| c > threshold),
        "change_amount_down" => change.map(|c| c < -threshold),
        "change_pct_up" => change_pct.map(|c| c > threshold),
        "change_pct_down" => change_pct.map(|c| c < -threshold),
        _ => None,
    }
}

/// A rule may fire or re-arm only when its instrument produced a successful,
/// timed, still-fresh quote in this pass. Anything else is left untouched.
pub fn may_evaluate(fresh: &HashSet<String>, instrument_id: &str, data_status: &str) -> bool {
    fresh.contains(instrument_id) && data_status == "UPDATED_UNVERIFIED"
}

pub fn evaluate(
    db: &Database,
    app: &AppHandle,
    instruments: &[Instrument],
    quotes: &[QuoteView],
    fresh: &HashSet<String>,
) -> AppResult<Vec<AlertEvent>> {
    let rules = db.alert_rules(None)?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let name_of = |id: &str| {
        instruments
            .iter()
            .find(|i| i.instrument_id == id)
            .map(|i| i.display_name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let mut fired = Vec::new();

    for rule in rules {
        if !rule.enabled {
            continue;
        }
        // Only instruments with a successful, timed, still-fresh quote from this
        // pass may fire or re-arm. A missing/disabled/stale instrument must not
        // consume the rule, and its old row must never be treated as "now".
        if !fresh.contains(&rule.instrument_id) {
            continue;
        }
        let Some(quote) = quotes.iter().find(|q| q.instrument_id == rule.instrument_id) else {
            continue;
        };
        if !may_evaluate(fresh, &rule.instrument_id, &quote.data_status) {
            continue;
        }
        let threshold = match as_decimal(&rule.threshold) {
            Some(v) => v,
            None => continue,
        };
        let price = match as_decimal(&quote.price) {
            Some(v) => v,
            None => continue,
        };
        let change = quote.change.as_deref().and_then(as_decimal);
        let change_pct = quote.change_pct.as_deref().and_then(as_decimal);

        let condition = match condition_met(
            &rule.kind,
            threshold,
            price,
            change,
            change_pct,
        ) {
            Some(value) => value,
            None => continue,
        };

        if condition && rule.armed {
            let mut event = AlertEvent {
                event_id: uuid::Uuid::new_v4().to_string(),
                rule_id: rule.rule_id.clone(),
                instrument_id: rule.instrument_id.clone(),
                kind: rule.kind.clone(),
                threshold: rule.threshold.clone(),
                trigger_price: quote.price.clone(),
                trigger_time_ms: now_ms(),
                rule_state: "TRIGGERED".into(),
                notified: false,
                notify_error: None,
                notify_result: None,
                acknowledged: false,
                quote_time_ms: Some(quote.market_time_ms),
                source_id: Some(quote.source_id.clone()),
                created_at_ms: now_ms(),
            };
            db.insert_alert_event(&event)?;
            db.update_alert_state(&rule.rule_id, false, Some(event.trigger_time_ms))?;

            let title = format!("{} 触发预警", name_of(&rule.instrument_id));
            let body = format!(
                "{}\n当前价 {} {}\n规则 {} {}\n报价时间 {}",
                rule.note.clone().unwrap_or_else(|| rule.kind.clone()),
                quote.price,
                quote.unit,
                rule.kind,
                rule.threshold,
                crate::util::to_local(quote.market_time_ms)
                    .format("%Y-%m-%d %H:%M:%S")
            );
            let notify_result = app
                .notification()
                .builder()
                .title(&title)
                .body(&body)
                .show();
            // A suppressed toast still reports success, so the outcome combines
            // the API result with the shell state observed *now*.
            let notify_state = crate::notify_state::query();
            let (result, error_text): (&str, Option<String>) = match &notify_result {
                Ok(()) => match notify_state.verdict.as_str() {
                    "allowed" => ("accepted", None),
                    "restricted" => ("suppressed", Some(notify_state.detail.clone())),
                    _ => ("unknown", None),
                },
                Err(error) => ("failed", Some(error.to_string())),
            };
            db.mark_event_notified(&event.event_id, result, error_text.as_deref())?;
            if result == "accepted" {
                tracing::info!(
                    "alert {} notification accepted (state {})",
                    event.event_id,
                    notify_state.reason
                );
            } else {
                tracing::warn!(
                    "alert {} notification {result} ({}): {}",
                    event.event_id,
                    notify_state.reason,
                    error_text.as_deref().unwrap_or("no detail")
                );
            }
            event.notify_result = Some(result.to_string());
            event.notified = result == "accepted";
            event.notify_error = error_text;
            let _ = app.emit("alerts:triggered", &event);
            fired.push(event);
        } else if !condition && !rule.armed {
            db.update_alert_state(&rule.rule_id, true, None)?;
        }
    }

    Ok(fired)
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "price_above" => "价格高于",
        "price_below" => "价格低于",
        "change_amount_up" => "较基准上涨",
        "change_amount_down" => "较基准下跌",
        "change_pct_up" => "涨幅高于",
        "change_pct_down" => "跌幅低于",
        _ => "未知规则",
    }
}

/// Validate a rule payload before it reaches the database so the UI gets a
/// stable error instead of a CHECK-constraint failure.
pub fn validate_rule(kind: &str, threshold: &str) -> Result<(), &'static str> {
    const KINDS: [&str; 6] = [
        "price_above",
        "price_below",
        "change_amount_up",
        "change_amount_down",
        "change_pct_up",
        "change_pct_down",
    ];
    if !KINDS.contains(&kind) {
        return Err("不支持的预警类型");
    }
    let parsed = as_decimal(threshold).ok_or("阈值不是有效数字")?;
    if parsed <= Decimal::ZERO {
        return Err("阈值必须大于 0");
    }
    if kind.contains("pct") && parsed > Decimal::from(100) {
        return Err("涨跌幅阈值过大");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn t11_t12_only_fresh_enabled_instruments_are_eligible() {
        let fresh: HashSet<String> = ["xauusd".to_string()].into_iter().collect();

        assert!(may_evaluate(&fresh, "xauusd", "UPDATED_UNVERIFIED"));

        // A missing instrument never entered the fresh set, even though its old
        // row may still exist in quotes.
        assert!(!may_evaluate(&fresh, "cucu0", "UPDATED_UNVERIFIED"));

        // A disabled instrument/category is filtered out by the collectable
        // query, so it cannot appear here either.
        assert!(!may_evaluate(&fresh, "disabled-grade", "UPDATED_UNVERIFIED"));

        // A row that reads as stale or failed must not fire or re-arm.
        assert!(!may_evaluate(&fresh, "xauusd", "STALE"));
        assert!(!may_evaluate(&fresh, "xauusd", "ERROR"));
        assert!(!may_evaluate(&fresh, "xauusd", "UNAVAILABLE"));
    }
}

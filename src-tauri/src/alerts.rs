//! Alert state machine (spec §6.3).
//!
//! Armed -> triggered once while the condition holds; re-armed only after the
//! condition returns to normal. Stale/error quotes never fire and never re-arm,
//! so a dead feed cannot silently consume a rule.

use rust_decimal::Decimal;
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

use crate::db::as_decimal;
use crate::db::Database;
use crate::errors::AppResult;
use crate::models::{AlertEvent, Instrument, QuoteView};
use crate::util::now_ms;

const NON_FIRING: [&str; 3] = ["STALE", "ERROR", "UNAVAILABLE"];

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

pub fn evaluate(
    db: &Database,
    app: &AppHandle,
    instruments: &[Instrument],
    quotes: &[QuoteView],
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
        let Some(quote) = quotes.iter().find(|q| q.instrument_id == rule.instrument_id) else {
            continue;
        };
        if NON_FIRING.contains(&quote.data_status.as_str()) {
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
            let event = AlertEvent {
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
            // A suppressed toast still reports success, so record the shell state
            // in the log; the window shows the user-facing hint from
            // `get_notification_state`.
            let notify_state = crate::notify_state::query();
            if !notify_state.allowed {
                tracing::warn!(
                    "alert {} fired but notifications are suppressed ({}): {}",
                    event.event_id,
                    notify_state.reason,
                    notify_state.detail
                );
            } else {
                tracing::info!(
                    "alert {} notification sent (state {})",
                    event.event_id,
                    notify_state.reason
                );
            }
            match notify_result {
                Ok(()) => {
                    db.mark_event_notified(&event.event_id, true, None)?;
                }
                Err(error) => {
                    db.mark_event_notified(&event.event_id, false, Some(&error.to_string()))?;
                    tracing::warn!("notification failed: {error}");
                }
            }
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

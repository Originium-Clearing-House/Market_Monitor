//! Wire models shared with the React frontend.
//!
//! Prices cross the IPC boundary as decimal *strings* (spec §7.1): the UI may
//! format them, but must never round-trip them through binary floats.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub category_id: String,
    pub name: String,
    pub sort_order: i64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instrument {
    pub instrument_id: String,
    pub category_id: String,
    pub symbol: String,
    pub display_name: String,
    pub market_code: String,
    pub quote_type: String,
    pub quote_currency: String,
    pub quote_unit: String,
    pub price_scale: i64,
    pub region: Option<String>,
    pub grade: Option<String>,
    pub product_family: Option<String>,
    pub is_pinned: bool,
    pub sort_order: i64,
    pub collection_enabled: bool,
    pub retention_days: Option<i64>,
    pub display_decimals: Option<i64>,
    pub source_id: Option<String>,
    pub source_symbol: Option<String>,
    pub source_state: String,
    pub availability: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteView {
    pub instrument_id: String,
    pub source_id: String,
    pub market_time_ms: i64,
    pub fetched_at_ms: i64,
    pub price: String,
    pub currency: String,
    pub unit: String,
    pub quote_type: String,
    pub data_status: String,
    pub bid: Option<String>,
    pub ask: Option<String>,
    pub volume: Option<String>,
    /// Day open/high/low exactly as the source snapshot reported them.
    /// `None` = the source did not publish the field (never "0" or a guess).
    pub open: Option<String>,
    pub high: Option<String>,
    pub low: Option<String>,
    pub reference_price: Option<String>,
    pub reference_type: Option<String>,
    pub change: Option<String>,
    pub change_pct: Option<String>,
    pub age_ms: i64,
    pub stale_after_secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bar {
    pub time_ms: i64,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    pub volume: Option<String>,
    pub bar_origin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertRule {
    pub rule_id: String,
    pub instrument_id: String,
    pub kind: String,
    pub threshold: String,
    pub enabled: bool,
    pub armed: bool,
    pub triggered_at_ms: Option<i64>,
    pub note: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertEvent {
    pub event_id: String,
    pub rule_id: String,
    pub instrument_id: String,
    pub kind: String,
    pub threshold: String,
    pub trigger_price: String,
    pub trigger_time_ms: i64,
    pub rule_state: String,
    /// True only when the shell accepted the request. This is not delivery:
    /// Focus Assist or the app-level switch can still swallow the toast.
    pub notified: bool,
    pub notify_error: Option<String>,
    /// accepted / failed / suppressed / unknown (null while the request is in
    /// flight or for rows created before revision 0003).
    pub notify_result: Option<String>,
    pub acknowledged: bool,
    pub quote_time_ms: Option<i64>,
    pub source_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub source_id: String,
    pub name: String,
    pub provider_name: Option<String>,
    pub source_type: String,
    pub access_mode: String,
    pub requires_api_key: bool,
    pub official_docs_url: Option<String>,
    pub data_url: Option<String>,
    pub terms_url: Option<String>,
    pub attribution_text: Option<String>,
    pub license_status: String,
    pub automation_allowed: bool,
    pub min_poll_interval_secs: i64,
    pub freshness_ttl_secs: Option<i64>,
    pub declared_delay_secs: Option<i64>,
    pub validation_state: String,
    pub last_tested_at_ms: Option<i64>,
    pub last_success_at_ms: Option<i64>,
    pub last_error_code: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub background_opacity: f64,
    pub always_on_top: bool,
    pub autostart: bool,
    pub poll_interval_secs: u64,
    pub default_retention_days: Option<i64>,
    pub backup_enabled: bool,
    pub backup_dir: Option<String>,
    pub backup_keep: u32,
    pub fx_sync_window_secs: u64,
    pub accept_unverified_license: bool,
    pub first_run_completed: bool,
    pub hotkey_show_hide: String,
    pub hotkey_click_through: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            background_opacity: 0.85,
            always_on_top: true,
            autostart: false,
            poll_interval_secs: 10,
            default_retention_days: None,
            backup_enabled: true,
            backup_dir: None,
            backup_keep: 7,
            fx_sync_window_secs: 60,
            accept_unverified_license: true,
            first_run_completed: false,
            hotkey_show_hide: "Ctrl+Shift+G".into(),
            hotkey_click_through: "Ctrl+Shift+P".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub mode: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub always_on_top: bool,
    pub background_opacity: f64,
    pub click_through: bool,
    pub glass_applied: bool,
    pub glass_effect: String,
    pub glass_detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxSpread {
    pub onshore_instrument_id: String,
    pub offshore_instrument_id: String,
    pub onshore_price: Option<String>,
    pub offshore_price: Option<String>,
    pub spread: Option<String>,
    pub synchronized: bool,
    pub time_diff_ms: Option<i64>,
    pub window_ms: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRecord {
    pub backup_id: String,
    pub path: String,
    pub created_at_ms: i64,
    pub size_bytes: i64,
    pub schema_version: Option<String>,
    pub integrity_ok: bool,
    pub manifest_path: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceHealth {
    pub source_id: String,
    pub state: String,
    pub last_error: Option<String>,
    pub last_success_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub version: String,
    pub db_path: String,
    pub db_size_bytes: i64,
    pub log_dir: String,
    pub quote_rows: i64,
    pub alert_rows: i64,
    pub last_backup_ms: Option<i64>,
    pub sources: Vec<SourceHealth>,
    pub app_data_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub version: String,
    pub settings: AppSettings,
    pub categories: Vec<Category>,
    pub instruments: Vec<Instrument>,
    pub quotes: Vec<QuoteView>,
    pub watchlist: Vec<String>,
    pub sources: Vec<SourceInfo>,
    pub window: WindowState,
    pub first_run: bool,
    pub license_notice: String,
}



/// Whether each configured global shortcut actually registered. Another program
/// may already own the combination, and the OS reports that as a silent failure
/// unless we surface it.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyStatus {
    pub show_hide: String,
    pub show_hide_ok: bool,
    pub click_through: String,
    pub click_through_ok: bool,
    pub error: Option<String>,
}

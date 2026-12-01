//! Tauri command surface (spec §8.2).
//!
//! The frontend never touches SQLite, the filesystem or a data source: every
//! interaction goes through these commands and returns a stable error.
//!
//! Lock discipline: no mutex is held while calling into the window manager,
//! because window calls can synchronously re-enter the window-event handler
//! which takes the same lock (KNOWN_ISSUES KI-08).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::alerts;
use crate::backup;
use crate::bars;
use crate::db::Database;
use crate::errors::{coded, coded_detail, AppResult};
use crate::export::{self, ExportFilter};
use crate::market;
use crate::models::*;
use crate::scheduler::Collector;
use crate::util::now_ms;
use crate::window::{self, UiWindowState, WindowMode};

pub struct AppState {
    pub db: std::sync::Arc<Database>,
    pub settings: std::sync::Arc<RwLock<AppSettings>>,
    pub window: Mutex<UiWindowState>,
    pub effect: Mutex<(bool, String, Option<String>)>,
    pub collector: Mutex<Option<Collector>>,
    pub hotkeys: Mutex<HotkeyStatus>,
    pub db_path: PathBuf,
    pub log_dir: PathBuf,
    pub ready: AtomicBool,
}

impl AppState {
    pub fn settings_snapshot(&self) -> AppSettings {
        self.settings.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn window_snapshot(&self) -> (UiWindowState, (bool, String, Option<String>)) {
        let window = self
            .window
            .lock()
            .map(|w| w.clone())
            .unwrap_or_default();
        let effect = self
            .effect
            .lock()
            .map(|e| e.clone())
            .unwrap_or((false, "none".into(), None));
        (window, effect)
    }
}

fn window_view(state: &UiWindowState, effect: &(bool, String, Option<String>)) -> WindowState {
    let size = state.sizes.get(&state.mode).copied();
    WindowState {
        mode: state.mode.clone(),
        x: state.x,
        y: state.y,
        width: size.map(|value| value[0]),
        height: size.map(|value| value[1]),
        always_on_top: state.always_on_top,
        background_opacity: state.background_opacity,
        click_through: state.click_through,
        glass_applied: effect.0,
        glass_effect: effect.1.clone(),
        glass_detail: effect.2.clone(),
    }
}

fn license_notice(settings: &AppSettings) -> String {
    if settings.accept_unverified_license {
        "数据来源为公开网页行情接口，许可条款未取得可核验文本；仅作个人参考资料，可在设置中关闭采集。".into()
    } else {
        "数据源采集已关闭：未启用未核实许可的来源，界面仅显示本地历史与不可用状态。".into()
    }
}

// ---------------------------------------------------------------- bootstrap

#[tauri::command]
pub fn get_bootstrap(state: State<'_, AppState>) -> AppResult<Bootstrap> {
    let settings = state.settings_snapshot();
    let categories = state.db.categories()?;
    let instruments = state.db.instruments()?;
    let quotes = market::build_views(&state.db, &instruments)?;
    let watchlist = state.db.watchlist()?;
    let sources = state.db.sources()?;
    let (window_state, effect) = state.window_snapshot();

    Ok(Bootstrap {
        version: env!("CARGO_PKG_VERSION").to_string(),
        first_run: !settings.first_run_completed,
        license_notice: license_notice(&settings),
        settings,
        categories,
        instruments,
        quotes,
        watchlist,
        sources,
        window: window_view(&window_state, &effect),
    })
}

#[tauri::command]
pub fn complete_first_run(
    app: AppHandle,
    state: State<'_, AppState>,
    category_ids: Vec<String>,
    accept_unverified_license: bool,
) -> AppResult<Bootstrap> {
    for category in state.db.categories()? {
        let enabled = category_ids.iter().any(|id| id == &category.category_id);
        state.db.set_category_enabled(&category.category_id, enabled)?;
    }
    {
        let mut settings = state
            .settings
            .write()
            .map_err(|_| coded("LOCK_POISONED", "设置锁不可用"))?;
        settings.first_run_completed = true;
        settings.accept_unverified_license = accept_unverified_license;
        if !accept_unverified_license {
            for source in state.db.sources()? {
                if source.license_status == "unverified" {
                    state.db.set_source_validation(&source.source_id, "DISABLED")?;
                }
            }
        }
        state.db.save_settings(&settings)?;
    }
    let _ = app.emit("settings:changed", ());
    get_bootstrap(state)
}

// -------------------------------------------------------------------- market

#[tauri::command]
pub fn get_instruments(state: State<'_, AppState>) -> AppResult<Vec<Instrument>> {
    state.db.instruments()
}

#[tauri::command]
pub fn get_quotes(state: State<'_, AppState>) -> AppResult<Vec<QuoteView>> {
    let instruments = state.db.instruments()?;
    market::build_views(&state.db, &instruments)
}

#[tauri::command]
pub async fn refresh_quotes_now(app: AppHandle) -> AppResult<usize> {
    let (db, settings) = {
        let state = app.state::<AppState>();
        (state.db.clone(), state.settings_snapshot())
    };
    crate::scheduler::collect_once(&app, &db, &settings)
        .await
        .map_err(|error| coded("COLLECT_FAILED", error))
}

#[tauri::command]
pub fn set_category_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    category_id: String,
    enabled: bool,
) -> AppResult<Vec<Instrument>> {
    state.db.set_category_enabled(&category_id, enabled)?;
    let _ = app.emit("settings:changed", ());
    state.db.instruments()
}

#[tauri::command]
pub fn set_instrument_enabled(
    state: State<'_, AppState>,
    instrument_id: String,
    enabled: bool,
) -> AppResult<Vec<Instrument>> {
    state.db.set_instrument_enabled(&instrument_id, enabled)?;
    state.db.instruments()
}

#[tauri::command]
pub fn set_instrument_retention(
    state: State<'_, AppState>,
    instrument_id: String,
    retention_days: Option<i64>,
) -> AppResult<Vec<Instrument>> {
    if let Some(days) = retention_days {
        if !(1..=3650).contains(&days) {
            return Err(coded("INVALID_RETENTION", "保存期限需在 1–3650 天之间"));
        }
    }
    state
        .db
        .set_instrument_retention(&instrument_id, retention_days)?;
    state.db.instruments()
}

#[tauri::command]
pub fn get_watchlist(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    state.db.watchlist()
}

#[tauri::command]
pub fn set_watchlist(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<Vec<String>> {
    state.db.set_watchlist(&ids)?;
    state.db.watchlist()
}

#[tauri::command]
pub fn get_price_bars(
    state: State<'_, AppState>,
    instrument_id: String,
    timeframe: String,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> AppResult<Vec<Bar>> {
    let instruments = state.db.instruments()?;
    let Some(instrument) = instruments
        .iter()
        .find(|i| i.instrument_id == instrument_id)
    else {
        return Err(coded("INSTRUMENT_NOT_FOUND", "品种不存在"));
    };
    let Some(source_id) = instrument.source_id.clone() else {
        return Ok(Vec::new());
    };
    let to = to_ms.unwrap_or_else(now_ms);
    let from = from_ms.unwrap_or_else(|| to - bars::default_lookback_ms(&timeframe));
    bars::bars(&state.db, &instrument_id, &source_id, &timeframe, from, to)
}

#[tauri::command]
pub fn get_fx_spread(state: State<'_, AppState>) -> AppResult<FxSpread> {
    let instruments = state.db.instruments()?;
    let settings = state.settings_snapshot();
    market::fx_spread(&state.db, &instruments, settings.fx_sync_window_secs)
}

// -------------------------------------------------------------------- alerts

#[tauri::command]
pub fn list_alert_rules(
    state: State<'_, AppState>,
    instrument_id: Option<String>,
) -> AppResult<Vec<AlertRule>> {
    state.db.alert_rules(instrument_id.as_deref())
}

#[tauri::command]
pub fn create_alert_rule(
    state: State<'_, AppState>,
    instrument_id: String,
    kind: String,
    threshold: String,
    note: Option<String>,
) -> AppResult<AlertRule> {
    alerts::validate_rule(&kind, &threshold)
        .map_err(|message| coded("INVALID_ALERT_RULE", message))?;
    let rule = AlertRule {
        rule_id: uuid::Uuid::new_v4().to_string(),
        instrument_id,
        kind,
        threshold,
        enabled: true,
        armed: true,
        triggered_at_ms: None,
        note,
        created_at_ms: now_ms(),
        updated_at_ms: now_ms(),
    };
    state.db.insert_alert_rule(&rule)?;
    Ok(rule)
}

#[tauri::command]
pub fn update_alert_rule(
    state: State<'_, AppState>,
    rule_id: String,
    kind: String,
    threshold: String,
    note: Option<String>,
) -> AppResult<Vec<AlertRule>> {
    alerts::validate_rule(&kind, &threshold)
        .map_err(|message| coded("INVALID_ALERT_RULE", message))?;
    state
        .db
        .update_alert_rule(&rule_id, &kind, &threshold, note.as_deref())?;
    state.db.alert_rules(None)
}

#[tauri::command]
pub fn set_alert_enabled(
    state: State<'_, AppState>,
    rule_id: String,
    enabled: bool,
) -> AppResult<Vec<AlertRule>> {
    state.db.set_alert_enabled(&rule_id, enabled)?;
    state.db.alert_rules(None)
}

#[tauri::command]
pub fn delete_alert_rule(state: State<'_, AppState>, rule_id: String) -> AppResult<Vec<AlertRule>> {
    state.db.delete_alert_rule(&rule_id)?;
    state.db.alert_rules(None)
}

#[tauri::command]
pub fn list_alert_events(
    state: State<'_, AppState>,
    instrument_id: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<AlertEvent>> {
    state
        .db
        .alert_events(instrument_id.as_deref(), limit.unwrap_or(200).clamp(1, 1000))
}

#[tauri::command]
pub fn unread_alert_count(state: State<'_, AppState>) -> AppResult<i64> {
    state.db.unacknowledged_count()
}

/// Marks every unread event, or only `ids`, as acknowledged.
#[tauri::command]
pub fn acknowledge_alerts(
    state: State<'_, AppState>,
    ids: Option<Vec<String>>,
) -> AppResult<usize> {
    state.db.acknowledge_events(ids.as_deref())
}

// ------------------------------------------------------------------ settings

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    Ok(state.settings_snapshot())
}

#[tauri::command]
pub fn get_hotkey_status(state: State<'_, AppState>) -> HotkeyStatus {
    state
        .hotkeys
        .lock()
        .map(|status| status.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: AppSettings,
) -> AppResult<AppSettings> {
    let mut next = patch;
    next.background_opacity = next.background_opacity.clamp(0.40, 1.00);
    next.poll_interval_secs = next.poll_interval_secs.clamp(5, 600);
    next.backup_keep = next.backup_keep.clamp(1, 60);
    next.fx_sync_window_secs = next.fx_sync_window_secs.clamp(5, 3600);
    if let Some(days) = next.default_retention_days {
        if !(1..=3650).contains(&days) {
            return Err(coded("INVALID_RETENTION", "默认保存期限需在 1–3650 天之间"));
        }
    }

    let previous_accept = state
        .settings
        .read()
        .map(|s| s.accept_unverified_license)
        .unwrap_or(true);

    {
        let mut settings = state
            .settings
            .write()
            .map_err(|_| coded("LOCK_POISONED", "设置锁不可用"))?;
        *settings = next.clone();
        state.db.save_settings(&settings)?;
    }

    // The licence switch owns the source admission state. Without this, turning
    // it off once (which marks every unverified source DISABLED) would make the
    // collector permanently empty even after turning it back on.
    if previous_accept != next.accept_unverified_license {
        let target = if next.accept_unverified_license {
            "DEGRADED"
        } else {
            "DISABLED"
        };
        for source in state.db.sources()? {
            if source.license_status == "unverified" {
                state.db.set_source_validation(&source.source_id, target)?;
            }
        }
        tracing::info!(
            "licence switch changed: unverified sources -> {}",
            target
        );
    }

    // Autostart is a system integration, not just a stored preference.
    let launcher = app.autolaunch();
    let currently = launcher.is_enabled().unwrap_or(false);
    if next.autostart != currently {
        let result = if next.autostart {
            launcher.enable()
        } else {
            launcher.disable()
        };
        if let Err(error) = result {
            return Err(coded_detail(
                "AUTOSTART_FAILED",
                "开机启动设置失败",
                error.to_string(),
            ));
        }
    }

    // Keep the D-mode backdrop in sync with the new opacity.
    if let Ok(mut window_state) = state.window.lock() {
        window_state.background_opacity = next.background_opacity;
        window_state.always_on_top = next.always_on_top;
        if let Some(webview) = app.get_webview_window("main") {
            let _ = webview.set_always_on_top(next.always_on_top);
        }
        window::save(&app, &window_state);
    }

    let _ = app.emit("settings:changed", &next);

    // Hotkeys can be edited in this same panel; re-register so a new combination
    // takes effect immediately and a conflict is reported instead of silently
    // leaving the old shortcut bound.
    crate::register_hotkeys(&app, &next);

    Ok(next)
}

// -------------------------------------------------------------------- window

#[tauri::command]
pub fn get_window_state(state: State<'_, AppState>) -> AppResult<WindowState> {
    let (window_state, effect) = state.window_snapshot();
    Ok(window_view(&window_state, &effect))
}

#[tauri::command]
pub fn set_window_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: String,
) -> AppResult<WindowState> {
    let Some(parsed) = WindowMode::parse(&mode) else {
        return Err(coded("INVALID_MODE", "窗口形态必须是 A / D / B"));
    };
    let opacity = {
        let must_free = state
            .window
            .lock()
            .map(|w| w.background_opacity)
            .unwrap_or(0.85);
        must_free
    };
    let webview = app
        .get_webview_window("main")
        .ok_or_else(|| coded("WINDOW_NOT_FOUND", "主窗口不存在"))?;

    // Record the target mode before resizing: `apply_mode` resizes the window,
    // and the resulting Resized event would otherwise attribute the new size to
    // the previous mode (which is how A ended up remembering the D-mode size).
    if let Ok(mut window_state) = state.window.lock() {
        window_state.mode = parsed.code().to_string();
        window_state.click_through = false;
    }

    // No lock is held across the window calls (they can re-enter the event
    // handler which also takes this mutex).
    let outcome = window::apply_mode(&webview, parsed, opacity);
    window::ensure_on_screen(&webview);

    {
        let mut window_state = state
            .window
            .lock()
            .map_err(|_| coded("LOCK_POISONED", "窗口状态锁不可用"))?;
        window::save(&app, &window_state);
    }
    if let Ok(mut effect) = state.effect.lock() {
        *effect = (outcome.applied, outcome.effect, outcome.detail);
    }
    let _ = app.emit("window:changed", ());
    get_window_state(state)
}

#[tauri::command]
pub fn toggle_always_on_top(app: AppHandle, state: State<'_, AppState>) -> AppResult<bool> {
    let next = {
        let mut window_state = state
            .window
            .lock()
            .map_err(|_| coded("LOCK_POISONED", "窗口状态锁不可用"))?;
        let next = !window_state.always_on_top;
        window_state.always_on_top = next;
        window::save(&app, &window_state);
        next
    };
    if let Some(webview) = app.get_webview_window("main") {
        let _ = webview.set_always_on_top(next);
    }
    if let Ok(mut settings) = state.settings.write() {
        settings.always_on_top = next;
        let _ = state.db.save_settings(&settings);
    }
    Ok(next)
}

#[tauri::command]
pub fn set_background_opacity(
    app: AppHandle,
    state: State<'_, AppState>,
    value: f64,
) -> AppResult<f64> {
    let clamped = value.clamp(0.40, 1.00);
    let mode = {
        let mut window_state = state
            .window
            .lock()
            .map_err(|_| coded("LOCK_POISONED", "窗口状态锁不可用"))?;
        window_state.background_opacity = clamped;
        window::save(&app, &window_state);
        window_state.mode.clone()
    };
    if mode == "D" {
        if let Some(webview) = app.get_webview_window("main") {
            let outcome = window::apply_glass(&webview, clamped);
            if let Ok(mut effect) = state.effect.lock() {
                *effect = (outcome.applied, outcome.effect, outcome.detail);
            }
        }
    }
    // Persist into settings as well: startup rebuilds window state from
    // settings, so a slider value only in window-state.json is lost on restart.
    if let Ok(mut settings) = state.settings.write() {
        settings.background_opacity = clamped;
        let _ = state.db.save_settings(&settings);
    }
    let _ = app.emit("window:changed", ());
    Ok(clamped)
}

#[tauri::command]
pub fn set_click_through(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> AppResult<bool> {
    if let Some(webview) = app.get_webview_window("main") {
        webview
            .set_ignore_cursor_events(enabled)
            .map_err(|error| coded_detail("WINDOW_API_FAILED", "切换鼠标穿透失败", error.to_string()))?;
    }
    if let Ok(mut window_state) = state.window.lock() {
        window_state.click_through = enabled;
        window::save(&app, &window_state);
    }
    let _ = app.emit("window:changed", ());
    Ok(enabled)
}

// -------------------------------------------------------------------- backup

#[tauri::command]
pub fn create_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    note: Option<String>,
) -> AppResult<BackupRecord> {
    let settings = state.settings_snapshot();
    backup::create_backup(&app, &state.db, &settings, note.as_deref())
}

#[tauri::command]
pub fn list_backups(state: State<'_, AppState>) -> AppResult<Vec<BackupRecord>> {
    backup::list(&state.db, 200)
}

#[tauri::command]
pub fn verify_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> AppResult<bool> {
    let settings = state.settings_snapshot();
    backup::verify_managed(&app, &settings, std::path::Path::new(&path))
}

#[tauri::command]
pub fn restore_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> AppResult<String> {
    let settings = state.settings_snapshot();
    backup::request_restore(&app, &state.db, &settings, std::path::Path::new(&path))?;
    Ok("恢复文件已校验并暂存；请退出并重新启动应用以完成恢复（当前数据库已保留）".into())
}

// -------------------------------------------------------------------- export

#[tauri::command]
pub fn export_quotes(
    app: AppHandle,
    state: State<'_, AppState>,
    filter: ExportFilter,
) -> AppResult<String> {
    export::export(&app, &state.db, &filter)
}

// --------------------------------------------------------------- diagnostics

/// Whether a Windows toast can actually reach the user right now.
///
/// Suppressed notifications still report success to the caller, so the window
/// asks first and falls back to an in-app banner (OPEN-ALT-03).
#[tauri::command]
pub fn get_notification_state() -> crate::notify_state::NotificationState {
    crate::notify_state::query()
}

#[tauri::command]
pub fn get_diagnostics(app: AppHandle, state: State<'_, AppState>) -> AppResult<Diagnostics> {
    let (quotes, alerts) = state.db.counts()?;
    let sources = state.db.sources()?;
    let last_backup = state.db.last_backup_ms()?;
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(Diagnostics {
        version: env!("CARGO_PKG_VERSION").to_string(),
        db_path: state.db_path.to_string_lossy().to_string(),
        db_size_bytes: state.db.file_size(),
        log_dir: state.log_dir.to_string_lossy().to_string(),
        quote_rows: quotes,
        alert_rows: alerts,
        last_backup_ms: last_backup,
        sources: sources
            .into_iter()
            .map(|s| SourceHealth {
                source_id: s.source_id,
                state: s.validation_state,
                last_error: s.last_error_code,
                last_success_at_ms: s.last_success_at_ms,
            })
            .collect(),
        app_data_dir,
    })
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> AppResult<bool> {
    let launcher = app.autolaunch();
    let result = if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    };
    result.map_err(|error| {
        coded_detail("AUTOSTART_FAILED", "开机启动设置失败", error.to_string())
    })?;
    Ok(launcher.is_enabled().unwrap_or(enabled))
}

#[tauri::command]
pub fn apply_retention_now(state: State<'_, AppState>) -> AppResult<usize> {
    let settings = state.settings_snapshot();
    state.db.apply_retention(settings.default_retention_days)
}

#[tauri::command]
pub fn reveal_path(app: AppHandle, path: String) -> AppResult<()> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|error| coded_detail("PATH_UNAVAILABLE", "无法定位应用数据目录", error.to_string()))?;
    let target = std::path::PathBuf::from(&path);
    let canonical_base = base.canonicalize().unwrap_or(base);
    let canonical_target = target.canonicalize().unwrap_or(target.clone());
    if !canonical_target.starts_with(&canonical_base) {
        return Err(coded(
            "PATH_NOT_ALLOWED",
            "只允许打开应用数据目录内的文件",
        ));
    }
    #[cfg(target_os = "windows")]
    {
        let arg = if canonical_target.is_dir() {
            canonical_target.to_string_lossy().to_string()
        } else {
            format!("/select,{}", canonical_target.to_string_lossy())
        };
        std::process::Command::new("explorer")
            .arg(arg)
            .spawn()
            .map_err(|error| coded_detail("OPEN_FAILED", "打开资源管理器失败", error.to_string()))?;
    }
    Ok(())
}

// ------------------------------------------------------------------ shutdown

/// Stop the collector and flush window state before the process exits.
///
/// Kept as an explicit command so the UI can show "正在退出…" while the write
/// completes; the actual process exit is driven by the run-loop callback.
#[tauri::command]
pub fn prepare_exit(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    if let Ok(mut collector) = state.collector.lock() {
        if let Some(collector) = collector.take() {
            collector.stop();
        }
    }
    let (window_state, _) = state.window_snapshot();
    window::save(&app, &window_state);
    state.ready.store(false, Ordering::SeqCst);
    Ok(())
}






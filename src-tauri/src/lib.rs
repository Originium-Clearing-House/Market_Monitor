//! BT Market Monitor — application entry point.
//!
//! Layering (spec §12): React renders; every side effect lives here or in a
//! service module behind a command or an event.

mod alerts;
mod backup;
mod bars;
mod commands;
mod db;
mod errors;
mod export;
mod market;
mod models;
mod notify_state;
mod scheduler;
mod sources;
mod util;
mod window;

use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use commands::AppState;
use db::Database;
use models::AppSettings;
use window::{UiWindowState, WindowMode};

/// File logging.
///
/// The rolling appender is used directly (not behind `non_blocking`) so a line
/// written during startup is on disk even if the process is killed early — a
/// buffered writer with a leaked guard was silently losing the whole session log.
fn init_logging(log_dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(log_dir);
    let appender = tracing_appender::rolling::daily(log_dir, "btmm.log");
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_writer(appender)
        .with_ansi(false)
        .try_init();
}

fn parse_shortcut(value: &str, fallback: Shortcut) -> Shortcut {
    Shortcut::from_str(value).unwrap_or(fallback)
}

pub fn register_hotkeys(app: &AppHandle, settings: &AppSettings) {
    let show_hide = parse_shortcut(&settings.hotkey_show_hide, Shortcut::new(
        Some(
            tauri_plugin_global_shortcut::Modifiers::CONTROL
                | tauri_plugin_global_shortcut::Modifiers::SHIFT,
        ),
        tauri_plugin_global_shortcut::Code::KeyG,
    ));
    let click_through = parse_shortcut(&settings.hotkey_click_through, Shortcut::new(
        Some(
            tauri_plugin_global_shortcut::Modifiers::CONTROL
                | tauri_plugin_global_shortcut::Modifiers::SHIFT,
        ),
        tauri_plugin_global_shortcut::Code::KeyP,
    ));

    let shortcuts = app.global_shortcut();
    // Settings can change at runtime, so drop every previous registration first.
    let _ = shortcuts.unregister_all();

    let mut status = crate::models::HotkeyStatus {
        show_hide: settings.hotkey_show_hide.clone(),
        click_through: settings.hotkey_click_through.clone(),
        ..Default::default()
    };

    match shortcuts.on_shortcut(show_hide, |app, _shortcut, event| {
        if event.state != ShortcutState::Pressed {
            return;
        }
        if let Some(webview) = app.get_webview_window("main") {
            let visible = webview.is_visible().unwrap_or(false);
            if visible {
                let _ = webview.hide();
            } else {
                let _ = webview.show();
                let _ = webview.unminimize();
                let _ = webview.set_focus();
            }
        }
    }) {
        Ok(()) => status.show_hide_ok = true,
        Err(error) => {
            // Not fatal: another program may own the combination (OPEN-SYS-01).
            tracing::warn!("show/hide hotkey registration failed: {error}");
            status.error = Some(format!("显示/隐藏快捷键注册失败：{error}"));
        }
    }

    match shortcuts.on_shortcut(click_through, |app, _shortcut, event| {
        if event.state != ShortcutState::Pressed {
            return;
        }
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let next = {
            let Ok(mut window_state) = state.window.lock() else {
                return;
            };
            let next = !window_state.click_through;
            window_state.click_through = next;
            window::save(app, &window_state);
            next
        };
        if let Some(webview) = app.get_webview_window("main") {
            let _ = webview.set_ignore_cursor_events(next);
        }
        let _ = app.emit("window:changed", ());
    }) {
        Ok(()) => status.click_through_ok = true,
        Err(error) => {
            tracing::warn!("click-through hotkey registration failed: {error}");
            status.error = Some(match status.error.take() {
                Some(previous) => format!("{previous}；鼠标穿透快捷键注册失败：{error}"),
                None => format!("鼠标穿透快捷键注册失败：{error}"),
            });
        }
    }

    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut slot) = state.hotkeys.lock() {
            *slot = status;
        }
    }

    tracing::info!("global shortcuts registered");
}

fn spawn_maintenance(app: AppHandle, db: Arc<Database>, settings: Arc<RwLock<AppSettings>>) {
    tauri::async_runtime::spawn(async move {
        let mut first_pass = true;
        loop {
            // A session shorter than 30 minutes would otherwise never back up.
            let wait = if first_pass { 60 } else { 1_800 };
            first_pass = false;
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            let snapshot = settings.read().map(|s| s.clone()).unwrap_or_default();
            if !snapshot.first_run_completed {
                continue;
            }
            if let Ok(true) = backup::due_for_daily(&db, &snapshot) {
                if let Err(error) = backup::create_backup(&app, &db, &snapshot, Some("每日自动备份"))
                {
                    tracing::warn!("daily backup failed: {error}");
                    let _ = app.emit("backup:failed", error.message());
                }
            }
            if let Err(error) = db.apply_retention(snapshot.default_retention_days) {
                tracing::warn!("retention pass failed: {error}");
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
        if let Some(webview) = app.get_webview_window("main") {
            let _ = webview.show();
            let _ = webview.unminimize();
            let _ = webview.set_focus();
        }
    }));

    let builder = builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        // Updates are signed and verified against the public key in
        // tauri.conf.json; the process plugin is only there to relaunch after a
        // successful install.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::complete_first_run,
            commands::get_instruments,
            commands::get_quotes,
            commands::refresh_quotes_now,
            commands::set_category_enabled,
            commands::set_instrument_enabled,
            commands::set_instrument_retention,
            commands::get_watchlist,
            commands::set_watchlist,
            commands::get_price_bars,
            commands::get_fx_spread,
            commands::list_alert_rules,
            commands::create_alert_rule,
            commands::update_alert_rule,
            commands::set_alert_enabled,
            commands::delete_alert_rule,
            commands::list_alert_events,
            commands::unread_alert_count,
            commands::acknowledge_alerts,
            commands::get_settings,
            commands::update_settings,
            commands::get_window_state,
            commands::set_window_mode,
            commands::toggle_always_on_top,
            commands::set_background_opacity,
            commands::set_click_through,
            commands::create_backup,
            commands::list_backups,
            commands::verify_backup,
            commands::restore_backup,
            commands::export_quotes,
            commands::get_diagnostics,
            commands::get_hotkey_status,
            commands::get_notification_state,
            commands::set_autostart,
            commands::apply_retention_now,
            commands::reveal_path,
            commands::prepare_exit,
        ])
        .setup(|app| {
            let handle = app.handle().clone();

            // Debug builds may point at a throwaway data directory so acceptance
            // runs never touch the real profile. A release binary always uses
            // the real app data directory.
            let override_dir = if cfg!(debug_assertions) {
                std::env::var("BTMM_DATA_DIR")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
                    .map(std::path::PathBuf::from)
            } else {
                None
            };
            let data_dir = override_dir.clone().unwrap_or_else(|| {
                app.path()
                    .app_data_dir()
                    .unwrap_or_else(|_| std::path::PathBuf::from("."))
            });
            let log_dir = if override_dir.is_some() {
                data_dir.join("logs")
            } else {
                app.path().app_log_dir().unwrap_or_else(|_| data_dir.clone())
            };
            init_logging(&log_dir);

            let db_path = data_dir.join("btmm.db");
            match backup::apply_pending_restore(&db_path) {
                Ok(Some(previous)) => {
                    tracing::info!("restored database; previous kept at {}", previous.display())
                }
                Ok(None) => {}
                Err(error) => tracing::warn!("pending restore skipped: {error}"),
            }

            let database = match Database::open(&db_path) {
                Ok(db) => Arc::new(db),
                Err(error) => {
                    tracing::error!("database open failed: {error}");
                    return Err(Box::<dyn std::error::Error>::from(error.message()));
                }
            };

            let settings = match database.load_settings() {
                Ok(settings) => settings,
                Err(error) => {
                    tracing::warn!("settings load failed, using defaults: {error}");
                    AppSettings::default()
                }
            };
            let settings = Arc::new(RwLock::new(settings.clone()));

            let mut window_state = window::load(&handle);
            let boot_settings = settings.read().map(|s| s.clone()).unwrap_or_default();
            window_state.background_opacity = boot_settings.background_opacity.clamp(0.40, 1.00);
            window_state.always_on_top = boot_settings.always_on_top;
            // Restore the last mode instead of always starting in A (spec §2.4).
            let mode = WindowMode::parse(&window_state.mode).unwrap_or_default();

            let state = AppState {
                db: database.clone(),
                settings: settings.clone(),
                window: Mutex::new(window_state.clone()),
                effect: Mutex::new((false, "none".into(), None)),
                collector: Mutex::new(None),
                hotkeys: Mutex::new(crate::models::HotkeyStatus::default()),
                db_path: db_path.clone(),
                log_dir: log_dir.clone(),
                ready: AtomicBool::new(true),
            };
            app.manage(state);

            if let Some(webview) = app.get_webview_window("main") {
                if let (Some(x), Some(y)) = (window_state.x, window_state.y) {
                    if window::sane_position(x, y) {
                        let _ = webview.set_position(tauri::PhysicalPosition::new(x, y));
                    }
                }
                let _ = webview.set_always_on_top(window_state.always_on_top);
                let outcome = window::apply_mode(&webview, mode, window_state.background_opacity);
                // Deliberately NOT restoring a saved size here. Tauri reports
                // Resized sizes in a mix of physical and logical units, and the
                // event can arrive after a mode switch, so a remembered size
                // poisons the table (A ended up 1040 wide, D 380). Each mode
                // keeps its canonical geometry; user resizes are remembered for
                // display only. Tracked as a P1 in docs/AUDIT.md.
                // First run: the onboarding card needs room to be readable.
                if !boot_settings.first_run_completed {
                    let _ = webview.set_size(tauri::LogicalSize::new(760.0, 620.0));
                    let _ = webview.center();
                }
                window::ensure_on_screen(&webview);
                if let Some(app_state) = app.try_state::<AppState>() {
                    if let Ok(mut effect) = app_state.effect.lock() {
                        *effect = (outcome.applied, outcome.effect, outcome.detail);
                    }
                }
                window::save(&handle, &window_state);
            }

            register_hotkeys(&handle, &settings.read().map(|s| s.clone()).unwrap_or_default());

            let collector = scheduler::spawn(handle.clone(), database.clone(), settings.clone());
            if let Some(app_state) = app.try_state::<AppState>() {
                if let Ok(mut slot) = app_state.collector.lock() {
                    *slot = Some(collector);
                }
            }
            spawn_maintenance(handle.clone(), database, settings);

            tracing::info!("BT Market Monitor started, db={}", db_path.display());
            Ok(())
        })
        .on_window_event(|window, event| {
            let Some(state) = window.app_handle().try_state::<AppState>() else {
                return;
            };
            match event {
                WindowEvent::Moved(position) => {
                    if !window::sane_position(position.x, position.y) {
                        return;
                    }
                    let snapshot = {
                        let Ok(mut window_state) = state.window.lock() else {
                            return;
                        };
                        window_state.x = Some(position.x);
                        window_state.y = Some(position.y);
                        let due = now_due(&mut window_state);
                        due.then(|| window_state.clone())
                    };
                    if let Some(snapshot) = snapshot {
                        window::save(window.app_handle(), &snapshot);
                    }
                }
                WindowEvent::Resized(size) => {
                    let scale = window.scale_factor().unwrap_or(1.0);
                    let logical = size.to_logical::<f64>(scale);
                    // A minimized window reports a ~143×17 rect; remembering it
                    // would poison the per-mode size table.
                    if logical.width < 200.0 || logical.height < 140.0 {
                        return;
                    }
                    let snapshot = {
                        let Ok(mut window_state) = state.window.lock() else {
                            return;
                        };
                        let mode = window_state.mode.clone();
                        window_state
                            .sizes
                            .insert(mode, [logical.width, logical.height]);
                        let due = now_due(&mut window_state);
                        due.then(|| window_state.clone())
                    };
                    if let Some(snapshot) = snapshot {
                        window::save(window.app_handle(), &snapshot);
                    }
                }
                WindowEvent::CloseRequested { .. } => {
                    if let Ok(mut collector) = state.collector.lock() {
                        if let Some(collector) = collector.take() {
                            collector.stop();
                        }
                    }
                    let (snapshot, _) = state.window_snapshot();
                    window::save(window.app_handle(), &snapshot);
                    state.ready.store(false, Ordering::SeqCst);
                }
                _ => {}
            }
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("failed to build app: {error}");
            return;
        }
    };

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { .. } = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if let Ok(mut collector) = state.collector.lock() {
                    if let Some(collector) = collector.take() {
                        collector.stop();
                    }
                }
                let (snapshot, _) = state.window_snapshot();
                window::save(app_handle, &snapshot);
            }
        }
    });
}

fn now_due(state: &mut UiWindowState) -> bool {
    let now = util::now_ms();
    if now - state.last_save_ms < 800 {
        return false;
    }
    state.last_save_ms = now;
    true
}








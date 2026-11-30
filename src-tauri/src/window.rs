//! Window modes, glass effect and geometry persistence.
//!
//! A is a compact list, D is an undecorated floating panel with native acrylic,
//! B is the full detail view (spec §2.4). Geometry is persisted to a small JSON
//! file (throttled on purpose: drag events fire continuously).

use serde::{Deserialize, Serialize};
use tauri::window::{Color, Effect};
use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, WebviewWindow};

use crate::util::now_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowMode {
    A,
    D,
    B,
}

impl Default for WindowMode {
    fn default() -> Self {
        WindowMode::A
    }
}

impl WindowMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_uppercase().as_str() {
            "A" => Some(WindowMode::A),
            "D" => Some(WindowMode::D),
            "B" => Some(WindowMode::B),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            WindowMode::A => "A",
            WindowMode::D => "D",
            WindowMode::B => "B",
        }
    }
}

/// Proposed geometry per mode. OPEN-UI-01 is unanswered, so these are recorded
/// as implementation defaults in docs/DECISIONS-ENGINEERING.md, not product
/// requirements.
pub fn geometry(mode: WindowMode) -> (f64, f64, f64, f64) {
    match mode {
        WindowMode::A => (380.0, 280.0, 300.0, 160.0),
        WindowMode::D => (460.0, 340.0, 320.0, 200.0),
        WindowMode::B => (1040.0, 680.0, 760.0, 480.0),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiWindowState {
    pub mode: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    /// Per-mode remembered size. A single width/height pair cannot work: the
    /// three modes have very different shapes, and restoring the D-mode size in
    /// A mode produced a 460×369 "compact" window.
    #[serde(default)]
    pub sizes: std::collections::BTreeMap<String, [f64; 2]>,
    pub always_on_top: bool,
    pub background_opacity: f64,
    pub click_through: bool,
    #[serde(skip)]
    pub last_save_ms: i64,
}

impl Default for UiWindowState {
    fn default() -> Self {
        Self {
            mode: "A".into(),
            x: None,
            y: None,
            sizes: std::collections::BTreeMap::new(),
            always_on_top: true,
            background_opacity: 0.85,
            click_through: false,
            last_save_ms: 0,
        }
    }
}

const FILE_NAME: &str = "window-state.json";

pub fn load(app: &AppHandle) -> UiWindowState {
    let Ok(dir) = app.path().app_config_dir() else {
        return UiWindowState::default();
    };
    let path = dir.join(FILE_NAME);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return UiWindowState::default();
    };
    let mut state: UiWindowState = serde_json::from_str(&text).unwrap_or_default();
    // Click-through must always start disabled (spec §2.5).
    state.click_through = false;
    // Drop a minimized-window sentinel (Windows reports -32000) so it is never
    // written back and never applied on the next start.
    if let (Some(x), Some(y)) = (state.x, state.y) {
        if !sane_position(x, y) {
            state.x = None;
            state.y = None;
        }
    }
    // Discard sizes recorded while minimized or during a mode switch race.
    state
        .sizes
        .retain(|_, size| size[0] >= 200.0 && size[1] >= 140.0);
    state
        .sizes
        .retain(|_, size| size[0] >= 200.0 && size[1] >= 140.0);
    state.background_opacity = state.background_opacity.clamp(0.40, 1.00);
    if WindowMode::parse(&state.mode).is_none() {
        state.mode = "A".into();
    }
    state
}

pub fn save(app: &AppHandle, state: &UiWindowState) {
    let Ok(dir) = app.path().app_config_dir() else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(FILE_NAME);
    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    if let Ok(text) = serde_json::to_string_pretty(state) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn save_throttled(app: &AppHandle, state: &mut UiWindowState) {
    let now = now_ms();
    if now - state.last_save_ms < 800 {
        return;
    }
    state.last_save_ms = now;
    save(app, state);
}

pub struct EffectOutcome {
    pub applied: bool,
    pub effect: String,
    pub detail: Option<String>,
}

/// Apply native acrylic to the D-mode panel.
///
/// Tauri 2.13 forwards this to `window-vibrancy`; the returned `Ok` means the
/// request reached the platform call. Windows 11 honours acrylic on an
/// undecorated transparent window; if the platform silently ignores it the
/// honest UI still shows the requested state, and the frontend keeps its own
/// translucent layer so the fallback is visible either way.
pub fn apply_glass(window: &WebviewWindow, opacity: f64) -> EffectOutcome {
    let alpha = (opacity.clamp(0.40, 1.00) * 255.0).round() as u8;
    let config = tauri::window::EffectsBuilder::new()
        .effect(Effect::Acrylic)
        .color(Color(24, 24, 27, alpha))
        .build();
    match window.set_effects(config) {
        Ok(()) => EffectOutcome {
            applied: true,
            effect: "acrylic".into(),
            detail: None,
        },
        Err(error) => EffectOutcome {
            applied: false,
            effect: "translucent".into(),
            detail: Some(error.to_string()),
        },
    }
}

pub fn clear_glass(window: &WebviewWindow) -> EffectOutcome {
    match window.set_effects(None::<tauri::utils::config::WindowEffectsConfig>) {
        Ok(()) => EffectOutcome {
            applied: false,
            effect: "none".into(),
            detail: None,
        },
        Err(error) => EffectOutcome {
            applied: false,
            effect: "none".into(),
            detail: Some(error.to_string()),
        },
    }
}

/// Windows reports `-32000` for a minimized window's rect. Persisting that as
/// the last position makes every later start jump off-screen before the
/// rescue pass puts it back, so such coordinates are rejected at both ends.
pub fn sane_position(x: i32, y: i32) -> bool {
    x.abs() < 30_000 && y.abs() < 30_000
}

/// Move a window back into a visible desktop region when the monitor that held
/// it is gone (spec §11.4).
pub fn ensure_on_screen(window: &WebviewWindow) {
    let Ok(monitors) = window.available_monitors() else {
        return;
    };
    if monitors.is_empty() {
        return;
    }
    let Ok(position) = window.outer_position() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let (x, y, w, h) = (
        position.x,
        position.y,
        size.width as i32,
        size.height as i32,
    );

    let visible_area: i64 = monitors
        .iter()
        .map(|monitor: &Monitor| overlap_area(monitor, x, y, w, h))
        .sum();
    let own_area = (w.max(1) as i64) * (h.max(1) as i64);
    if visible_area * 10 >= own_area * 3 {
        return; // at least ~30% of the window is on a real monitor
    }

    let primary = window
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| monitors.first().cloned());
    if let Some(monitor) = primary {
        let mpos = monitor.position();
        let msize = monitor.size();
        let target_x = mpos.x + ((msize.width as i32 - w) / 2).max(0);
        let target_y = mpos.y + ((msize.height as i32 - h) / 2).max(0);
        let _ = window.set_position(PhysicalPosition::new(target_x, target_y));
        tracing::info!("window moved back to the primary monitor");
    }
}

fn overlap_area(monitor: &Monitor, x: i32, y: i32, w: i32, h: i32) -> i64 {
    let mp = monitor.position();
    let ms = monitor.size();
    let left = x.max(mp.x);
    let top = y.max(mp.y);
    let right = (x + w).min(mp.x + ms.width as i32);
    let bottom = (y + h).min(mp.y + ms.height as i32);
    if right <= left || bottom <= top {
        0
    } else {
        (right - left) as i64 * (bottom - top) as i64
    }
}

/// Apply a mode: geometry, decorations, glass. Returns the effect outcome so
/// the caller can persist the truth instead of guessing.
pub fn apply_mode(
    window: &WebviewWindow,
    mode: WindowMode,
    opacity: f64,
) -> EffectOutcome {
    let (width, height, min_width, min_height) = geometry(mode);
    // Decorations first: toggling them changes the non-client area, and doing it
    // after `set_size` makes Windows re-layout and discard the size we just set
    // (D came out 29px taller than asked, B 28px shorter).
    let _ = window.set_decorations(mode != WindowMode::D);
    let _ = window.set_min_size(Some(LogicalSize::new(min_width, min_height)));
    let _ = window.set_size(LogicalSize::new(width, height));

    if mode == WindowMode::D {
        apply_glass(window, opacity)
    } else {
        clear_glass(window)
    }
}






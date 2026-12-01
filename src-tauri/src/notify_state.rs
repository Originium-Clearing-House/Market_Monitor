//! Windows notification availability probe.
//!
//! A toast that is suppressed by Do Not Disturb / Focus assist / the notification
//! master switch still reports success to the caller, so the app cannot tell
//! from the return value whether the user actually saw anything. This module
//! asks the shell (and the per-user notification switch) first, so the window can
//! say "系统通知已静音，预警只在应用内提示" instead of silently losing alerts.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationState {
    /// Whether a toast has a chance of being shown right now.
    pub allowed: bool,
    /// Raw `SHQueryUserNotificationState` value, 0 when the call failed.
    pub code: u32,
    /// Short machine-readable reason: ok / quiet_time / busy / fullscreen /
    /// presentation / not_present / app / toasts_off / unknown.
    pub reason: String,
    /// Human-readable explanation for the status bar / tooltip.
    pub detail: String,
    /// State of the per-user "notifications" master switch, when readable.
    pub toasts_enabled: Option<bool>,
}

// QUERY_USER_NOTIFICATION_STATE
const QUNS_NOT_PRESENT: u32 = 1;
const QUNS_BUSY: u32 = 2;
const QUNS_RUNNING_D3D_FULL_SCREEN: u32 = 3;
const QUNS_PRESENTATION_MODE: u32 = 4;
const QUNS_ACCEPTS_NOTIFICATIONS: u32 = 5;
const QUNS_QUIET_TIME: u32 = 6;
const QUNS_APP: u32 = 7;

#[cfg(windows)]
mod win {

    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryUserNotificationState(state: *mut u32) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            sub_key: *const u16,
            options: u32,
            sam: u32,
            result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            key: isize,
            value_name: *const u16,
            reserved: *mut u32,
            value_type: *mut u32,
            data: *mut u8,
            data_len: *mut u32,
        ) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }

    // HKEY_CURRENT_USER is (HKEY)(LONG)0x80000001, i.e. sign-extended on 64-bit.
    const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
    const KEY_READ: u32 = 0x20019;
    const REG_DWORD: u32 = 4;

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn query_state() -> (u32, bool) {
        let mut code: u32 = 0;
        let hr = unsafe { SHQueryUserNotificationState(&mut code) };
        (code, hr >= 0)
    }

    /// Reads `NOC_GLOBAL_SETTING_TOASTS_ENABLED` (1 = notifications on).
    pub fn toasts_enabled() -> Option<bool> {
        let sub = to_wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Notifications\Settings");
        let name = to_wide("NOC_GLOBAL_SETTING_TOASTS_ENABLED");
        let mut key: isize = 0;
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut key) };
        if rc != 0 || key == 0 {
            return None;
        }
        let mut value_type: u32 = 0;
        let mut data = [0u8; 4];
        let mut len: u32 = 4;
        let rc = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut value_type,
                data.as_mut_ptr(),
                &mut len,
            )
        };
        unsafe { RegCloseKey(key) };
        if rc != 0 || value_type != REG_DWORD {
            return None;
        }
        Some(u32::from_le_bytes(data) != 0)
    }
}

/// Probes the current notification state. Never fails: an unreadable API or
/// registry yields `allowed = true` with an "unknown" reason so the app keeps
/// trying to notify instead of going dark on a false negative.
pub fn query() -> NotificationState {
    if let Ok(forced) = std::env::var("BTMM_NOTIFY_STATE_OVERRIDE") {
        // Acceptance hook: lets the UI be verified without touching the real
        // Windows settings. Never set in normal use.
        let state = forced_state(&forced);
        tracing::info!(
            "notification state overridden to {} (BTMM_NOTIFY_STATE_OVERRIDE)",
            state.reason
        );
        return state;
    }

    #[cfg(windows)]
    {
        let (code, api_ok) = win::query_state();
        let toasts = win::toasts_enabled();
        let toasts_off = toasts == Some(false);

        let (reason, detail) = if !api_ok || code == 0 {
            ("unknown", "无法读取系统通知状态，仍会尝试弹出通知".to_string())
        } else {
            match code {
                QUNS_QUIET_TIME => (
                    "quiet_time",
                    "系统处于「勿扰 / 专注助手」模式，通知不会弹出".to_string(),
                ),
                QUNS_BUSY => (
                    "busy",
                    "系统报告当前忙碌（有全屏或独占应用在前台），通知可能被折叠".to_string(),
                ),
                QUNS_RUNNING_D3D_FULL_SCREEN => (
                    "fullscreen",
                    "全屏游戏或 D3D 独占应用正在运行，通知不会弹出".to_string(),
                ),
                QUNS_PRESENTATION_MODE => {
                    ("presentation", "演示模式已开启，通知被静音".to_string())
                }
                QUNS_NOT_PRESENT => (
                    "not_present",
                    "屏幕已锁定或用户不在，通知会留在通知中心".to_string(),
                ),
                QUNS_ACCEPTS_NOTIFICATIONS | QUNS_APP => (
                    "ok",
                    "系统可弹通知".to_string(),
                ),
                _ => ("unknown", format!("系统通知状态码 {code}")),
            }
        };

        let (reason, detail) = if toasts_off {
            (
                "toasts_off".to_string(),
                "系统「通知」总开关已关闭，任何应用都无法弹出通知".to_string(),
            )
        } else {
            (reason.to_string(), detail)
        };

        let allowed = !toasts_off && matches!(reason.as_str(), "ok" | "unknown");
        return NotificationState {
            allowed,
            code,
            reason,
            detail,
            toasts_enabled: toasts,
        };
    }

    #[cfg(not(windows))]
    {
        NotificationState {
            allowed: true,
            code: 0,
            reason: "unknown".into(),
            detail: "非 Windows 平台".into(),
            toasts_enabled: None,
        }
    }
}

fn forced_state(value: &str) -> NotificationState {
    let (reason, detail) = match value {
        "quiet_time" => ("quiet_time", "系统处于「勿扰 / 专注助手」模式，通知不会弹出"),
        "toasts_off" => ("toasts_off", "系统「通知」总开关已关闭，任何应用都无法弹出通知"),
        "busy" => ("busy", "系统报告当前忙碌（有全屏或独占应用在前台），通知可能被折叠"),
        "fullscreen" => ("fullscreen", "全屏游戏或 D3D 独占应用正在运行，通知不会弹出"),
        "ok" => ("ok", "系统可弹通知"),
        _ => ("unknown", "测试覆盖值无法识别"),
    };
    NotificationState {
        // `unknown` keeps trying to notify: a false negative would silence real
        // alerts, which is worse than a toast nobody sees.
        allowed: matches!(reason, "ok" | "unknown"),
        code: if reason == "ok" { QUNS_ACCEPTS_NOTIFICATIONS } else { 0 },
        reason: reason.to_string(),
        detail: detail.to_string(),
        toasts_enabled: if reason == "toasts_off" { Some(false) } else { None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_states_map_to_expected_verdicts() {
        assert!(forced_state("ok").allowed);
        assert!(!forced_state("quiet_time").allowed);
        assert!(!forced_state("toasts_off").allowed);
        // The master switch is reported so the UI can explain *why*.
        assert_eq!(forced_state("toasts_off").toasts_enabled, Some(false));
        assert!(!forced_state("busy").allowed);
        // An unrecognised value must not silence alerts.
        assert!(forced_state("nonsense").allowed);
        assert_eq!(forced_state("nonsense").reason, "unknown");
    }
}

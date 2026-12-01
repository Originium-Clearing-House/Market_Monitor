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
    /// True unless the shell or the app switch is known to block toasts. An
    /// `unknown` verdict stays true so a false negative cannot silence alerts.
    pub allowed: bool,
    /// allowed / restricted / unknown. This is the field the UI should trust.
    pub verdict: String,
    /// Raw `SHQueryUserNotificationState` value, 0 when the call failed.
    pub code: u32,
    /// Short machine-readable reason: ok / quiet_time / busy / fullscreen /
    /// presentation / not_present / app / toasts_off / app_disabled / unknown.
    pub reason: String,
    /// Human-readable explanation for the status bar / tooltip.
    pub detail: String,
    /// State of the per-user "notifications" master switch, when readable.
    pub toasts_enabled: Option<bool>,
    /// State of this application's own notification switch, when readable.
    pub app_enabled: Option<bool>,
}

/// Tauri registers toasts under the bundle identifier.
const APP_ID: &str = "com.bt.marketmonitor";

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
        read_dword(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Notifications\Settings",
            "NOC_GLOBAL_SETTING_TOASTS_ENABLED",
        )
    }

    /// Reads this application's own `Enabled` value. Windows stores the app
    /// switch under the bundle identifier; a missing key means "no explicit
    /// choice", not "disabled".
    pub fn app_enabled(app_id: &str) -> Option<bool> {
        read_dword(
            &format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Notifications\Settings\{app_id}"),
            "Enabled",
        )
    }

    fn read_dword(sub_key: &str, value_name: &str) -> Option<bool> {
        let sub = to_wide(sub_key);
        let name = to_wide(value_name);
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
/// registry yields `verdict = unknown` so the app keeps trying to notify instead
/// of going dark on a false negative.
pub fn query() -> NotificationState {
    // Acceptance hook: debug/test builds only. A release binary must never let
    // an environment variable impersonate a real system probe.
    if cfg!(debug_assertions) {
        if let Ok(forced) = std::env::var("BTMM_NOTIFY_STATE_OVERRIDE") {
            let state = forced_state(&forced);
            tracing::info!(
                "notification state overridden to {} (BTMM_NOTIFY_STATE_OVERRIDE, debug build)",
                state.reason
            );
            return state;
        }
    }

    #[cfg(windows)]
    {
        let (code, api_ok) = win::query_state();
        let toasts = win::toasts_enabled();
        let app = win::app_enabled(APP_ID);
        let toasts_off = toasts == Some(false);
        let app_off = app == Some(false);

        let (mut reason, mut detail, mut restricted) = if !api_ok || code == 0 {
            (
                "unknown".to_string(),
                "无法读取系统通知状态，仍会尝试弹出通知".to_string(),
                false,
            )
        } else {
            match code {
                // Microsoft documents this as "quiet time" (the older Focus
                // Assist signal). It is not a complete modern Do Not Disturb
                // answer, so the wording must not claim certainty.
                QUNS_QUIET_TIME => (
                    "quiet_time".to_string(),
                    "系统报告处于安静时段（旧 Focus Assist 状态），通知可能被抑制".to_string(),
                    true,
                ),
                QUNS_BUSY => (
                    "busy".to_string(),
                    "系统报告当前忙碌（全屏或独占应用在前台），通知可能被折叠".to_string(),
                    true,
                ),
                QUNS_RUNNING_D3D_FULL_SCREEN => (
                    "fullscreen".to_string(),
                    "全屏游戏或 D3D 独占应用正在运行，通知可能不弹出".to_string(),
                    true,
                ),
                QUNS_PRESENTATION_MODE => (
                    "presentation".to_string(),
                    "演示模式已开启，通知可能被静音".to_string(),
                    true,
                ),
                QUNS_NOT_PRESENT => (
                    "not_present".to_string(),
                    "屏幕已锁定或用户不在，通知会留在通知中心".to_string(),
                    false,
                ),
                QUNS_ACCEPTS_NOTIFICATIONS | QUNS_APP => {
                    ("ok".to_string(), "系统可弹通知".to_string(), false)
                }
                _ => (
                    "unknown".to_string(),
                    format!("系统通知状态码 {code}"),
                    false,
                ),
            }
        };

        if toasts_off {
            reason = "toasts_off".to_string();
            detail = "系统「通知」总开关已关闭，任何应用都无法弹出通知".to_string();
            restricted = true;
        }
        if app_off {
            reason = "app_disabled".to_string();
            detail = "本应用的通知已在系统设置中关闭".to_string();
            restricted = true;
        }

        let verdict = if restricted {
            "restricted"
        } else if reason == "ok" {
            "allowed"
        } else {
            "unknown"
        };
        return NotificationState {
            allowed: verdict != "restricted",
            verdict: verdict.to_string(),
            code,
            reason,
            detail,
            toasts_enabled: toasts,
            app_enabled: app,
        };
    }

    #[cfg(not(windows))]
    {
        NotificationState {
            allowed: true,
            verdict: "unknown".into(),
            code: 0,
            reason: "unknown".into(),
            detail: "非 Windows 平台".into(),
            toasts_enabled: None,
            app_enabled: None,
        }
    }
}

fn forced_state(value: &str) -> NotificationState {
    let (verdict, reason, detail) = match value {
        "quiet_time" => (
            "restricted",
            "quiet_time",
            "系统报告处于安静时段（旧 Focus Assist 状态），通知可能被抑制",
        ),
        "toasts_off" => (
            "restricted",
            "toasts_off",
            "系统「通知」总开关已关闭，任何应用都无法弹出通知",
        ),
        "app_disabled" => (
            "restricted",
            "app_disabled",
            "本应用的通知已在系统设置中关闭",
        ),
        "busy" => (
            "restricted",
            "busy",
            "系统报告当前忙碌（全屏或独占应用在前台），通知可能被折叠",
        ),
        "fullscreen" => (
            "restricted",
            "fullscreen",
            "全屏游戏或 D3D 独占应用正在运行，通知可能不弹出",
        ),
        "ok" => ("allowed", "ok", "系统可弹通知"),
        _ => ("unknown", "unknown", "测试覆盖值无法识别"),
    };
    NotificationState {
        // `unknown` keeps trying to notify: a false negative would silence real
        // alerts, which is worse than a toast nobody sees.
        allowed: verdict != "restricted",
        verdict: verdict.to_string(),
        code: if verdict == "allowed" {
            QUNS_ACCEPTS_NOTIFICATIONS
        } else {
            0
        },
        reason: reason.to_string(),
        detail: detail.to_string(),
        toasts_enabled: if reason == "toasts_off" {
            Some(false)
        } else {
            None
        },
        app_enabled: if reason == "app_disabled" {
            Some(false)
        } else {
            None
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_states_map_to_expected_verdicts() {
        assert_eq!(forced_state("ok").verdict, "allowed");
        assert!(forced_state("ok").allowed);

        // Focus Assist / quiet time and both switches are "restricted", and the
        // wording must not claim a confirmed modern Do Not Disturb state.
        assert_eq!(forced_state("quiet_time").verdict, "restricted");
        assert!(!forced_state("quiet_time").allowed);
        assert!(forced_state("quiet_time").detail.contains("可能"));

        assert_eq!(forced_state("toasts_off").verdict, "restricted");
        assert_eq!(forced_state("toasts_off").toasts_enabled, Some(false));

        assert_eq!(forced_state("app_disabled").verdict, "restricted");
        assert_eq!(forced_state("app_disabled").app_enabled, Some(false));

        // An unreadable system stays "unknown" and keeps trying to notify.
        assert_eq!(forced_state("nonsense").verdict, "unknown");
        assert!(forced_state("nonsense").allowed);
    }

    #[test]
    fn t20_restricted_reasons_are_all_explained() {
        for value in ["quiet_time", "toasts_off", "app_disabled", "busy", "fullscreen"] {
            let state = forced_state(value);
            assert_eq!(state.verdict, "restricted", "{value}");
            assert!(!state.allowed, "{value}");
            assert!(!state.detail.is_empty(), "{value} needs an explanation");
        }
    }
}

// Release builds must not open a console window: it looks like a crash, steals
// focus from the tray/market window and adds a second taskbar entry. Debug builds
// keep the console so panics and tracing output stay visible during development.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    bt_market_monitor_lib::run()
}

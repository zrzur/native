//! The desktop app's own settings (the web's `DesktopConfig` in
//! `settings/user/Native.tsx`, the Tauri app's `config.rs`), kept in
//! `desktop.json`, and what they drive: the tray icon (`tray.rs`), closing
//! to the tray, starting in the tray, the title bar.
//!
//! Not here, with reasons:
//! - "Spell check": GPUI's text fields have no spell checker.
//! - "Hardware acceleration": GPUI always draws with the graphics card
//!   (Direct3D 11) and has no software renderer to switch to.

pub mod tray;

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DesktopConfig {
    /// "Keep running when the window is closed" (the Tauri default: on)
    pub minimise_to_tray: bool,
    /// "Start in the tray" (with "Open Zrzur when the computer starts")
    pub start_minimised_to_tray: bool,
    /// "Zrzur title bar": Zrzur draws its own (changes after a restart)
    pub custom_frame: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self { minimise_to_tray: true, start_minimised_to_tray: false, custom_frame: true }
    }
}

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("desktop.json")
}

pub fn load() -> DesktopConfig {
    std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(c: &DesktopConfig) {
    if let Ok(text) = serde_json::to_string_pretty(c) {
        let _ = std::fs::write(file(), text);
    }
}

/// What the app started with: the title bar changes only after a restart
pub fn started() -> &'static DesktopConfig {
    static STARTED: OnceLock<DesktopConfig> = OnceLock::new();
    STARTED.get_or_init(load)
}

/// Start hidden in the tray: started by the system at login with "Start in
/// the tray" on
pub fn start_hidden() -> bool {
    let c = started();
    cfg!(windows) && c.start_minimised_to_tray && crate::platform::autostart::started_at_login()
}

/// Restart Zrzur: a new copy starts once this one has ended (`--relaunch`
/// waits for the single-instance lock), then this one quits
pub fn relaunch(cx: &mut gpui::App) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg(RELAUNCH_ARG).spawn();
    }
    cx.quit();
}

pub const RELAUNCH_ARG: &str = "--relaunch";

/// Before the single-instance check: a relaunched copy waits (up to 10 s)
/// for the old one to end
pub fn wait_if_relaunched() {
    if std::env::args().any(|a| a == RELAUNCH_ARG) {
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(10) && other_running() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
}

/// The old copy still holds the single-instance lock
#[cfg(windows)]
fn other_running() -> bool {
    use crate::platform::identity::{APP_ID, wide};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let name = wide(&format!("Local\\{APP_ID}.instance"));
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    if h.is_null() {
        return false;
    }
    unsafe { CloseHandle(h) };
    true
}

#[cfg(not(windows))]
fn other_running() -> bool {
    false
}

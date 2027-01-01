//! The desktop app's own settings (the web's `DesktopConfig` in
//! `settings/user/Native.tsx`, the Tauri app's `config.rs`), kept in
//! `desktop.json`, and what they drive: the tray icon (`tray.rs`), closing
//! to the tray, starting in the tray, the title bar.
//!
//! Not here, with reasons:
//! - "Hardware acceleration": GPUI always draws with the graphics card
//!   (Direct3D 11) and has no software renderer to switch to.

#[cfg(target_os = "macos")]
pub mod mac;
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
    /// "Spell check" (`spellchecker`, default on): ui/spellcheck.rs (lane select)
    pub spellchecker: bool,
    /// (lane parity) the main window's size, place and maximised state
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<crate::parity::window_place::WindowPlace>,
    /// (lane toggles) native-only features, each stopped at once when
    /// turned off (no timer or thread left). Maher 2026-12-15 (privacy
    /// first): the clearly optional ones start OFF (game mode, auto idle,
    /// taskbar flash and badge, emoji "Most used"); crash notice, update
    /// check and window place stay on until his decision (K30).
    /// Below-normal priority beside a full-screen game (`game_mode.rs`)
    pub game_mode: bool,
    /// Idle after ten minutes without input (`parity/idle.rs`)
    pub auto_idle: bool,
    /// The taskbar button flashes for a notification (`parity/taskbar.rs`)
    pub taskbar_flash: bool,
    /// The unread count on the taskbar button (`parity/taskbar.rs`)
    pub taskbar_badge: bool,
    /// After a crash, a notice with the log (`parity/crash_notice.rs`)
    pub crash_notice: bool,
    /// Look for a newer Zrzur (`platform/update.rs`)
    pub update_check: bool,
    /// Open the window where it was (`parity/window_place.rs`)
    pub remember_window: bool,
    /// Count the emoji picked for "Most used" (`ui/emoji_prefs.rs`)
    pub emoji_most_used: bool,
    /// A helper process that writes a minidump when Zrzur crashes
    /// (`platform/minidump.rs`): a second zrzur.exe, so off by default
    /// (Maher 2026-12-20: every optional feature starts off)
    pub crash_dumps: bool,
    /// The window is Zrzur Voice: rooms, call and its chat only
    /// (`ui/voice_mode.rs`), off by default
    pub voice_mode: bool,
    /// Where the whole app was before it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_mode_back: Option<crate::parity::window_place::WindowPlace>,
    /// The side of the screen its arrow sits on (`ui/voice_edge.rs`)
    pub voice_edge: crate::ui::voice_edge::Edge,
    /// Zrzur Voice is wanted: its button in the title bar, its arrow and its
    /// keys. Off, nothing of it shows (Maher 2026-12-24)
    pub voice_tools: bool,
    /// The keys that switch to it and show it (`ui/voice_switch.rs`)
    pub voice_keys: crate::ui::voice_switch::Keys,
    /// Streamer mode: what viewers see and when (`ui/stream_privacy.rs`)
    pub streaming: crate::ui::stream_privacy::Choice,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            minimise_to_tray: false,
            start_minimised_to_tray: false,
            custom_frame: true,
            window: None,
            spellchecker: false,
            game_mode: false,
            auto_idle: false,
            taskbar_flash: false,
            taskbar_badge: false,
            crash_notice: false,
            update_check: true,
            remember_window: false,
            emoji_most_used: false,
            crash_dumps: false,
            voice_mode: false,
            voice_mode_back: None,
            voice_edge: Default::default(),
            voice_tools: false,
            voice_keys: Default::default(),
            streaming: Default::default(),
        }
    }
}

/// (lane toggles) The settings now, read without touching the disk (the
/// first call loads `desktop.json`; every save updates it).
pub fn current() -> DesktopConfig {
    let mut slot = CURRENT.lock();
    slot.get_or_insert_with(load).clone()
}

static CURRENT: parking_lot::Mutex<Option<DesktopConfig>> = parking_lot::Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("desktop.json")
}

pub fn load() -> DesktopConfig {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(c: &DesktopConfig) {
    // (lane parity) the window's place is written by window_place.rs only:
    // a settings page's older copy keeps the one on disk
    let mut c = c.clone();
    c.window = load().window;
    write(&c);
}

/// [`save`], but a test run in the person's data folder (`keep_place`) only
/// changes this run
pub fn keep(c: &DesktopConfig) {
    if crate::state::keep_place() {
        *CURRENT.lock() = Some(c.clone());
    } else {
        save(c);
    }
}

/// (lane parity) Keeps the main window's place.
pub fn save_window(place: crate::parity::window_place::WindowPlace) {
    let mut c = load();
    c.window = Some(place);
    write(&c);
}

fn write(c: &DesktopConfig) {
    *CURRENT.lock() = Some(c.clone());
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
    tray::SUPPORTED && c.start_minimised_to_tray && crate::platform::autostart::started_at_login()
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
    if crate::command_line().has(RELAUNCH_ARG) {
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

/// (lane xplat) Linux and macOS: the old copy's socket still answers
#[cfg(unix)]
fn other_running() -> bool {
    crate::platform::instance::other_running()
}

#[cfg(not(any(windows, unix)))]
fn other_running() -> bool {
    false
}

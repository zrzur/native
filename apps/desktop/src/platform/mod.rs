//! What makes the app an installed Windows app (packaging lane): who it is
//! to the system (app id, notifications), one copy at a time, `zrzur://`
//! links, start on login, a crash log, and the update notice.
//!
//! `main` calls [`early`] before GPUI starts and [`start`] once the window
//! is open.

pub mod autostart;
pub mod crash;
pub mod identity;
pub mod instance;
pub mod links;
// (27.0.1) where the memory is, on request (ZRZUR_MEM_REPORT)
pub mod mem_report;
// (lane infra) native crash dumps (local only)
pub mod minidump;
// (release 27, B1) moving from the 26.5 (Tauri) app: settings, one note
pub mod moved;
// lane passkey: the system's passkey dialog (Windows WebAuthn)
pub mod passkey;
/// (secfix) owner-only named pipes, the client at the other end
#[cfg(windows)]
pub mod pipe_security;
pub mod services;
// (0058) whether the window can be seen (redraws that only show time skip)
pub mod sight;
// lane select: the system spell checker per OS (ui/spellcheck.rs)
pub mod spell;
pub mod trim;
pub mod update;

use gpui::{AnyWindowHandle, App, Entity};

use crate::state::AppState;

/// Before GPUI: the crash log, the single-instance check and the app id.
/// `false`: Zrzur already runs and was asked to come forward (with the
/// link this start was given); this process should end.
pub fn early() -> bool {
    crash::install();
    if !instance::acquire() {
        return false;
    }
    // (release 27, B1) the installer replaced the 26.5 app: its settings
    // first, before the language and the window's settings are read
    moved::import();
    // (lane infra) native faults leave a minidump in the data folder
    minidump::start();
    mem_report::start();
    identity::register();
    // a toast clicked after Zrzur closed starts it and is answered here
    #[cfg(windows)]
    crate::parity::toast_activator::start();
    true
}

/// After the window opened: links from the start arguments and from later
/// starts, and the update check.
pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    links::start(state.clone(), window, cx);
    update::start(state, cx);
}

//! (lane dlgmsg) dialogs ported from `components/modal/modals`.

use gpui::{App, Entity, Window};

use crate::state::AppState;

/// Development command `modal <name> [args]` for the dialogs of this file;
/// returns whether the name was one of them.
pub fn dev_modal(name: &str, args: &[String], window: &mut Window, cx: &mut App, state: &Entity<AppState>) -> bool {
    let _ = (name, args, window, cx, state);
    false
}

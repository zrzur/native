//! (being ported)

use gpui::{App, Entity, Window};

use crate::state::AppState;

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them.
pub fn dev_open(name: &str, args: &[&str], window: &mut Window, cx: &mut App, state: &Entity<AppState>) -> bool {
    let _ = (name, args, window, cx, state);
    false
}

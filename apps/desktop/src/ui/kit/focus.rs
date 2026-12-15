//! Keyboard focus (review item 6): the web moves between controls with
//! Tab / Shift+Tab and draws `outline: 2px solid --z-focus` with a 2px
//! offset on the focused one (`:focus-visible`). The kit's controls are tab
//! stops (`tab_index(0)`) that keep the focus where it is on a mouse press,
//! as browsers do for buttons; Enter and Space press the focused one
//! (GPUI's keyboard click). This file binds the two keys and moves focus.

use gpui::{App, InteractiveElement, KeyBinding};

gpui::actions!(zrzur_kit, [FocusNext, FocusPrev]);

/// The keys, once before the first window. Fields and dialogs that bind Tab
/// in their own key context keep it (a context binding wins).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrev, None),
    ]);
}

/// On a window's root element: Tab and Shift+Tab move the focus.
pub fn root<E: InteractiveElement>(e: E) -> E {
    e.on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrev, window, cx| window.focus_prev(cx))
}

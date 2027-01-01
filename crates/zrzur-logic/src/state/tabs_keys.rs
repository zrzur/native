//! `components/state/stores/tabsKeys.ts`: which key press is a tab command
//! (in-app tabs, P7-19).
//!
//! Two sets. The shortcuts screen's `tab_…` shortcuts work everywhere and
//! can be changed ([`tab_shortcut`]). On top of them the desktop app takes
//! browser-like keys ([`tab_key_for`]), which a browser keeps for its own
//! tabs:
//! - Ctrl+T new tab (opens the quick switcher), Ctrl+W close the tab
//! - Ctrl+Tab / Ctrl+Shift+Tab next / previous, wrapping around
//! - Ctrl+1 … Ctrl+8 a tab by its position, Ctrl+9 the last tab (as browsers)
//! - Ctrl+PageDown / Ctrl+PageUp next / previous (Windows and Linux)
//! - Ctrl+Shift+P pin or unpin the tab
//! - Ctrl+Shift+T the last closed tab back
//!
//! Ctrl is Command on a Mac, except for Tab; on a Mac Command+W stays
//! "close window".

/// `TabKey`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKey {
    New,
    Close,
    Pin,
    /// +1 next, -1 previous
    Cycle(i8),
    /// 0-based position
    Position(usize),
    /// the last tab (Ctrl+9, as in browsers)
    Last,
    Split,
    SplitFocus,
    Swap,
    Reopen,
    Duplicate,
}

/// `tabShortcut`: the tab command of a shortcut id on the shortcuts screen.
pub fn tab_shortcut(id: &str) -> Option<TabKey> {
    Some(match id {
        "tab_new" => TabKey::New,
        "tab_close" => TabKey::Close,
        "tab_pin" => TabKey::Pin,
        "tab_next" => TabKey::Cycle(1),
        "tab_previous" => TabKey::Cycle(-1),
        "tab_split" => TabKey::Split,
        "tab_split_focus" => TabKey::SplitFocus,
        "tab_swap" => TabKey::Swap,
        "tab_reopen" => TabKey::Reopen,
        "tab_duplicate" => TabKey::Duplicate,
        _ => return None,
    })
}

/// The parts of a `KeyboardEvent` read (`KeyLike`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyLike {
    /// `KeyboardEvent.code` ("KeyT", "Digit1", "Tab", ...)
    pub code: String,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
    /// An input method is composing (`isComposing` / keyCode 229)
    pub is_composing: bool,
}

/// `tabKeyFor`: the tab command a key press means, if any. `is_mac` is
/// `platform === "mac"`; `native` whether this is the desktop app (the
/// browser never takes these keys).
pub fn tab_key_for(event: &KeyLike, is_mac: bool, native: bool) -> Option<TabKey> {
    if !native || event.is_composing || event.alt {
        return None;
    }

    // Ctrl+Tab on every system (Command+Tab switches apps on a Mac)
    if event.code == "Tab" && event.ctrl && !event.meta {
        return Some(TabKey::Cycle(if event.shift { -1 } else { 1 }));
    }

    // Ctrl+PageDown / Ctrl+PageUp, as browsers on Windows and Linux
    if !is_mac && event.ctrl && !event.meta && !event.shift {
        match event.code.as_str() {
            "PageDown" => return Some(TabKey::Cycle(1)),
            "PageUp" => return Some(TabKey::Cycle(-1)),
            _ => {}
        }
    }

    let modifier = if is_mac {
        event.meta && !event.ctrl
    } else {
        event.ctrl
    };
    if !modifier || (!is_mac && event.meta) {
        return None;
    }

    if !event.shift {
        if event.code == "KeyT" {
            return Some(TabKey::New);
        }
        if event.code == "KeyW" && !is_mac {
            return Some(TabKey::Close);
        }
        // ^Digit([1-9])$
        if let Some(d) = event.code.strip_prefix("Digit") {
            if d == "9" {
                return Some(TabKey::Last);
            }
            if d.len() == 1 && matches!(d.as_bytes()[0], b'1'..=b'8') {
                return Some(TabKey::Position((d.as_bytes()[0] - b'1') as usize));
            }
        }
        return None;
    }
    match event.code.as_str() {
        "KeyP" => Some(TabKey::Pin),
        // Ctrl+Shift+T, as in browsers: the last closed tab back
        "KeyT" => Some(TabKey::Reopen),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: &str) -> KeyLike {
        KeyLike {
            code: code.into(),
            ..Default::default()
        }
    }
    fn ctrl(code: &str) -> KeyLike {
        KeyLike {
            ctrl: true,
            ..key(code)
        }
    }
    fn ctrl_shift(code: &str) -> KeyLike {
        KeyLike {
            shift: true,
            ..ctrl(code)
        }
    }
    fn meta(code: &str) -> KeyLike {
        KeyLike {
            meta: true,
            ..key(code)
        }
    }

    // ---- tabsKeys.test.ts ----

    #[test]
    fn never_taken_in_the_browser() {
        for event in [
            ctrl("KeyT"),
            ctrl("KeyW"),
            ctrl("Tab"),
            ctrl("Digit1"),
            ctrl_shift("KeyP"),
        ] {
            assert_eq!(tab_key_for(&event, false, false), None);
        }
    }

    #[test]
    fn windows_linux_desktop() {
        assert_eq!(tab_key_for(&ctrl("KeyT"), false, true), Some(TabKey::New));
        assert_eq!(tab_key_for(&ctrl("KeyW"), false, true), Some(TabKey::Close));
        assert_eq!(
            tab_key_for(&ctrl("Tab"), false, true),
            Some(TabKey::Cycle(1))
        );
        assert_eq!(
            tab_key_for(&ctrl_shift("Tab"), false, true),
            Some(TabKey::Cycle(-1))
        );
        assert_eq!(
            tab_key_for(&ctrl("Digit3"), false, true),
            Some(TabKey::Position(2))
        );
        assert_eq!(
            tab_key_for(&ctrl_shift("KeyP"), false, true),
            Some(TabKey::Pin)
        );
    }

    #[test]
    fn leaves_other_keys_alone() {
        assert_eq!(tab_key_for(&ctrl("Digit0"), false, true), None);
        // Zrzur's own Ctrl+Shift+<digit> shortcuts stay
        assert_eq!(tab_key_for(&ctrl_shift("Digit4"), false, true), None);
        assert_eq!(
            tab_key_for(
                &KeyLike {
                    alt: true,
                    ..ctrl("KeyT")
                },
                false,
                true
            ),
            None
        );
        assert_eq!(tab_key_for(&key("KeyT"), false, true), None);
        assert_eq!(
            tab_key_for(
                &KeyLike {
                    is_composing: true,
                    ..ctrl("KeyT")
                },
                false,
                true
            ),
            None
        );
    }

    #[test]
    fn mac_command_control_tab_and_command_w() {
        assert_eq!(tab_key_for(&meta("KeyT"), true, true), Some(TabKey::New));
        assert_eq!(tab_key_for(&ctrl("KeyT"), true, true), None);
        assert_eq!(tab_key_for(&meta("KeyW"), true, true), None);
        assert_eq!(
            tab_key_for(&ctrl("Tab"), true, true),
            Some(TabKey::Cycle(1))
        );
        assert_eq!(tab_key_for(&meta("Digit9"), true, true), Some(TabKey::Last));
    }

    #[test]
    fn maps_each_tab_shortcut() {
        assert_eq!(tab_shortcut("tab_new"), Some(TabKey::New));
        assert_eq!(tab_shortcut("tab_close"), Some(TabKey::Close));
        assert_eq!(tab_shortcut("tab_next"), Some(TabKey::Cycle(1)));
        assert_eq!(tab_shortcut("tab_previous"), Some(TabKey::Cycle(-1)));
        assert_eq!(tab_shortcut("tab_pin"), Some(TabKey::Pin));
        assert_eq!(tab_shortcut("tab_split"), Some(TabKey::Split));
        assert_eq!(tab_shortcut("tab_split_focus"), Some(TabKey::SplitFocus));
        assert_eq!(tab_shortcut("tab_swap"), Some(TabKey::Swap));
        assert_eq!(tab_shortcut("tab_reopen"), Some(TabKey::Reopen));
        assert_eq!(tab_shortcut("tab_duplicate"), Some(TabKey::Duplicate));
        assert_eq!(tab_shortcut("toggle_mute"), None);
    }

    // ---- extra ----

    #[test]
    fn ctrl_9_is_the_last_tab_and_page_keys_cycle() {
        assert_eq!(
            tab_key_for(&ctrl("Digit9"), false, true),
            Some(TabKey::Last)
        );
        assert_eq!(
            tab_key_for(&ctrl("Digit8"), false, true),
            Some(TabKey::Position(7))
        );
        assert_eq!(
            tab_key_for(&ctrl("PageDown"), false, true),
            Some(TabKey::Cycle(1))
        );
        assert_eq!(
            tab_key_for(&ctrl("PageUp"), false, true),
            Some(TabKey::Cycle(-1))
        );
        // Ctrl+Shift+PageDown moves a tab in browsers: not ours
        assert_eq!(tab_key_for(&ctrl_shift("PageDown"), false, true), None);
        // a Mac's Control+PageDown is not a tab key
        assert_eq!(tab_key_for(&ctrl("PageDown"), true, true), None);
    }

    #[test]
    fn ctrl_shift_t_reopens_and_meta_blocks_on_windows() {
        assert_eq!(
            tab_key_for(&ctrl_shift("KeyT"), false, true),
            Some(TabKey::Reopen)
        );
        assert_eq!(
            tab_key_for(
                &KeyLike {
                    meta: true,
                    ..ctrl("KeyT")
                },
                false,
                true
            ),
            None
        );
    }
}

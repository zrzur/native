//! Port of `components/client/pageFocus.ts`.
//!
//! Whether the person is looking at this window: what decides that a message
//! on screen is read and that a notification is not needed. On the web,
//! `document.hasFocus()` can answer false in the macOS app's web view while
//! its window is in front; there, a visible window that has not lost focus
//! since it last had it counts as focused. Native: pass the window's own
//! focus (`has_focus`), visibility, and whether a blur came after the last
//! focus; `mac_app` keeps the web's Mac rule for parity.

/// Input of [`focused_from`]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusInput {
    pub has_focus: bool,
    pub visible: bool,
    /// The window lost focus and has not got it back
    pub blurred: bool,
    pub mac_app: bool,
}

/// The answer, from what the window knows
pub fn focused_from(input: FocusInput) -> bool {
    if input.has_focus {
        return true;
    }
    input.mac_app && input.visible && !input.blurred
}

/// The blur/focus listener's state (`blurred`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusTracker {
    pub blurred: bool,
}

impl FocusTracker {
    pub fn on_blur(&mut self) {
        self.blurred = true;
    }
    pub fn on_focus(&mut self) {
        self.blurred = false;
    }
    /// `pageFocused()`
    pub fn page_focused(&self, has_focus: bool, visible: bool, mac_app: bool) -> bool {
        focused_from(FocusInput {
            has_focus,
            visible,
            blurred: self.blurred,
            mac_app,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(mac_app: bool) -> FocusInput {
        FocusInput {
            has_focus: false,
            visible: true,
            blurred: false,
            mac_app,
        }
    }

    #[test]
    fn believes_has_focus() {
        assert!(focused_from(FocusInput {
            has_focus: true,
            ..base(false)
        }));
    }

    #[test]
    fn keeps_no_except_mac_app() {
        assert!(!focused_from(base(false)));
    }

    #[test]
    fn visible_mac_window_never_blurred_counts() {
        assert!(focused_from(base(true)));
    }

    #[test]
    fn mac_window_blurred_or_hidden_does_not() {
        assert!(!focused_from(FocusInput {
            blurred: true,
            ..base(true)
        }));
        assert!(!focused_from(FocusInput {
            visible: false,
            ..base(true)
        }));
        let mut t = FocusTracker::default();
        t.on_blur();
        assert!(!t.page_focused(false, true, true));
        t.on_focus();
        assert!(t.page_focused(false, true, true));
    }
}

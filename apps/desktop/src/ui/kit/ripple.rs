//! `components/design/Ripple.tsx` (`.z-control-feedback` of
//! zrzur-controls.css): a layer of the control's own colour over it, 4% on
//! hover and 8% while pressed, nothing when disabled. Put it first in a
//! control that has `.group(group)` and `.relative()`.

use gpui::{Div, Hsla, InteractiveElement, SharedString, Styled, div};

pub fn ripple(group: impl Into<SharedString>, color: Hsla, disabled: bool) -> Div {
    let group: SharedString = group.into();
    let base = div()
        .absolute()
        .inset_0()
        .rounded_inherit_shim()
        .bg(color)
        .opacity(0.);
    if disabled {
        return base;
    }
    // the 8% pressed layer needs a stateful element: controls darken
    // themselves with `.active` instead
    base.group_hover(group, |s| s.opacity(0.04))
}

/// GPUI has no `border-radius: inherit`; the parent clips instead
/// (`overflow_hidden`), so this does nothing but keep the call readable.
trait RoundedInherit {
    fn rounded_inherit_shim(self) -> Self;
}

impl RoundedInherit for Div {
    fn rounded_inherit_shim(self) -> Self {
        self
    }
}

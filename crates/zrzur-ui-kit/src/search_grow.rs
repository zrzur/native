//! (lane buttons) `SearchBox.tsx` `SearchField`'s motion: 200 px at rest,
//! 300 px while it has the keyboard or holds words
//! (`&:focus-within, &:has(input:not(:placeholder-shown))`), back again when
//! it is left empty; `transition: width 160ms ease, border-color 160ms ease,
//! box-shadow 220ms ease, color 160ms ease` (none on reduced motion). While
//! open: the accent border, the field focus shadow and the magnifier in the
//! accent's text step. Hover: a 18% frame.

use gpui::{
    App, ElementId, Hsla, InteractiveElement as _, ParentElement as _, Styled as _, Window, px,
};

use super::presence::{Curve, lerp_color, tween};

pub const REST_W: f32 = 200.;
pub const OPEN_W: f32 = 300.;

/// The width to draw now (tweened 160 ms `ease`).
pub fn width(id: impl Into<ElementId>, active: bool, window: &mut Window, cx: &mut App) -> f32 {
    tween(
        id,
        if active { OPEN_W } else { REST_W },
        160,
        Curve::Ease,
        window,
        cx,
    )
}

/// The field box with its open look eased in: `t` from [`progress`].
pub fn field(id: &'static str, t: f32) -> gpui::Stateful<gpui::Div> {
    let tk = crate::tok::current();
    let rtl = crate::is_rtl();
    let border = lerp_color(tk.field_border, tk.accent, t);
    let magnifier = lerp_color(tk.fg_muted, tk.accent_text, t);
    let hover_border = tk.fg_primary.opacity(0.18);
    // (lane inputs) the text fields' focus ring
    let shadow = super::text_field::focus_glow(tk.accent, t);
    let open = t > 0.5;
    super::hrow()
        .id(id)
        .flex_none()
        .h(px(32.))
        .gap(px(8.))
        .items_center()
        .when_dir(rtl)
        .rounded(px(super::shape::field()))
        .bg(tk.field_bg)
        .border_1()
        .border_color(border)
        .when_open(!open, hover_border)
        .shadow(shadow)
        .cursor_text()
        .child(super::icon::icon("magnifying-glass", 16., magnifier))
}

/// 0 → 1 as the field opens (the colour and shadow transition, 160 ms `ease`).
pub fn progress(id: impl Into<ElementId>, active: bool, window: &mut Window, cx: &mut App) -> f32 {
    tween(
        id,
        if active { 1. } else { 0. },
        160,
        Curve::Ease,
        window,
        cx,
    )
}

trait SearchExt: Sized {
    fn when_dir(self, rtl: bool) -> Self;
    fn when_open(self, hover: bool, c: Hsla) -> Self;
}

impl SearchExt for gpui::Stateful<gpui::Div> {
    fn when_dir(self, rtl: bool) -> Self {
        if rtl {
            self.pr(px(12.)).pl(px(4.))
        } else {
            self.pl(px(12.)).pr(px(4.))
        }
    }
    fn when_open(self, hover: bool, c: Hsla) -> Self {
        if hover {
            self.hover(move |d| d.border_color(c))
        } else {
            self
        }
    }
}

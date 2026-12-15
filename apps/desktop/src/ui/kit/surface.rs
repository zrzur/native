//! The shared surfaces: the one box of `styles.css` (`--z-box-*`, every
//! card, panel and group of rows), the floating sheet of menus, tooltips,
//! dropdowns and snackbars (`--z-float-sheen, --z-popover-bg`, 1px
//! `--z-popover-border`, `--z-popover-lift`), and the focus ring.

use gpui::{App, BoxShadow, Div, Hsla, Styled, div, point, px};
use gpui_component::v_flex;

use super::tokens;

/// `--z-box-*`: radius 16 (`--z-shape-card`), 1px card border, the card
/// fill and lift. A column, clipped.
pub fn panel(cx: &App) -> Div {
    let t = tokens(cx);
    v_flex()
        .w_full()
        .overflow_hidden()
        .rounded(px(t.box_radius()))
        .border_1()
        .border_color(t.box_border())
        .bg(t.box_bg())
        .shadow(t.card_lift())
}

/// A floating sheet (menus, dropdowns, pop-ups): `--z-shape-menu` (12),
/// popover border, the sheen over `--z-popover-bg`, `--z-popover-lift`.
pub fn popover(cx: &App) -> Div {
    let t = tokens(cx);
    v_flex()
        .rounded(px(t.shape_menu()))
        .border_1()
        .border_color(t.popover_border)
        .bg(t.popover_bg)
        .text_color(t.fg_primary)
        .shadow(t.popover_lift())
}

/// The inset hairline between rows of a box (`inset 0 1px 0
/// --z-border-subtle`), drawn as a 1px line at the top of a row.
pub fn row_rule(cx: &App) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(1.))
        .bg(tokens(cx).border_subtle)
}

/// `outline: 2px solid --z-focus` (drawn as a 2px ring around the box;
/// GPUI has no outline-offset).
pub fn focus_ring(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

/// A 1px ring (`0 0 0 1px`), e.g. a focused field's accent ring.
pub fn ring_1(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    }]
}

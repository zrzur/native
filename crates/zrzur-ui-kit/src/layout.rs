//! `components/layout`: `Column` / `Row` (flex with the web's gap tokens:
//! xs 2, sm 4, s 6, md 8, l 12, lg 15, xl 32), `Main` (grows, padding 0 12,
//! `--z-bg-shell`) and `Header` (56 high, gap 10, semibold, a
//! `--z-border-subtle` line under it; primary: padding 0 20 on
//! `--z-bg-shell`; secondary: padding 0 16 on `--z-bg-nav`).

use gpui::{App, FontWeight, Styled, px};
use gpui_component::v_flex;

use super::{hrow, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Gap {
    None,
    Xs,
    Sm,
    S,
    #[default]
    Md,
    L,
    Lg,
    Xl,
}

impl Gap {
    pub fn px(self) -> f32 {
        match self {
            Gap::None => 0.,
            Gap::Xs => 2.,
            Gap::Sm => 4.,
            Gap::S => 6.,
            Gap::Md => 8.,
            Gap::L => 12.,
            Gap::Lg => 15.,
            Gap::Xl => 32.,
        }
    }
}

/// `<Column gap>`
pub fn column(gap: Gap) -> gpui::Div {
    v_flex().gap(px(gap.px()))
}

/// `<Row gap>` (mirrors in right-to-left), items centred.
pub fn row(gap: Gap) -> gpui::Div {
    hrow().items_center().gap(px(gap.px()))
}

/// `<Main>`
pub fn main(cx: &App) -> gpui::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .px(px(12.))
        .bg(tokens(cx).bg_shell)
}

/// `<Header palette="primary" | "secondary">`
pub fn header(secondary: bool, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    hrow()
        .flex_none()
        .w_full()
        .h(px(56.))
        .gap(px(10.))
        .items_center()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.fg_primary)
        .border_b_1()
        .border_color(t.border_subtle)
        .px(px(if secondary { 16. } else { 20. }))
        .bg(if secondary { t.bg_nav } else { t.bg_shell })
}

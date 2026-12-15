//! `components/floating/Tooltip.tsx` `TooltipBase`: at most 260 wide,
//! padding 6/10, radius `--z-radius` (10), 13/20 medium in
//! `--z-fg-primary`, the floating sheet (sheen over `--z-popover-bg`),
//! 1px `--z-popover-border`, `--z-popover-lift`. Shown 5px from its
//! anchor by GPUI. Use: `.tooltip(kit::tooltip("text"))` on an element
//! with an id.

use gpui::{
    AnyView, App, AppContext, Context, FontWeight, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, px,
};

use super::tokens;

pub struct Tooltip {
    text: SharedString,
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        // GPUI places the tooltip at the pointer; a small gap keeps it off
        // the anchor as `offset(5)` does on the web
        div().pt(px(5.)).child(
            div()
                .max_w(px(260.))
                .py(px(6.))
                .px(px(10.))
                .rounded(px(t.radius))
                .text_size(px(13.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.fg_primary)
                .bg(t.popover_bg)
                .border_1()
                .border_color(t.popover_border)
                .shadow(t.popover_lift())
                .child(self.text.clone()),
        )
    }
}

/// The tooltip builder for `.tooltip(..)`.
pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
}

/// The tooltip's box on its own (for a gallery or a pinned hint).
pub fn tooltip_box(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    div()
        .max_w(px(260.))
        .py(px(6.))
        .px(px(10.))
        .rounded(px(t.radius))
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.fg_primary)
        .bg(t.popover_bg)
        .border_1()
        .border_color(t.popover_border)
        .shadow(t.popover_lift())
        .child(text.into())
}

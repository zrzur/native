//! What the steps of planning an event are made of (Maher 2026-12-22: the
//! same steps and measures as Discord's): the line of steps, the heading,
//! the choices of a place and the field labels.

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;

use crate::theme::Palette;
use crate::ui::dir_text::{says, says_line};
use crate::ui::settings::parts::{self, hrow};

/// Inside a step: 440 px, two fields side by side 212 each, 16 px apart
pub const WIDE: f32 = 440.;
pub const HALF: f32 = 212.;
/// The cover, 16:9 of the width
pub const COVER: f32 = 247.;
/// The dialog: the content, 16 px a side and its border
pub const DIALOG: u32 = 474;

/// The steps along the top: a bar and a word each, the current one in the
/// accent. A step already passed can be pressed to go back to it.
pub fn steps_line(
    p: &Palette,
    words: Vec<String>,
    now: usize,
    reached: usize,
    on_step: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let (accent, accent_text, muted, primary) = (p.accent, p.accent_text, p.fg_muted, p.fg_primary);
    hrow()
        .flex_none()
        .w_full()
        .gap(px(8.))
        .mb(px(20.))
        .children(words.into_iter().enumerate().map(|(i, word)| {
            let here = i == now;
            let open = !here && i <= reached;
            let f = on_step.clone();
            v_flex()
                .id(("event-step", i))
                .role(gpui::Role::Button)
                .aria_label(word.clone())
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .text_size(px(12.))
                // 18: the dots of a final ي stay whole
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if here { accent_text } else { muted })
                .when(open, |d| {
                    d.cursor_pointer().hover(move |d| d.text_color(primary)).on_click(move |_, window, cx| f(i, window, cx))
                })
                .child(div().w_full().h(px(4.)).rounded_full().bg(if here { accent } else { muted.opacity(0.7) }))
                .child(div().w_full().truncate().child(says_line(word)))
        }))
        .into_any_element()
}

/// The question of a step, and one line under it.
pub fn heading(p: &Palette, title: String, line: String) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(4.))
        .child(
            div()
                .w_full()
                .text_size(px(24.))
                .line_height(px(30.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.header_primary)
                .child(says(title)),
        )
        .child(div().w_full().text_size(px(14.)).line_height(px(18.)).text_color(p.fg_secondary).child(says(line)))
        .into_any_element()
}

/// One place to choose: the ring, its sign and name, a line about it.
pub fn choice(
    p: &Palette,
    id: &'static str,
    icon: L,
    label: String,
    line: String,
    on: bool,
    on_pick: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (accent, muted, primary) = (p.accent, p.fg_muted, p.fg_primary);
    hrow()
        .id(id)
        .group(id)
        .role(gpui::Role::RadioButton)
        .aria_label(label.clone())
        .w_full()
        .items_start()
        .gap(px(12.))
        .cursor_pointer()
        .on_click(move |_, window, cx| on_pick(window, cx))
        .child(
            div()
                .flex_none()
                .size(px(20.))
                .rounded_full()
                .border(px(if on { 6. } else { 1. }))
                .border_color(if on { accent } else { muted })
                .when(!on, |d| d.group_hover(id, move |d| d.border_color(primary))),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(
                    hrow()
                        .w_full()
                        .gap(px(4.))
                        .items_center()
                        .text_size(px(16.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.fg_primary)
                        .child(Icon::new(icon).size(px(20.)).text_color(p.fg_primary))
                        .child(div().flex_1().min_w_0().child(says_line(label))),
                )
                .child(div().w_full().text_size(px(14.)).line_height(px(18.)).text_color(p.fg_secondary).child(says(line))),
        )
        .into_any_element()
}

/// A field's name (16 px); a red star when it must be filled.
pub fn label(p: &Palette, text: String, required: bool) -> gpui::Div {
    hrow()
        .w_full()
        .gap(px(4.))
        .text_size(px(16.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.fg_primary)
        .child(div().min_w_0().child(says_line(text)))
        .when(required, |d| d.child(div().text_color(p.danger).child("*")))
}

/// A name over its field, 8 px apart.
pub fn labelled(p: &Palette, text: String, required: bool, field: impl IntoElement) -> gpui::Div {
    v_flex().w_full().min_w_0().gap(px(8.)).child(label(p, text, required)).child(field)
}

/// A small line of the review: its sign, then the words.
pub fn fact(p: &Palette, icon: L, text: impl Into<SharedString>) -> AnyElement {
    hrow()
        .w_full()
        .items_start()
        .gap(px(8.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(p.fg_secondary)
        .child(div().flex_none().h(px(20.)).flex().items_center().child(Icon::new(icon).size(px(16.)).text_color(p.fg_muted)))
        .child(div().flex_1().min_w_0().child(crate::ui::dir_text::auto_at(text.into(), crate::ui::is_rtl())))
        .into_any_element()
}

/// The quiet button that opens the rest of the options.
pub fn more_button(p: &Palette, open: bool, on_click: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    parts::button(
        p,
        "event-more",
        if open { zrzur_i18n::t("Fewer options") } else { zrzur_i18n::t("More options") }.into_owned(),
        parts::Variant::Tonal,
    )
    .on_click(move |_, window, cx| on_click(window, cx))
    .into_any_element()
}

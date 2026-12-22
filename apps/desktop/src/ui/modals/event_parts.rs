//! What every creation card is made of (Maher 2026-12-22: the same steps and
//! measures as Discord's event editor, one design for everything people
//! make): the line of steps, the heading, the choices and the field labels.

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
/// what a box holds between its margins
pub const INNER: f32 = 440.;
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
    heading_of(p, Some(says(title)), (!line.is_empty()).then(|| says(line)))
}

/// The head of every box, from what it is made of.
pub fn heading_of(p: &Palette, title: Option<AnyElement>, line: Option<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(4.))
        .when_some(title, |d, title| {
            d.child(
                div()
                    .w_full()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.header_primary)
                    .child(title),
            )
        })
        .when_some(line, |d, line| {
            d.child(div().w_full().text_size(px(14.)).line_height(px(20.)).text_color(p.fg_secondary).child(line))
        })
        .into_any_element()
}

/// One thing to choose: the ring, its sign and name, a line about it.
pub fn choice(
    p: &Palette,
    id: &'static str,
    icon: L,
    label: String,
    line: String,
    on: bool,
    on_pick: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let sign = Icon::new(icon).size(px(20.)).text_color(p.fg_primary).into_any_element();
    choice_of(p, id, sign, label, line, on, false, None, on_pick)
}

/// [`choice`] with a drawn sign (20 px), one that cannot be picked (`off`)
/// and something after its name (a lock).
#[allow(clippy::too_many_arguments)]
pub fn choice_of(
    p: &Palette,
    id: &'static str,
    sign: AnyElement,
    label: String,
    line: String,
    on: bool,
    off: bool,
    after: Option<AnyElement>,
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
        .when(off, |d| d.opacity(0.6))
        .when(!off, |d| d.cursor_pointer().on_click(move |_, window, cx| on_pick(window, cx)))
        .child(
            div()
                .flex_none()
                .size(px(20.))
                .rounded_full()
                .border(px(if on { 6. } else { 1. }))
                .border_color(if on { accent } else { muted })
                .when(!on && !off, |d| d.group_hover(id, move |d| d.border_color(primary))),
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
                        .child(sign)
                        .child(div().flex_1().min_w_0().child(says_line(label)))
                        .children(after),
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

/// [`labelled`] for a text: its count shows when the end is near, and what is
/// wrong with it (or a hint) stands under it.
pub fn text_part(p: &Palette, text: String, required: bool, (len, max): (usize, usize), field: impl IntoElement, wrong: Option<String>) -> gpui::Div {
    labelled(p, text, required, field)
        .when(len * 10 >= max * 8, |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(if len * 10 >= max * 9 { p.warning } else { p.fg_muted })
                    .child(format!("{len}/{max}")),
            )
        })
        .when_some(wrong, |d, w| d.child(div().w_full().text_size(px(12.)).line_height(px(16.)).text_color(p.error).child(says(w))))
}

/// A quiet line under a field or a group.
pub fn hint(p: &Palette, text: String) -> gpui::Div {
    div().w_full().text_size(px(13.)).line_height(px(18.)).text_color(p.fg_muted).child(says(text))
}

/// A setting that is on or off, in its own box: the name, a line, the switch.
pub fn switch_box(
    p: &Palette,
    id: &'static str,
    icon: Option<L>,
    title: String,
    line: String,
    on: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let mut row = parts::row(id, title).control(parts::toggle(p, SharedString::from(format!("{id}-toggle")), on, change));
    if let Some(icon) = icon {
        row = row.icon(icon);
    }
    if !line.is_empty() {
        row = row.description(line);
    }
    parts::untitled().row(row).render(p).into_any_element()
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

/// "I agree to <0>…</0>": the words with the link to the rules, the switch
/// at the end. A press on the row turns it; the link opens the page.
pub fn agree_row(
    p: &Palette,
    id: &'static str,
    words: &str,
    url: &'static str,
    on: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let change = std::rc::Rc::new(change);
    let mut label = hrow().flex_wrap().flex_1().min_w_0();
    for node in zrzur_i18n::parse_rich(words) {
        match node {
            zrzur_i18n::RichNode::Text(s) => label = label.child(div().child(s)),
            zrzur_i18n::RichNode::Element { children, .. } => {
                let text: String = children
                    .into_iter()
                    .filter_map(|c| if let zrzur_i18n::RichNode::Text(s) = c { Some(s.to_string()) } else { None })
                    .collect();
                label = label.child(
                    div()
                        .id(SharedString::from(format!("{id}-link")))
                        .text_color(p.link)
                        .underline()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(url);
                        })
                        .child(text),
                );
            }
        }
    }
    let row = change.clone();
    hrow()
        .id(id)
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(p.fg_secondary)
        .cursor_pointer()
        .on_click(move |_, window, cx| row(!on, window, cx))
        .child(label)
        .child(parts::toggle(p, SharedString::from(format!("{id}-toggle")), on, move |v, window, cx| change(v, window, cx)))
}

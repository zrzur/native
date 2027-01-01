//! A designed ticket message, after the web's `tickets/MessageStudio.tsx`,
//! in a smaller form: start from one of the place's templates, change every
//! text, button and menu word of it, and see it as members will. The rules
//! are the studio's own (`model::problems`). Adding, moving and restyling
//! blocks one by one stays in the web's studio.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FontWeight, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::Value;
use zrzur_i18n::t;

use super::super::layout::{error_text, field, helper, start};
use super::model::{Kind, problems, templates};
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, text};
use crate::ui::{colors, tf};

/// The design changed (`onChange`).
pub struct StudioChanged;

enum LeafInput {
    Area(Entity<TextareaState>),
    Line(Entity<InputState>),
}

/// One word of the design that can be changed, where it sits in it.
struct Leaf {
    pointer: String,
    label: String,
    max: usize,
    input: LeafInput,
}

pub struct Studio {
    id: SharedString,
    place: &'static str,
    kinds: Vec<Kind>,
    has_bot: bool,
    content: Option<Entity<InputState>>,
    blocks: Value,
    leaves: Vec<Leaf>,
}

impl EventEmitter<StudioChanged> for Studio {}

impl Studio {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<SharedString>,
        place: &'static str,
        kinds: Vec<Kind>,
        content: Option<String>,
        blocks: Value,
        has_bot: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let content = content.map(|c| {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(c)
                    .placeholder(t("Plain text above (optional, mentions work here)").into_owned())
            });
            Self::follow(&input, cx);
            input
        });
        let mut this = Self {
            id: id.into(),
            place,
            kinds,
            has_bot,
            content,
            blocks: Value::Null,
            leaves: vec![],
        };
        this.set_blocks(blocks, false, window, cx);
        this
    }

    fn follow<T: EventEmitter<InputEvent> + 'static>(input: &Entity<T>, cx: &mut Context<Self>) {
        cx.subscribe(input, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.emit(StudioChanged);
                cx.notify();
            }
        })
        .detach();
    }

    /// Every word of the design, with where it goes.
    fn walk(v: &Value, base: &str, out: &mut Vec<(String, String, usize, bool, String)>) {
        let Some(list) = v.as_array() else { return };
        for (i, b) in list.iter().enumerate() {
            let at = format!("{base}/{i}");
            match b["type"].as_str() {
                Some("Text") => out.push((
                    format!("{at}/content"),
                    t("Text").into_owned(),
                    4000,
                    true,
                    b["content"].as_str().unwrap_or_default().into(),
                )),
                Some("Section") => {
                    for (j, s) in b["text"].as_array().into_iter().flatten().enumerate() {
                        out.push((
                            format!("{at}/text/{j}"),
                            t("Text").into_owned(),
                            4000,
                            true,
                            s.as_str().unwrap_or_default().into(),
                        ));
                    }
                    if b["button"]["type"] == "Button" {
                        out.push((
                            format!("{at}/button/label"),
                            t("Words on the button").into_owned(),
                            80,
                            false,
                            b["button"]["label"].as_str().unwrap_or_default().into(),
                        ));
                    }
                }
                Some("ActionRow") => {
                    let mut n = 0;
                    for (j, c) in b["components"].as_array().into_iter().flatten().enumerate() {
                        let cat = format!("{at}/components/{j}");
                        match c["type"].as_str() {
                            Some("Button") => {
                                n += 1;
                                out.push((
                                    format!("{cat}/label"),
                                    tf("Button {0}", &[(n as i64).into()]),
                                    80,
                                    false,
                                    c["label"].as_str().unwrap_or_default().into(),
                                ));
                            }
                            Some("StringSelect") => {
                                out.push((
                                    format!("{cat}/placeholder"),
                                    t("Words in the closed menu").into_owned(),
                                    150,
                                    false,
                                    c["placeholder"].as_str().unwrap_or_default().into(),
                                ));
                                for (k, o) in
                                    c["options"].as_array().into_iter().flatten().enumerate()
                                {
                                    out.push((
                                        format!("{cat}/options/{k}/label"),
                                        tf("Choice {0}", &[((k + 1) as i64).into()]),
                                        100,
                                        false,
                                        o["label"].as_str().unwrap_or_default().into(),
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Some("Container") => Self::walk(&b["components"], &format!("{at}/components"), out),
                _ => {}
            }
        }
    }

    /// A new design (a template): its words get fields of their own.
    pub fn set_blocks(
        &mut self,
        blocks: Value,
        emit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut found = vec![];
        Self::walk(&blocks, "", &mut found);
        self.leaves = found
            .into_iter()
            .map(|(pointer, label, max, area, value)| {
                let input = if area {
                    let e = cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .auto_grow(1, 8)
                            .default_value(value)
                    });
                    Self::follow(&e, cx);
                    LeafInput::Area(e)
                } else {
                    let e = cx.new(|cx| InputState::new(window, cx).default_value(value));
                    Self::follow(&e, cx);
                    LeafInput::Line(e)
                };
                Leaf {
                    pointer,
                    label,
                    max,
                    input,
                }
            })
            .collect();
        self.blocks = blocks;
        if emit {
            cx.emit(StudioChanged);
        }
        cx.notify();
    }

    /// The design as it stands: (plain text above, blocks).
    pub fn value(&self, cx: &App) -> (String, Value) {
        let mut blocks = self.blocks.clone();
        for leaf in &self.leaves {
            let v = match &leaf.input {
                LeafInput::Area(e) => e.read(cx).value().to_string(),
                LeafInput::Line(e) => e.read(cx).value().to_string(),
            };
            if let Some(slot) = blocks.pointer_mut(&leaf.pointer) {
                *slot = Value::String(v);
            }
        }
        let content = self
            .content
            .as_ref()
            .map(|c| c.read(cx).value().to_string())
            .unwrap_or_default();
        (content, blocks)
    }

    /// What stops the design from being sent.
    pub fn issues(&self, cx: &App) -> Vec<String> {
        let (content, blocks) = self.value(cx);
        problems(&content, &blocks, self.place, &self.kinds, self.has_bot)
    }
}

/// One line of a text block, as a message shows it (headings, small print).
fn line(p: &Palette, raw: &str) -> AnyElement {
    let plain = |s: &str| s.replace("**", "").trim_matches('*').to_owned();
    let (s, size, lh, weight, colour) = if let Some(r) = raw.strip_prefix("## ") {
        (plain(r), 18., 24., FontWeight::BOLD, p.fg_primary)
    } else if let Some(r) = raw.strip_prefix("### ") {
        (plain(r), 15., 20., FontWeight::BOLD, p.fg_primary)
    } else if let Some(r) = raw.strip_prefix("-# ") {
        (plain(r), 12., 16., FontWeight::NORMAL, p.fg_muted)
    } else {
        (plain(raw), 14., 20., FontWeight::NORMAL, p.fg_primary)
    };
    start(text(s, size, lh, weight, colour).w_full()).into_any_element()
}

fn control(p: &Palette, c: &Value) -> AnyElement {
    match c["type"].as_str() {
        Some("Button") => {
            let (bg, fg) = match c["style"].as_str() {
                Some("Primary") => (p.accent, gpui::white()),
                Some("Danger") => (p.danger, gpui::white()),
                Some("Success") => (p.success, gpui::white()),
                _ => (p.field, p.fg_primary),
            };
            let words = [
                c["emoji"].as_str().unwrap_or_default(),
                c["label"].as_str().unwrap_or_default(),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
            div()
                .flex_none()
                .h(px(32.))
                .px(px(14.))
                .rounded(px(6.))
                .bg(bg)
                .flex()
                .items_center()
                .child(text(words, 14., 20., FontWeight::MEDIUM, fg))
                .into_any_element()
        }
        _ => div()
            .w_full()
            .h(px(38.))
            .px(px(12.))
            .rounded(px(6.))
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .flex()
            .items_center()
            .child(text(
                c["placeholder"].as_str().unwrap_or_default().to_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_muted,
            ))
            .into_any_element(),
    }
}

/// The blocks as members see them (`Preview`).
fn preview(p: &Palette, blocks: &Value) -> Vec<AnyElement> {
    let mut out = vec![];
    for b in blocks.as_array().into_iter().flatten() {
        match b["type"].as_str() {
            Some("Text") => {
                let mut col = v_flex().w_full().gap(px(2.));
                for l in b["content"].as_str().unwrap_or_default().lines() {
                    col = col.child(line(p, l));
                }
                out.push(col.into_any_element());
            }
            Some("Section") => {
                for s in b["text"].as_array().into_iter().flatten() {
                    out.push(line(p, s.as_str().unwrap_or_default()));
                }
            }
            Some("Separator") => {
                let large = b["spacing"] == "Large";
                out.push(
                    div()
                        .w_full()
                        .py(px(if large { 8. } else { 2. }))
                        .when(b["divider"].as_bool() != Some(false), |d| {
                            d.child(div().w_full().h(px(1.)).bg(parts::border_subtle()))
                        })
                        .into_any_element(),
                );
            }
            Some("ActionRow") => {
                let mut row = hrow().w_full().flex_wrap().gap(px(8.));
                for c in b["components"].as_array().into_iter().flatten() {
                    row = row.child(control(p, c));
                }
                out.push(row.into_any_element());
            }
            Some("Container") => {
                let accent = b["accent"]
                    .as_str()
                    .and_then(crate::ui::chat::css_colour)
                    .unwrap_or(p.accent);
                let rtl = crate::ui::is_rtl();
                // 14 px in from the 4 px stripe
                let inner = v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .p(px(14.))
                    .when(!rtl, |d| d.pl(px(18.)))
                    .when(rtl, |d| d.pr(px(18.)))
                    .children(preview(p, &b["components"]));
                out.push(
                    hrow()
                        .relative()
                        .w_full()
                        .rounded(px(8.))
                        .bg(p.card)
                        .border_1()
                        .border_color(parts::border_subtle())
                        .child(inner)
                        // the stripe takes the card's rounded corners
                        .child(crate::ui::kit::shape::start_stripe(4., accent, 8., 1.))
                        .into_any_element(),
                );
            }
            Some("Gallery") => out.push(helper(p, t("Pictures").into_owned()).into_any_element()),
            _ => {}
        }
    }
    out
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let id = self.id.clone();
        // start from
        let mut starts = hrow().w_full().flex_wrap().gap(px(8.));
        for (i, tpl) in templates(self.place, &self.kinds).into_iter().enumerate() {
            let blocks = tpl.blocks;
            starts = starts.child(
                parts::button(
                    &p,
                    SharedString::from(format!("{id}-tpl-{i}")),
                    tpl.name,
                    Variant::Tonal,
                )
                .h(px(32.))
                .on_click(
                    cx.listener(move |this, _, w, cx| this.set_blocks(blocks.clone(), true, w, cx)),
                ),
            );
        }
        let mut editor = v_flex()
            .w_full()
            .gap(px(12.))
            .child(start(text(
                t("Start from").into_owned(),
                12.,
                16.,
                FontWeight::BOLD,
                p.fg_secondary,
            )))
            .child(starts);
        if let Some(c) = &self.content {
            editor = editor.child(field(
                &p,
                SharedString::from(format!("{id}-content")),
                None,
                c,
                Some(2000),
                window,
                cx,
            ));
        }
        for (i, leaf) in self.leaves.iter().enumerate() {
            let fid = SharedString::from(format!("{id}-leaf-{i}"));
            editor = editor.child(match &leaf.input {
                LeafInput::Line(e) => field(
                    &p,
                    fid,
                    Some(leaf.label.clone().into()),
                    e,
                    Some(leaf.max),
                    window,
                    cx,
                )
                .into_any_element(),
                LeafInput::Area(e) => area(&p, fid, leaf.label.clone(), e, leaf.max, window, cx),
            });
        }
        let (_, blocks) = self.value(cx);
        let shown = preview(&p, &blocks);
        let empty = shown.is_empty();
        let look = v_flex()
            .w_full()
            .gap(px(8.))
            .child(start(text(
                t("As members will see it").into_owned(),
                12.,
                16.,
                FontWeight::BOLD,
                p.fg_secondary,
            )))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(p.bg_chat)
                    .border_1()
                    .border_color(parts::border_subtle())
                    .when(empty, |d| {
                        d.child(helper(
                            &p,
                            t("Add a block or start from a template.").into_owned(),
                        ))
                    })
                    .children(shown),
            );
        let issues = self.issues(cx);
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(editor)
            .child(look)
            .children(issues.into_iter().map(|s| error_text(&p, s)))
    }
}

/// A multi-line field with its label and counter (`TextField autosize`).
pub(super) fn area(
    p: &Palette,
    id: SharedString,
    label: String,
    input: &Entity<TextareaState>,
    max: usize,
    window: &Window,
    cx: &App,
) -> AnyElement {
    use gpui::Focusable as _;
    let focus = input.read(cx).focus_handle(cx).is_focused(window);
    let len = input.read(cx).value().chars().count();
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            hrow()
                .w_full()
                .justify_between()
                .child(text(
                    label,
                    13.,
                    20.,
                    FontWeight::SEMIBOLD,
                    if focus { p.fg_primary } else { p.fg_secondary },
                ))
                .child(text(
                    format!("{len}/{max}"),
                    12.,
                    16.,
                    FontWeight::NORMAL,
                    if len > max { p.danger } else { p.fg_muted },
                )),
        )
        .child(crate::ui::kit::text_field::textarea_field(
            id,
            input,
            crate::ui::kit::text_field::FieldLook::default(),
            window,
            cx,
        ))
        .into_any_element()
}

//! A ticket's form, ported from the web's `tickets/FormBuilder.tsx`: the
//! title, the questions and words as cards (open one to change it), the
//! kind of answer, choices, "Must be answered", and the meter of questions.
//! The rules are `model::form_problems`, as the server checks them.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::super::layout::{error_text, field, start};
use super::model::{
    self, FIELD_KINDS, MAX_BLOCKS, MAX_FIELDS, field_of, has_options, is_required, kind_of,
    max_options, with_required,
};
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, text};
use crate::ui::{colors, tf};

/// One card: a question (`Field`) or words (`Text`), with its fields.
struct Card {
    /// The block as it was, so what is not changed here stays as it is
    block: Value,
    /// The question, or the words
    label: Entity<InputState>,
    /// Help under the question
    help: Entity<InputState>,
    /// The words of each choice
    options: Vec<Entity<InputState>>,
}

/// The form changed (`onChange`).
pub struct FormChanged;

impl EventEmitter<FormChanged> for FormBuilder {}

pub struct FormBuilder {
    /// The form as it was (its own keys kept)
    form: Value,
    title: Entity<InputState>,
    cards: Vec<Card>,
    opened: Option<usize>,
    adding: bool,
    disabled: bool,
    id: SharedString,
}

/// `kinds()`: each kind of answer with its words and icon.
pub fn kind_info(kind: &str) -> (String, String, L) {
    let (label, hint, icon) = match kind {
        "Short" => ("Short answer", "One line, such as a name", L::Type),
        "Paragraph" => ("Long answer", "Several lines of text", L::MessageSquareText),
        "StringSelect" => ("Menu", "Pick from a list", L::List),
        "RadioGroup" => ("One choice", "One of a few choices", L::CircleDot),
        "CheckboxGroup" => ("Several choices", "Any of a few choices", L::ListChecks),
        "Checkbox" => ("A checkbox", "Yes or no", L::SquareCheck),
        "UserSelect" => ("Members", "Pick members of the server", L::User),
        "RoleSelect" => ("Roles", "Pick roles of the server", L::Shield),
        "ChannelSelect" => ("Channels", "Pick channels of the server", L::Hash),
        _ => (
            "Pictures and files",
            "Pictures, videos or documents",
            L::Image,
        ),
    };
    (t(label).into_owned(), t(hint).into_owned(), icon)
}

impl FormBuilder {
    pub fn new(
        form: Value,
        disabled: bool,
        id: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_value = form["title"].as_str().unwrap_or_default().to_owned();
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(title_value)
                .placeholder(t("Tell us more").into_owned())
        });
        cx.observe(&title, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&title, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.changed(cx);
            }
        })
        .detach();
        let blocks = form["components"].as_array().cloned().unwrap_or_default();
        let mut this = Self {
            form,
            title,
            cards: vec![],
            opened: None,
            adding: false,
            disabled,
            id: id.into(),
        };
        for b in blocks {
            let card = this.card(b, window, cx);
            this.cards.push(card);
        }
        this
    }

    fn input(
        value: &str,
        placeholder: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let v = value.to_owned();
        let input = cx.new(|cx| {
            let i = InputState::new(window, cx).default_value(v);
            match placeholder {
                Some(p) => i.placeholder(p),
                None => i,
            }
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.changed(cx);
            }
        })
        .detach();
        input
    }

    fn card(&mut self, block: Value, window: &mut Window, cx: &mut Context<Self>) -> Card {
        let is_field = block["type"] == "Field";
        let label_text = if is_field {
            block["label"].as_str()
        } else {
            block["content"].as_str()
        }
        .unwrap_or_default()
        .to_owned();
        let label = Self::input(
            &label_text,
            is_field.then(|| t("What is your order number?").into_owned()),
            window,
            cx,
        );
        let help = Self::input(
            block["description"].as_str().unwrap_or_default(),
            None,
            window,
            cx,
        );
        let options = block["component"]["options"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|o| Self::input(o["label"].as_str().unwrap_or_default(), None, window, cx))
            .collect();
        Card {
            block,
            label,
            help,
            options,
        }
    }

    /// The block of a card with what was typed.
    fn block_of(card: &Card, cx: &App) -> Value {
        let mut b = card.block.clone();
        let label = card.label.read(cx).value().to_string();
        if b["type"] == "Field" {
            b["label"] = label.into();
            let help = card.help.read(cx).value().to_string();
            if help.is_empty() {
                if let Some(o) = b.as_object_mut()
                    && o.get("description").is_some_and(|d| d.as_str() != Some(""))
                {
                    o.remove("description");
                }
            } else {
                b["description"] = help.into();
            }
            if let Some(opts) = b["component"]["options"].as_array_mut() {
                for (o, input) in opts.iter_mut().zip(&card.options) {
                    o["label"] = input.read(cx).value().to_string().into();
                }
            }
        } else {
            b["content"] = label.into();
        }
        b
    }

    /// The form as it stands (`props.value`).
    pub fn value(&self, cx: &App) -> Value {
        let mut f = self.form.clone();
        f["title"] = self.title.read(cx).value().to_string().into();
        f["components"] = Value::Array(self.cards.iter().map(|c| Self::block_of(c, cx)).collect());
        f
    }

    fn fields(&self) -> usize {
        self.cards
            .iter()
            .filter(|c| c.block["type"] == "Field")
            .count()
    }

    /// Keeps what was typed in the cards' blocks before they move.
    fn settle(&mut self, cx: &App) {
        for i in 0..self.cards.len() {
            self.cards[i].block = Self::block_of(&self.cards[i], cx);
        }
    }

    /// Something of the form changed: the page takes the new form.
    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(FormChanged);
        cx.notify();
    }

    fn add(&mut self, block: Value, window: &mut Window, cx: &mut Context<Self>) {
        if self.cards.len() >= MAX_BLOCKS {
            return;
        }
        let card = self.card(block, window, cx);
        self.cards.push(card);
        self.opened = Some(self.cards.len() - 1);
        self.adding = false;
        self.changed(cx);
    }

    fn add_kind(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.fields() >= MAX_FIELDS {
            return;
        }
        let block = json!({ "type": "Field", "label": "", "component": field_of(kind, None) });
        self.add(block, window, cx);
    }

    fn move_card(&mut self, i: usize, up: bool, cx: &mut Context<Self>) {
        let j = if up {
            i.checked_sub(1)
        } else {
            Some(i + 1).filter(|j| *j < self.cards.len())
        };
        if let Some(j) = j {
            self.cards.swap(i, j);
            if self.opened == Some(i) {
                self.opened = Some(j);
            } else if self.opened == Some(j) {
                self.opened = Some(i);
            }
            self.changed(cx);
        }
    }

    fn duplicate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.cards.len() >= MAX_BLOCKS
            || (self.cards[i].block["type"] == "Field" && self.fields() >= MAX_FIELDS)
        {
            return;
        }
        let mut b = Self::block_of(&self.cards[i], cx);
        if b["type"] == "Field" {
            b["component"]["custom_id"] = format!("field-{}", model::uid()).into();
        }
        let card = self.card(b, window, cx);
        self.cards.insert(i + 1, card);
        self.opened = Some(i + 1);
        self.changed(cx);
    }

    fn remove(&mut self, i: usize, cx: &mut Context<Self>) {
        self.cards.remove(i);
        self.opened = None;
        self.changed(cx);
    }

    fn set_kind(&mut self, i: usize, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let b = Self::block_of(&self.cards[i], cx);
        let mut next = b.clone();
        next["component"] = field_of(kind, Some(&b["component"]));
        let card = self.card(next, window, cx);
        self.cards[i] = card;
        self.changed(cx);
    }

    fn set_required(&mut self, i: usize, on: bool, cx: &mut Context<Self>) {
        let mut b = Self::block_of(&self.cards[i], cx);
        b["component"] = with_required(&b["component"], on);
        self.cards[i].block = b;
        self.changed(cx);
    }

    fn add_choice(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut b = Self::block_of(&self.cards[i], cx);
        let kind = kind_of(&b["component"]);
        let n = b["component"]["options"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        if n >= max_options(kind) {
            return;
        }
        let label = tf("Choice {0}", &[((n + 1) as i64).into()]);
        if let Some(opts) = b["component"]["options"].as_array_mut() {
            opts.push(json!({ "label": label, "value": format!("choice-{}", model::uid()) }));
        }
        // several choices: as many ticks as offered
        if kind == "CheckboxGroup" && b["component"]["max_values"].as_i64() == Some(n as i64) {
            b["component"]["max_values"] = ((n + 1) as i64).into();
        }
        let input = Self::input(&label, None, window, cx);
        self.cards[i].options.push(input);
        self.cards[i].block = b;
        self.changed(cx);
    }

    fn remove_choice(&mut self, i: usize, at: usize, cx: &mut Context<Self>) {
        let mut b = Self::block_of(&self.cards[i], cx);
        let kind = kind_of(&b["component"]);
        if let Some(opts) = b["component"]["options"].as_array_mut()
            && at < opts.len()
        {
            let n = opts.len();
            opts.remove(at);
            if kind == "CheckboxGroup"
                && b["component"]["max_values"]
                    .as_i64()
                    .is_some_and(|m| m >= n as i64)
            {
                b["component"]["max_values"] = ((n - 1) as i64).into();
            }
        }
        if at < self.cards[i].options.len() {
            self.cards[i].options.remove(at);
        }
        self.cards[i].block = b;
        self.changed(cx);
    }

    /// What a closed card says under its question.
    fn summary(c: &Value) -> String {
        let kind = kind_of(c);
        let mut parts = vec![kind_info(kind).0];
        let count = c["options"].as_array().map(Vec::len).unwrap_or(0);
        if count > 0 {
            parts.push(tf(
                "{0, plural, one {# choice} other {# choices}}",
                &[(count as i64).into()],
            ));
        }
        if c["type"] == "TextInput"
            && let Some(m) = c["max_length"].as_i64()
        {
            parts.push(tf("up to {0} characters", &[m.into()]));
        }
        if c["type"] == "FileUpload" {
            parts.push(tf(
                "{0, plural, one {up to # file} other {up to # files}}",
                &[c["max_values"].as_i64().unwrap_or(1).into()],
            ));
        }
        if c["type"] != "Checkbox" {
            parts.push(
                if is_required(c) {
                    t("Required")
                } else {
                    t("Optional")
                }
                .into_owned(),
            );
        }
        parts.join(" · ")
    }

    fn tool(&self, p: &Palette, id: String, icon: L, tip: String) -> gpui::Stateful<gpui::Div> {
        parts::toolbar_button(
            p,
            SharedString::from(format!("{}-{id}", self.id)),
            icon,
            16.,
        )
        .size(px(30.))
        .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
    }

    fn render_card(
        &self,
        i: usize,
        p: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = &self.cards[i];
        let block = Self::block_of(card, cx);
        let is_field = block["type"] == "Field";
        let open = self.opened == Some(i);
        let icon = if is_field {
            kind_info(kind_of(&block["component"])).2
        } else {
            L::Type
        };
        let title = if is_field {
            block["label"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned()
        } else {
            block["content"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let question_no = self.cards[..=i]
            .iter()
            .filter(|c| c.block["type"] == "Field")
            .count();
        let head_text = if open {
            v_flex().child(text(
                if is_field {
                    tf("Question {0}", &[(question_no as i64).into()])
                } else {
                    t("Words above the fields").into_owned()
                },
                14.,
                20.,
                FontWeight::SEMIBOLD,
                p.fg_primary,
            ))
        } else {
            v_flex()
                .min_w_0()
                .child(
                    text(
                        if title.is_empty() {
                            if is_field {
                                t("Untitled question")
                            } else {
                                t("Empty words")
                            }
                            .into_owned()
                        } else {
                            title
                        },
                        14.,
                        20.,
                        FontWeight::SEMIBOLD,
                        p.fg_primary,
                    )
                    .truncate(),
                )
                .child(
                    text(
                        if is_field {
                            Self::summary(&block["component"])
                        } else {
                            t("Words above the fields").into_owned()
                        },
                        12.,
                        16.,
                        FontWeight::NORMAL,
                        p.fg_muted,
                    )
                    .truncate(),
                )
        };
        let tile = div()
            .flex_none()
            .size(px(32.))
            // bare icon, no tile (Maher 2026-12-15)
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(icon).size(px(18.)).text_color(if is_field {
                p.accent_text
            } else {
                p.fg_muted
            }));
        let mut tools = hrow().flex_none().gap(px(2.));
        if !self.disabled {
            let n = self.cards.len();
            if i > 0 {
                tools = tools.child(
                    self.tool(p, format!("up-{i}"), L::ArrowUp, t("Move up").into_owned())
                        .on_click(cx.listener(move |this, _, _, cx| this.move_card(i, true, cx))),
                );
            }
            if i + 1 < n {
                tools = tools.child(
                    self.tool(
                        p,
                        format!("down-{i}"),
                        L::ArrowDown,
                        t("Move down").into_owned(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.move_card(i, false, cx))),
                );
            }
            tools = tools
                .child(
                    self.tool(p, format!("dup-{i}"), L::Copy, t("Duplicate").into_owned())
                        .on_click(cx.listener(move |this, _, w, cx| this.duplicate(i, w, cx))),
                )
                .child(
                    self.tool(p, format!("rm-{i}"), L::Trash, t("Remove").into_owned())
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(i, cx))),
                );
        }
        let head = hrow()
            .w_full()
            .items_center()
            .gap(px(10.))
            .child(tile)
            .child(
                div()
                    .id(SharedString::from(format!("{}-toggle-{i}", self.id)))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .child(start(head_text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.opened = if this.opened == Some(i) {
                            None
                        } else {
                            Some(i)
                        };
                        cx.notify();
                    })),
            )
            .child(tools);
        let mut body = v_flex().w_full().gap(px(12.));
        if open {
            if is_field {
                body = body.child(self.field_editor(i, &block, p, window, cx));
            } else {
                body = body.child(field(
                    p,
                    SharedString::from(format!("{}-words-{i}", self.id)),
                    None,
                    &card.label,
                    Some(2000),
                    window,
                    cx,
                ));
            }
        }
        v_flex()
            .w_full()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(if open {
                p.accent
            } else {
                parts::border_subtle()
            })
            .child(head)
            .when(open, |d| d.child(body))
            .into_any_element()
    }

    fn field_editor(
        &self,
        i: usize,
        block: &Value,
        p: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = &self.cards[i];
        let c = &block["component"];
        let kind = kind_of(c);
        let id = &self.id;
        let question = field(
            p,
            SharedString::from(format!("{id}-q-{i}")),
            Some(t("Question").into_owned().into()),
            &card.label,
            Some(45),
            window,
            cx,
        );
        let me = cx.entity().downgrade();
        let kinds: Vec<(&'static str, String)> =
            FIELD_KINDS.iter().map(|k| (*k, kind_info(k).0)).collect();
        let kind_select = super::super::channel::choose(
            p,
            SharedString::from(format!("{id}-kind-{i}")),
            Some(t("Kind of answer").into_owned()),
            &kind,
            kinds,
            240.,
            {
                let me = me.clone();
                move |k, w, cx| {
                    let _ = me.update(cx, |this, cx| this.set_kind(i, k, w, cx));
                }
            },
        );
        let help = field(
            p,
            SharedString::from(format!("{id}-help-{i}")),
            Some(t("Help under the question (optional)").into_owned().into()),
            &card.help,
            Some(100),
            window,
            cx,
        );
        let mut col = v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                hrow()
                    .w_full()
                    .items_end()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(question))
                    .child(kind_select),
            )
            .child(help);
        if has_options(kind) {
            let mut list = v_flex().gap(px(8.)).child(start(text(
                t("Choices").into_owned(),
                12.,
                16.,
                FontWeight::BOLD,
                p.fg_secondary,
            )));
            for (at, input) in card.options.iter().enumerate() {
                list =
                    list.child(
                        hrow()
                            .w_full()
                            .items_center()
                            .gap(px(6.))
                            .child(div().flex_1().min_w_0().child(field(
                                p,
                                SharedString::from(format!("{id}-opt-{i}-{at}")),
                                None,
                                input,
                                Some(100),
                                window,
                                cx,
                            )))
                            .when(!self.disabled, |d| {
                                d.child(
                                    self.tool(
                                        p,
                                        format!("opt-rm-{i}-{at}"),
                                        L::X,
                                        t("Remove").into_owned(),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.remove_choice(i, at, cx),
                                    )),
                                )
                            }),
                    );
            }
            if card.options.len() < max_options(kind) && !self.disabled {
                list = list.child(
                    hrow().child(
                        parts::button(
                            p,
                            SharedString::from(format!("{id}-opt-add-{i}")),
                            t("Add a choice").into_owned(),
                            Variant::Tonal,
                        )
                        .h(px(32.))
                        .on_click(cx.listener(move |this, _, w, cx| this.add_choice(i, w, cx))),
                    ),
                );
            }
            col = col.child(list);
        }
        if kind != "Checkbox" {
            let required = is_required(c);
            let me = me.clone();
            col = col.child(
                hrow()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(start(text(
                        t("Must be answered").into_owned(),
                        14.,
                        20.,
                        FontWeight::MEDIUM,
                        p.fg_primary,
                    )))
                    .child(parts::toggle(
                        p,
                        SharedString::from(format!("{id}-req-{i}")),
                        required,
                        move |on, _, cx| {
                            let _ = me.update(cx, |this, cx| this.set_required(i, on, cx));
                        },
                    )),
            );
        }
        col.into_any_element()
    }
}

impl Render for FormBuilder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let id = self.id.clone();
        let mut col = v_flex().w_full().gap(px(12.)).child(field(
            &p,
            SharedString::from(format!("{id}-title")),
            Some(t("Title of the form").into_owned().into()),
            &self.title,
            Some(45),
            window,
            cx,
        ));
        for i in 0..self.cards.len() {
            col = col.child(self.render_card(i, &p, window, cx));
        }
        let fields = self.fields();
        if self.cards.len() < MAX_BLOCKS && !self.disabled {
            if self.adding {
                let mut grid = div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                    .gap(px(8.));
                for kind in FIELD_KINDS {
                    let (label, hint, icon) = kind_info(kind);
                    let can = fields < MAX_FIELDS;
                    grid = grid.child(
                        hrow()
                            .id(SharedString::from(format!("{id}-add-{kind}")))
                            .w(px(232.))
                            .gap(px(10.))
                            .items_center()
                            .p(px(8.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(parts::border_subtle())
                            .when(!can, |d| d.opacity(0.5))
                            .when(can, |d| {
                                let hover = p.hover;
                                d.cursor_pointer().hover(move |d| d.bg(hover)).on_click(
                                    cx.listener(move |this, _, w, cx| this.add_kind(kind, w, cx)),
                                )
                            })
                            .child(Icon::new(icon).size(px(18.)).text_color(p.accent_text))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(start(text(
                                        label,
                                        13.,
                                        18.,
                                        FontWeight::SEMIBOLD,
                                        p.fg_primary,
                                    )))
                                    .child(start(text(
                                        hint,
                                        12.,
                                        16.,
                                        FontWeight::NORMAL,
                                        p.fg_muted,
                                    ))),
                            ),
                    );
                }
                let hover = p.hover;
                grid = grid.child(
                    hrow()
                        .id(SharedString::from(format!("{id}-add-text")))
                        .w(px(232.))
                        .gap(px(10.))
                        .items_center()
                        .p(px(8.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(parts::border_subtle())
                        .cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.add(json!({ "type": "Text", "content": "" }), w, cx)
                        }))
                        .child(Icon::new(L::Type).size(px(18.)).text_color(p.fg_muted))
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(start(text(
                                    t("Words").into_owned(),
                                    13.,
                                    18.,
                                    FontWeight::SEMIBOLD,
                                    p.fg_primary,
                                )))
                                .child(start(text(
                                    t("Text between the questions").into_owned(),
                                    12.,
                                    16.,
                                    FontWeight::NORMAL,
                                    p.fg_muted,
                                ))),
                        ),
                );
                col = col.child(
                    v_flex()
                        .w_full()
                        .gap(px(10.))
                        .p(px(12.))
                        .rounded(px(10.))
                        .bg(p.card)
                        .border_1()
                        .border_color(parts::border_subtle())
                        .child(
                            hrow()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .child(start(text(
                                    t("Add a question").into_owned(),
                                    14.,
                                    20.,
                                    FontWeight::SEMIBOLD,
                                    p.fg_primary,
                                )))
                                .child(
                                    self.tool(
                                        &p,
                                        "add-close".into(),
                                        L::X,
                                        t("Close").into_owned(),
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.adding = false;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .child(grid),
                );
            } else {
                col = col.child(
                    hrow().child(
                        parts::button(
                            &p,
                            SharedString::from(format!("{id}-add")),
                            t("Add a question").into_owned(),
                            Variant::Outlined,
                        )
                        .h(px(36.))
                        .child(Icon::new(L::Plus).size(px(18.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.adding = true;
                            cx.notify();
                        })),
                    ),
                );
            }
        }
        // the meter
        let fill = (fields as f32 / MAX_FIELDS as f32).min(1.);
        col = col.child(
            v_flex()
                .gap(px(6.))
                .child(start(text(
                    tf(
                        "{0} of {1} questions",
                        &[(fields as i64).into(), (MAX_FIELDS as i64).into()],
                    ),
                    12.,
                    16.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )))
                .child(
                    div()
                        .from_start()
                        .self_on_start()
                        .w(px(200.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(p.field)
                        .child(div().h_full().w(px(200. * fill)).rounded_full().bg(
                            if fields >= MAX_FIELDS {
                                p.warning
                            } else {
                                p.accent
                            },
                        )),
                ),
        );
        let issues = model::form_problems(&self.value(cx));
        for issue in issues {
            col = col.child(error_text(&p, issue));
        }
        let _ = window;
        col
    }
}

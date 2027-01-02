//! Poll dialogs (lane dlgmsg), from `components/modal/modals`:
//!
//! | web                 | here                                   |
//! |---------------------|----------------------------------------|
//! | `CreatePoll.tsx`    | [`open_create_poll`], [`CreatePoll`]   |
//! | `EndPoll.tsx`       | [`open_end_poll`], [`EndPoll`]         |
//! | `PollVoters.tsx`    | [`open_poll_voters`], [`PollVoters`]   |
//!
//! The rules and arithmetic (`pollModel.ts`) and the card in the message
//! list (`PollCard.tsx`) are in `ui/poll.rs`.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    Anchor, AnchoredPositionMode, App, AppContext, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, anchored, deferred, div, point, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::call;
use super::event_parts;
use super::frame::{self, Action, ActionVariant, Frame, Size};
use crate::state::AppState;
use crate::ui::emoji_picker::{EmojiPicker, PickerEvent};
use crate::ui::poll::{
    ANSWER_MAX, ANSWERS_MAX, POLL_DURATIONS, Problem, QUESTION_MAX, draft_problem, duration_label,
    emoji, find_poll, store_poll, to_data_poll, web_icon,
};
use crate::ui::settings::parts::{self, Variant};
use crate::ui::{arg, colors, tf};

/// `modal create-poll <channel>`, `modal end-poll <channel> [message]`,
/// `modal poll-voters <channel> [message]`; without a message (or `last`),
/// the newest message with a poll in the channel.
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let channel = args.first().cloned().unwrap_or_default();
    let message = |cx: &App| {
        let m = args.get(1).cloned().unwrap_or_else(|| "last".into());
        if m != "last" {
            return m;
        }
        let s = state.read(cx);
        s.store
            .messages
            .get(&channel)
            .and_then(|c| {
                c.by_id
                    .iter()
                    .rev()
                    .find(|(_, m)| m.poll.is_some())
                    .map(|(id, _)| id.clone())
            })
            .unwrap_or_default()
    };
    match name {
        "create-poll" => {
            open_create_poll(window, cx, state, &channel);
        }
        "end-poll" => {
            let m = message(cx);
            open_end_poll(window, cx, state, &channel, &m);
        }
        "poll-voters" => {
            let m = message(cx);
            open_poll_voters(window, cx, state, &channel, &m);
        }
        _ => return false,
    }
    true
}

/// `--z-border-subtle`
/// (lane dnd) the answers' list for dnd/sortable.rs
const ANSWERS_LIST: &str = "poll-answers";

fn tok_fg() -> gpui::Hsla {
    crate::ui::frame::tok::fg_primary()
}

fn line() -> gpui::Hsla {
    let t = crate::ui::frame::tok::current();
    if t.dark { gpui::white() } else { t.fg_primary }
}

fn border_subtle() -> gpui::Hsla {
    // white lines in a dark theme, dark ones in a light one
    line().opacity(0.06)
}
/// `--z-border-strong`
fn border_strong() -> gpui::Hsla {
    crate::ui::frame::tok::current().border_strong
}

// ------------------------------------------------------------- create

/// "Create poll" in a channel.
pub fn open_create_poll(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<CreatePoll> {
    let view = cx.new(|cx| CreatePoll::new(state.clone(), channel.to_owned(), window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    view.read(cx)
        .question
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CreatePoll::dev);
    view
}

/// A row of the answers and the gap after it.
const ANSWER_ROW: f32 = 52.;

/// How tall the answers get in a step with this much room: under the question,
/// over the button that adds one. At least four rows show.
fn answers_room(room: f32) -> f32 {
    (room - 72. - 16. - 28. - 44.).max(ANSWER_ROW * 4.)
}

/// How tall the answers of the preview get, under the two settings.
fn preview_room(room: f32) -> f32 {
    (room - 72. - 16. - 78. - 16. - 144.).max(88.)
}

struct AnswerRow {
    input: Entity<InputState>,
    emoji: Option<String>,
    _sub: Subscription,
}

/// Write a poll: a question, two to ten answers (each may have an emoji and
/// can be moved up or down), how long it stays open and whether people may
/// pick more than one answer; a preview shows it as it will look.
pub struct CreatePoll {
    state: Entity<AppState>,
    channel: String,
    question: Entity<InputState>,
    answers: Vec<AnswerRow>,
    duration: u32,
    multiple: bool,
    /// the question and its answers, then how it runs
    step: usize,
    reached: usize,
    error: Option<String>,
    sending: bool,
    tried: bool,
    /// one key for this window: a double press or a retry sends once
    nonce: String,
    picker: Option<(usize, Entity<EmojiPicker>, Subscription)>,
    /// the scroll of the answers
    list: gpui::ScrollHandle,
    _subs: Vec<Subscription>,
}

impl CreatePoll {
    fn new(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let question = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("What do you want to ask?").into_owned())
        });
        let subs = vec![
            cx.subscribe_in(&question, window, |_, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            state,
            channel,
            question,
            answers: vec![],
            duration: 24,
            multiple: false,
            step: 0,
            reached: 0,
            error: None,
            sending: false,
            tried: false,
            nonce: zrzur_core::outbox::new_nonce(),
            picker: None,
            list: gpui::ScrollHandle::new(),
            _subs: subs,
        };
        this.push_answer(window, cx);
        this.push_answer(window, cx);
        this
    }

    /// Development commands: `q <text>`, `a <n> <text>`, `add`, `remove <n>`,
    /// `up <n>`, `down <n>`, `multi`, `dur <hours>`, `emoji <n> <emoji>`,
    /// `picker <n>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (first, rest) = arg.split_once(' ').unwrap_or((arg, ""));
        let n = first.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        match cmd {
            "q" => self
                .question
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "a" => {
                if let Some(row) = n.and_then(|n| self.answers.get(n)) {
                    row.input
                        .clone()
                        .update(cx, |s, cx| s.set_value(rest.to_owned(), window, cx));
                }
            }
            "add" => self.add_answer(window, cx),
            "remove" => {
                if let Some(n) = n {
                    self.remove_answer(n, window, cx)
                }
            }
            "up" => {
                if let Some(n) = n {
                    self.move_answer(n, -1, cx)
                }
            }
            "down" => {
                if let Some(n) = n {
                    self.move_answer(n, 1, cx)
                }
            }
            "step" => self.go(arg.parse::<usize>().unwrap_or(1).saturating_sub(1), cx),
            "multi" => self.multiple = !self.multiple,
            "dur" => {
                if let Ok(h) = arg.parse::<u32>()
                    && POLL_DURATIONS.contains(&h)
                {
                    self.duration = h;
                }
            }
            "emoji" => {
                if let Some(row) = n.and_then(|n| self.answers.get_mut(n)) {
                    row.emoji = (!rest.is_empty()).then(|| rest.to_owned());
                }
            }
            "picker" => {
                if let Some(n) = n {
                    self.toggle_picker(n, window, cx)
                }
            }
            "ok" => self.send(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The second step waits for a question and two answers.
    fn go(&mut self, step: usize, cx: &mut Context<Self>) {
        if step > 0 {
            let (question, answers) = self.values(cx);
            if draft_problem(&question, &answers).is_some() {
                self.tried = true;
                cx.notify();
                return;
            }
        }
        self.tried = false;
        self.picker = None;
        self.step = step.min(1);
        self.reached = self.reached.max(self.step);
        cx.notify();
    }

    fn push_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.answers.len();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tf("Answer {0}", &[arg((index + 1).to_string())]))
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    // Enter on the last answer adds a row
                    if this.answers.last().is_some_and(|r| &r.input == input) {
                        this.add_answer(window, cx);
                    }
                }
                _ => {}
            },
        );
        self.answers.push(AnswerRow {
            input,
            emoji: None,
            _sub: sub,
        });
    }

    fn add_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.answers.len() >= ANSWERS_MAX {
            return;
        }
        self.push_answer(window, cx);
        self.list.scroll_to_bottom();
        if let Some(row) = self.answers.last() {
            row.input.clone().update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn remove_answer(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.answers.len() {
            return;
        }
        if self.answers.len() <= 2 {
            let row = &mut self.answers[index];
            row.emoji = None;
            row.input
                .clone()
                .update(cx, |s, cx| s.set_value("", window, cx));
        } else {
            self.answers.remove(index);
            self.picker = None;
        }
        self.renumber(window, cx);
        cx.notify();
    }

    fn move_answer(&mut self, index: usize, step: isize, cx: &mut Context<Self>) {
        let to = index as isize + step;
        if to < 0 || to as usize >= self.answers.len() {
            return;
        }
        self.answers.swap(index, to as usize);
        self.picker = None;
        cx.notify();
    }

    /// The placeholders say each row's number.
    fn renumber(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, row) in self.answers.iter().enumerate() {
            let ph = tf("Answer {0}", &[arg((i + 1).to_string())]);
            row.input
                .clone()
                .update(cx, |s, cx| s.set_placeholder(ph, window, cx));
        }
    }

    fn toggle_picker(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|(i, _, _)| *i == index) {
            self.picker = None;
            cx.notify();
            return;
        }
        let state = self.state.clone();
        let picker = cx.new(|cx| EmojiPicker::new(state, window, cx));
        let sub = cx.subscribe_in(
            &picker,
            window,
            |this: &mut Self, _, ev: &PickerEvent, _, cx| {
                if let PickerEvent::Picked(pick) = ev
                    && let Some((i, _, _)) = &this.picker
                    && let Some(row) = this.answers.get_mut(*i)
                {
                    // tagEmojiFromPicker: a custom emoji is kept by its id
                    row.emoji = Some(pick.reaction());
                }
                this.picker = None;
                cx.notify();
            },
        );
        self.picker = Some((index, picker, sub));
        cx.notify();
    }

    fn values(&self, cx: &App) -> (String, Vec<(String, Option<String>)>) {
        let q = self.question.read(cx).value().to_string();
        let a = self
            .answers
            .iter()
            .map(|r| (r.input.read(cx).value().to_string(), r.emoji.clone()))
            .collect();
        (q, a)
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tried = true;
        let (question, answers) = self.values(cx);
        if draft_problem(&question, &answers).is_some() || self.sending {
            cx.notify();
            return;
        }
        let body: v0::DataMessageSend = match serde_json::from_value(serde_json::json!({
            "nonce": self.nonce,
            "poll": to_data_poll(&question, &answers, self.duration, self.multiple),
        })) {
            Ok(b) => b,
            Err(e) => {
                self.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        self.sending = true;
        self.error = None;
        cx.notify();
        let channel = self.channel.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.send_message(&channel, &body, None).await },
            |this: &mut Self, r, window, cx| {
                this.sending = false;
                match r {
                    Ok(_) => frame::close(window, cx),
                    Err(e) => {
                        this.error = Some(e);
                        this.nonce = zrzur_core::outbox::new_nonce();
                    }
                }
                cx.notify();
            },
        );
    }

    fn problem_text(problem: Problem) -> String {
        match problem {
            Problem::Question => t("Write a question.").into_owned(),
            Problem::Answers => t("Add at least two answers.").into_owned(),
            Problem::Answer => zrzur_i18n::t_args(
                "An answer can be at most {ANSWER_MAX} characters.",
                &[("ANSWER_MAX", (ANSWER_MAX as u64).into())],
            ),
            Problem::EmojiOnly => t("An answer with an emoji needs words too.").into_owned(),
            Problem::Same => t("Two answers say the same thing.").into_owned(),
        }
    }
}

/// `ToolButton`: 32×32, radius 8, transparent, `--z-icon-muted`; 40% when
/// it cannot be used.
fn tool_button(
    id: SharedString,
    icon: &str,
    disabled: bool,
    cx: &App,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let p = colors(cx);
    let (hover, pressed) = (p.hover, p.selected);
    div()
        .id(id)
        .flex_none()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .child(web_icon(icon, 16., parts::icon_muted()))
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |d| d.bg(hover))
                .active(move |d| d.bg(pressed))
                .on_click(move |_, window, cx| f(window, cx))
        })
}

impl Render for CreatePoll {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let (question, answers) = self.values(cx);
        let problem = draft_problem(&question, &answers);
        let error = self.error.clone().or_else(|| {
            if self.tried {
                problem.map(Self::problem_text)
            } else {
                None
            }
        });
        let weak = cx.entity().downgrade();
        let count = self.answers.len();

        // the answer rows
        let mut rows = v_flex().w_full().min_w_0().gap(px(8.));
        // (lane dnd) answers move by dragging their handle (dnd/sortable.rs),
        // as channels move in the channel list (Maher, 2026-12-15: no up/down/x)
        let keys: Vec<String> = self
            .answers
            .iter()
            .map(|r| r.input.entity_id().to_string())
            .collect();
        let shown = crate::ui::dnd::sortable::order(ANSWERS_LIST, &keys);
        for index in shown {
            let row = &self.answers[index];
            let key = keys[index].clone();
            let w = weak.clone();
            let strong = border_strong();
            let emoji_button = div()
                .id(("poll-emoji", index))
                .flex_none()
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .border_1()
                .border_color(border_subtle())
                .bg(p.bg_input)
                .text_color(p.fg_secondary)
                .cursor_pointer()
                .hover(move |d| d.border_color(strong))
                .on_click(move |_, window, cx| {
                    w.update(cx, |this, cx| this.toggle_picker(index, window, cx))
                        .ok();
                })
                .child(match &row.emoji {
                    Some(e) => emoji(self.state.read(cx), e, 20.),
                    None => web_icon("smiley", 20., p.fg_secondary).into_any_element(),
                });
            let picker =
                self.picker
                    .as_ref()
                    .filter(|(i, _, _)| *i == index)
                    .map(|(_, picker, _)| {
                        deferred(
                            anchored()
                                .anchor(Anchor::TopLeft)
                                .position_mode(AnchoredPositionMode::Local)
                                .position(point(px(0.), px(44.)))
                                .snap_to_window_with_margin(px(8.))
                                .child(div().occlude().child(picker.clone())),
                        )
                        // over a dialog (its surface is a deferred layer at 100) and under menus (200):
                        // at 1 the list opened beneath the dialog, unseen (Maher 2026-12-20, invite dialog)
                        .with_priority(150)
                    });
            let w3 = weak.clone();
            let row_group: SharedString = format!("poll-row-{key}").into();
            // a quiet bin while the pointer is on the row, and the handle
            let tools = crate::ui::kit::hrow()
                .flex_none()
                .gap(px(4.))
                .child(
                    div()
                        .opacity(0.)
                        .group_hover(row_group.clone(), |d| d.opacity(1.))
                        .child(tool_button(
                            format!("poll-remove-{index}").into(),
                            "trash",
                            false,
                            cx,
                            move |window, cx| {
                                w3.update(cx, |this, cx| this.remove_answer(index, window, cx))
                                    .ok();
                            },
                        )),
                )
                .child(crate::ui::dnd::sortable::grip(
                    ANSWERS_LIST,
                    &key,
                    div()
                        .id(SharedString::from(format!("poll-grip-{key}")))
                        .flex_none()
                        .size(px(32.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .hover({
                            let h = p.hover;
                            move |d| d.bg(h)
                        })
                        .child(web_icon("dots-six-vertical", 16., parts::icon_muted())),
                ));
            let row_el = crate::ui::kit::hrow()
                .group(row_group)
                .w_full()
                .min_w_0()
                .items_center()
                // right to left: the emoji at the right, the tools at the left
                .gap(px(8.))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(emoji_button)
                        .children(picker),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(frame::text_field(window, cx, None, &row.input, None)),
                )
                .child(tools);
            rows = rows.child(crate::ui::dnd::sortable::item(
                ANSWERS_LIST,
                &key,
                row_el.into_any_element(),
            ));
        }
        // up to ten answers: past what the card holds they scroll by themselves
        let room = frame::creation_room(f32::from(window.viewport_size().height));
        let mut group = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .child(event_parts::label(&p, t("Answers").into_owned(), false))
            .child(
                event_parts::own_list("poll-answers", answers_room(room), rows)
                    .track_scroll(&self.list),
            );
        // the lifted copy shows the answer's words
        let texts: std::collections::HashMap<String, String> = keys
            .iter()
            .cloned()
            .zip(answers.iter().map(|(text, _)| text.clone()))
            .collect();
        let w_drop = weak.clone();
        group = group.children(crate::ui::dnd::sortable::controller(
            ANSWERS_LIST,
            move |key| {
                crate::ui::kit::hrow()
                    .w_full()
                    .px(px(12.))
                    .gap(px(12.))
                    .child(crate::ui::poll::web_icon(
                        "smiley",
                        20.,
                        parts::icon_muted(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .text_color(tok_fg())
                            .truncate()
                            .child(texts.get(key).cloned().unwrap_or_default()),
                    )
                    .child(crate::ui::poll::web_icon(
                        "dots-six-vertical",
                        16.,
                        parts::icon_muted(),
                    ))
                    .into_any_element()
            },
            std::rc::Rc::new(move |order, window, cx| {
                w_drop
                    .update(cx, |this, cx| {
                        let mut rows = std::mem::take(&mut this.answers);
                        for k in &order {
                            if let Some(i) = rows
                                .iter()
                                .position(|r| r.input.entity_id().to_string() == *k)
                            {
                                this.answers.push(rows.remove(i));
                            }
                        }
                        this.answers.append(&mut rows);
                        this.picker = None;
                        this.renumber(window, cx);
                        cx.notify();
                    })
                    .ok();
            }),
        ));
        if count < ANSWERS_MAX {
            let w = weak.clone();
            group = group.child(
                div().child(
                    parts::button(&p, "poll-add-answer", "", Variant::Tonal)
                        .child(web_icon("plus", 16., p.fg_primary))
                        .child(t("Add answer").into_owned())
                        .on_click(move |_, window, cx| {
                            w.update(cx, |this, cx| this.add_answer(window, cx)).ok();
                        }),
                ),
            );
        }

        // how long it stays open
        let w = weak.clone();
        let current = self.duration;
        let duration = frame::select_field(
            &p,
            "poll-duration",
            None,
            duration_label(self.duration),
            event_parts::WIDE,
            move |mut menu, _, _| {
                for hours in POLL_DURATIONS {
                    let w = w.clone();
                    menu = menu.item(
                        SelectItem::new(duration_label(hours))
                            .checked(hours == current)
                            .on_click(move |_, _, cx| {
                                w.update(cx, |this, cx| {
                                    this.duration = hours;
                                    cx.notify();
                                })
                                .ok();
                            }),
                    );
                }
                menu
            },
        );

        // more than one answer
        let w = weak.clone();
        let toggle = event_parts::switch_box(
            &p,
            "poll-multiple",
            None,
            t("Allow more than one answer").into_owned(),
            t("People can pick several answers.").into_owned(),
            self.multiple,
            move |on, _, cx| {
                w.update(cx, |this, cx| {
                    this.multiple = on;
                    cx.notify();
                })
                .ok();
            },
        );

        // the preview
        let multiple = self.multiple;
        let state = self.state.read(cx);
        let mut preview_rows = Vec::new();
        for (text, e) in answers.iter().filter(|(text, _)| !text.trim().is_empty()) {
            preview_rows.push(
                crate::ui::kit::hrow()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(50.))
                    .px(px(16.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(border_subtle())
                    .bg(p.bg_input)
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(20.))
                    .text_color(p.fg_primary)
                    .when_some(e.as_ref(), |d, e| d.child(emoji(state, e, 24.)))
                    .child(div().flex_1().min_w_0().child(text.clone()))
                    // at the row's end, as in the poll itself
                    .child(
                        div()
                            .flex_none()
                            .size(px(24.))
                            .rounded(px(if multiple { 6. } else { 9999. }))
                            .border_2()
                            .border_color(border_strong()),
                    ),
            );
        }
        let question_text = if question.trim().is_empty() {
            t("Your question").into_owned()
        } else {
            question.trim().to_owned()
        };
        let preview = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(frame::BOX_RADIUS))
            .border_1()
            .border_color(frame::box_border())
            .bg(frame::box_bg())
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_muted)
                    .child(t("Preview").into_owned()),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary)
                    .child(question_text),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.fg_muted)
                    .child(if multiple {
                        t("Choose one or more answers").into_owned()
                    } else {
                        t("Choose one answer").into_owned()
                    }),
            )
            .child(event_parts::own_list(
                "poll-preview",
                preview_room(room),
                v_flex().w_full().gap(px(8.)).children(preview_rows),
            ))
            .child(div().text_size(px(12.)).text_color(p.fg_muted).child(
                crate::ui::dir_text::says_line(tf(
                    "Open for {0}",
                    &[arg(duration_label(self.duration))],
                )),
            ));

        let step = self.step;
        let go = |to: usize| {
            let w = weak.clone();
            move |_: &mut Window, cx: &mut App| {
                w.update(cx, |this, cx| this.go(to, cx)).ok();
            }
        };
        let w = weak.clone();
        let (title, line) = if step == 0 {
            (
                t("What do you want to ask?"),
                t("Write the question and at least two answers."),
            )
        } else {
            (
                t("How does the poll run?"),
                t("How long it stays open, and a look before you post it."),
            )
        };
        let card = Frame::new("create-poll")
            .creation()
            .title(title.into_owned())
            .description(line.into_owned())
            .steps(event_parts::steps_line(
                &p,
                vec![t("Question").into_owned(), t("Settings").into_owned()],
                step,
                self.reached,
                move |to, _, cx| {
                    w.update(cx, |this, cx| this.go(to, cx)).ok();
                },
            ))
            .disabled(self.sending)
            .error(error);
        if step == 0 {
            return card
                .action(Action::cancel())
                .action(Action::new(t("Next").into_owned()).on_click(go(1)))
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(16.))
                        .child(frame::card_field(
                            window,
                            cx,
                            t("Question").into_owned(),
                            &self.question,
                            QUESTION_MAX,
                        ))
                        .child(group),
                );
        }
        let w = weak.clone();
        card.action(
            Action::new(t("Back").into_owned())
                .variant(ActionVariant::Text)
                .start()
                .on_click(go(0)),
        )
        .action(Action::cancel())
        .action(
            Action::new(t("Post poll").into_owned())
                .loading(self.sending)
                .on_click(move |window, cx| {
                    w.update(cx, |this, cx| this.send(window, cx)).ok();
                }),
        )
        .child(
            v_flex()
                .w_full()
                .min_w_0()
                .gap(px(16.))
                .child(event_parts::labelled(
                    &p,
                    t("Open for").into_owned(),
                    false,
                    duration,
                ))
                .child(toggle)
                .child(preview),
        )
    }
}

// ---------------------------------------------------------------- end

/// "End poll now?": votes stop and the results are final.
pub fn open_end_poll(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) -> Entity<EndPoll> {
    let view = cx.new(|_| EndPoll {
        state: state.clone(),
        channel: channel.to_owned(),
        message: message.to_owned(),
        ending: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, EndPoll::dev);
    view
}

pub struct EndPoll {
    state: Entity<AppState>,
    channel: String,
    message: String,
    ending: bool,
    error: Option<String>,
}

impl EndPoll {
    /// Development commands: `ok`.
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.end(window, cx);
        }
    }

    fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ending {
            return;
        }
        self.ending = true;
        self.error = None;
        cx.notify();
        let (channel, message) = (self.channel.clone(), self.message.clone());
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.end_poll(&channel, &message).await },
            |this: &mut Self, r, window, cx| {
                this.ending = false;
                match r {
                    Ok(poll) => {
                        let (channel, message) = (this.channel.clone(), this.message.clone());
                        this.state.update(cx, |s, cx| {
                            store_poll(s, &channel, &message, poll);
                            cx.notify();
                        });
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EndPoll {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let w = cx.entity().downgrade();
        Frame::new("end-poll")
            .title(t("End poll now?").into_owned())
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(t("End poll").into_owned())
                    .loading(self.ending)
                    .on_click(move |window, cx| {
                        w.update(cx, |this, cx| this.end(window, cx)).ok();
                    }),
            )
            .disabled(self.ending)
            .error(self.error.clone())
            .description(
                t("Voting stops for everyone and the results become final. This can't be undone.")
                    .into_owned(),
            )
    }
}

// ------------------------------------------------------------- voters

/// "Votes": who chose each answer, one answer at a time.
pub fn open_poll_voters(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) -> Entity<PollVoters> {
    let poll = find_poll(state.read(cx), channel, message);
    let answer = poll
        .as_ref()
        .and_then(|p| {
            p.answers
                .iter()
                .find(|a| a.count > 0)
                .or(p.answers.first())
                .map(|a| a.id)
        })
        .unwrap_or(0);
    let view = cx.new(|cx| {
        cx.observe(state, |_, _, cx| cx.notify()).detach();
        PollVoters {
            state: state.clone(),
            channel: channel.to_owned(),
            message: message.to_owned(),
            answer,
            users: vec![],
            next: None,
            loading: false,
            error: None,
            latest: 0,
        }
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    view.update(cx, |v, cx| v.load(false, window, cx));
    super::dev_view(cx, &view, PollVoters::dev);
    view
}

pub struct PollVoters {
    state: Entity<AppState>,
    channel: String,
    message: String,
    answer: u32,
    users: Vec<v0::User>,
    next: Option<String>,
    loading: bool,
    error: Option<String>,
    /// each request has a number; an answer for an older one is dropped
    latest: u64,
}

const VOTERS_PAGE: u32 = 50;

impl PollVoters {
    /// Development commands: `answer <id>`, `more`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "answer" => {
                if let Ok(id) = arg.parse() {
                    self.choose(id, window, cx)
                }
            }
            "more" => self.load(true, window, cx),
            _ => {}
        }
    }

    fn choose(&mut self, answer: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.answer == answer {
            return;
        }
        self.answer = answer;
        self.users.clear();
        self.next = None;
        self.load(false, window, cx);
    }

    fn load(&mut self, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.latest += 1;
        let request = self.latest;
        self.loading = true;
        self.error = None;
        cx.notify();
        let (channel, message, answer) = (self.channel.clone(), self.message.clone(), self.answer);
        let after = if more { self.next.clone() } else { None };
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                api.poll_voters(&channel, &message, answer, VOTERS_PAGE, after.as_deref())
                    .await
            },
            move |this: &mut Self, r, _, cx| {
                if request != this.latest {
                    return;
                }
                this.loading = false;
                match r {
                    Ok(page) => {
                        let v0::PollVoters {
                            ids,
                            users,
                            members,
                            ..
                        } = page;
                        // the people and their server names go to the store
                        this.state.update(cx, |s, _| {
                            for u in &users {
                                s.store.upsert_user(u.clone());
                            }
                            for m in members.unwrap_or_default() {
                                s.store
                                    .members
                                    .insert((m.id.server.clone(), m.id.user.clone()), m);
                            }
                        });
                        let ordered: Vec<v0::User> = ids
                            .iter()
                            .filter_map(|id| users.iter().find(|u| &u.id == id).cloned())
                            .collect();
                        this.next = if ids.len() as u32 >= VOTERS_PAGE {
                            ids.last().cloned()
                        } else {
                            None
                        };
                        if more {
                            this.users.extend(ordered);
                        } else {
                            this.users = ordered;
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for PollVoters {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let poll = find_poll(s, &self.channel, &self.message);
        let server = s.store.channels.get(&self.channel).and_then(|c| match c {
            v0::Channel::TextChannel { server, .. } => Some(server.clone()),
            _ => None,
        });
        let weak = cx.entity().downgrade();

        // the answers, as chips
        let mut chips = crate::ui::kit::hrow().flex_wrap().gap(px(8.));
        for a in poll.iter().flat_map(|p| p.answers.iter()) {
            let id = a.id;
            let selected = id == self.answer;
            let w = weak.clone();
            let hover = p.hover;
            chips = chips.child(
                crate::ui::kit::hrow()
                    .id(("poll-answer", id as usize))
                    .items_center()
                    .gap(px(4.))
                    .min_h(px(32.))
                    .max_w_full()
                    .px(px(12.))
                    .rounded_full()
                    .border_1()
                    .border_color(if selected { p.accent } else { border_subtle() })
                    .when(selected, |d| d.bg(p.accent.opacity(0.16)))
                    .text_size(px(13.))
                    .text_color(p.fg_primary)
                    .cursor_pointer()
                    .when(!selected, move |d| d.hover(move |d| d.bg(hover)))
                    .on_click(move |_, window, cx| {
                        w.update(cx, |this, cx| this.choose(id, window, cx)).ok();
                    })
                    .when_some(a.emoji.as_ref(), |d, e| d.child(emoji(s, e, 16.)))
                    .child(div().max_w(px(200.)).truncate().child(a.text.clone()))
                    .child(div().text_color(p.fg_muted).child(a.count.to_string())),
            );
        }

        // the people
        let mut list = v_flex()
            .id("poll-voters-list")
            .gap(px(4.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(border_subtle());
        if self.users.is_empty() {
            // not beside an error: nobody knows then
            if !self.loading && self.error.is_none() {
                list = list.child(
                    div()
                        .text_size(px(14.))
                        .text_color(p.fg_muted)
                        .child(t("Nobody chose this answer yet.").into_owned()),
                );
            }
        } else {
            for u in &self.users {
                let name = crate::ui::people::name_in(&s.store, &u.id, server.as_deref());
                let url = crate::ui::avatar::user_avatar(s, &u.id, server.as_deref());
                let person = crate::ui::kit::hrow()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(44.))
                    .child(crate::ui::profile::worn::around(
                        s,
                        &u.id,
                        32.,
                        "poll-voter",
                        crate::ui::avatar::avatar(url, 32., &p, None).into_any_element(),
                        cx,
                    ))
                    .child(crate::ui::profile::name_style::name_in_look(
                        name,
                        crate::ui::profile::name_style::member_look(s, server.as_deref(), &u.id),
                        14.,
                        20.,
                        gpui::FontWeight::NORMAL,
                        p.fg_primary,
                    ));
                list = list.child(crate::ui::people::opens_profile(
                    SharedString::from(format!("poll-voter-{}", u.id)),
                    &self.state,
                    &u.id,
                    server.as_deref(),
                    person,
                ));
            }
        }

        let w = weak.clone();
        let loading = self.loading;
        let more = self.next.is_some().then(|| {
            let b = parts::button(
                &p,
                "poll-voters-more",
                t("Show more").into_owned(),
                Variant::Tonal,
            );
            div().child(if loading {
                b.opacity(0.5)
            } else {
                b.on_click(move |_, window, cx| {
                    w.update(cx, |this, cx| this.load(true, window, cx)).ok();
                })
            })
        });
        let mut f = Frame::new("poll-voters").title(t("Votes").into_owned());
        if let Some(poll) = poll.as_ref() {
            f = f.description(poll.question.clone());
        }
        f.action(Action::close()).error(self.error.clone()).child(
            v_flex()
                .w_full()
                .min_w_0()
                .gap(px(12.))
                .child(chips)
                .child(list)
                .children(more),
        )
    }
}

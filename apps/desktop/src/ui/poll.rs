//! A poll in the message list (the web's
//! `components/app/interface/channels/text/poll/PollCard.tsx`) and the poll
//! rules and arithmetic (`pollModel.ts`), shared with the poll dialogs
//! (`ui/modals/poll.rs`).
//!
//! Works like the polls people know from Discord (Maher, 2026-12-31): first
//! the answers with their marks at the end of the row, "Show results" and
//! "Vote"; the bars, shares and counts come after voting, on "Show results",
//! or when the poll is over. A closed poll marks what won. Counts update
//! live through the store's poll events.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
};

use gpui::{
    AnyElement, App, AsyncApp, Entity, FontWeight, Hsla, Image, ImageFormat, Img,
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window, div, img, prelude::FluentBuilder, px, relative,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::{arg, colors, is_rtl, tf};

// ------------------------------------------------------------- model

/// Hours a poll may stay open: 1 h, 4 h, 8 h, 24 h, 3 days, 1 week, 2 weeks
pub const POLL_DURATIONS: [u32; 7] = [1, 4, 8, 24, 72, 168, 336];
/// Longest question, in characters
pub const QUESTION_MAX: usize = 300;
/// Longest answer, in characters
pub const ANSWER_MAX: usize = 55;
/// Fewest answers
pub const ANSWERS_MIN: usize = 2;
/// Most answers
pub const ANSWERS_MAX: usize = 10;

/// What still stops a poll from being sent (`draftProblem`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    Question,
    EmojiOnly,
    Answers,
    Answer,
    Same,
}

/// `draftProblem`: answers as (text, emoji).
pub fn draft_problem(question: &str, answers: &[(String, Option<String>)]) -> Option<Problem> {
    if question.trim().is_empty() || question.chars().count() > QUESTION_MAX {
        return Some(Problem::Question);
    }
    if answers
        .iter()
        .any(|(text, emoji)| emoji.is_some() && text.trim().is_empty())
    {
        return Some(Problem::EmojiOnly);
    }
    let filled: Vec<&String> = answers
        .iter()
        .map(|(t, _)| t)
        .filter(|t| !t.trim().is_empty())
        .collect();
    if filled.len() < ANSWERS_MIN || filled.len() > ANSWERS_MAX {
        return Some(Problem::Answers);
    }
    if filled.iter().any(|t| t.chars().count() > ANSWER_MAX) {
        return Some(Problem::Answer);
    }
    let mut seen = std::collections::HashSet::new();
    for text in filled {
        if !seen.insert(text.trim().to_lowercase()) {
            return Some(Problem::Same);
        }
    }
    None
}

/// `toDataPoll`: the poll as the server takes it (text trimmed, empty rows out).
pub fn to_data_poll(
    question: &str,
    answers: &[(String, Option<String>)],
    duration: u32,
    multiple: bool,
) -> serde_json::Value {
    let answers: Vec<serde_json::Value> = answers
        .iter()
        .filter(|(t, _)| !t.trim().is_empty())
        .map(|(t, e)| match e {
            Some(e) => serde_json::json!({ "text": t.trim(), "emoji": e }),
            None => serde_json::json!({ "text": t.trim() }),
        })
        .collect();
    serde_json::json!({
        "question": question.trim(),
        "answers": answers,
        "duration": duration,
        "allow_multiselect": multiple,
    })
}

/// Every vote of every answer.
pub fn poll_total(poll: &v0::Poll) -> u32 {
    poll.answers.iter().map(|a| a.count).sum()
}

/// The answers that won a closed poll (ties included; none without a vote).
pub fn poll_winners(poll: &v0::Poll) -> Vec<u32> {
    let most = poll.answers.iter().map(|a| a.count).max().unwrap_or(0);
    if most == 0 {
        return vec![];
    }
    poll.answers
        .iter()
        .filter(|a| a.count == most)
        .map(|a| a.id)
        .collect()
}

/// Whole percentages per answer that add up to 100 (largest remainder).
pub fn poll_percents(poll: &v0::Poll) -> Vec<u32> {
    let total = poll_total(poll);
    if total == 0 {
        return poll.answers.iter().map(|_| 0).collect();
    }
    let exact: Vec<f64> = poll
        .answers
        .iter()
        .map(|a| a.count as f64 * 100. / total as f64)
        .collect();
    let mut floors: Vec<u32> = exact.iter().map(|v| v.floor() as u32).collect();
    let mut left = 100i64 - floors.iter().map(|&f| f as i64).sum::<i64>();
    let mut order: Vec<(usize, f64)> = exact
        .iter()
        .enumerate()
        .map(|(i, v)| (i, v - v.floor()))
        .collect();
    order.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    for (i, _) in order {
        if left <= 0 {
            break;
        }
        floors[i] += 1;
        left -= 1;
    }
    floors
}

/// The answers chosen so far, after pressing `answer`: one at a time, or any
/// number where the poll allows it. Pressing a chosen one takes it back.
pub fn choose(chosen: &[u32], answer: u32, multiple: bool) -> Vec<u32> {
    if chosen.contains(&answer) {
        chosen.iter().copied().filter(|a| *a != answer).collect()
    } else if multiple {
        chosen.iter().copied().chain([answer]).collect()
    } else {
        vec![answer]
    }
}

/// Whether the card shows the shares: after voting, when asked for, when the
/// poll is over, and to people who can't vote.
pub fn shows_results(closed: bool, voted: bool, asked: bool, can_vote: bool) -> bool {
    closed || voted || asked || !can_vote
}

/// Whether a poll no longer takes votes (ended, or past its end time).
pub fn poll_closed(poll: &v0::Poll) -> bool {
    poll.ended || poll.expires_at.to_unix_timestamp_ms() <= chrono::Utc::now().timestamp_millis()
}

/// The author ends their own open poll; Manage Messages ends anyone's.
pub fn can_end_poll(author: bool, manage: bool, closed: bool) -> bool {
    !closed && (author || manage)
}

/// "N votes" (`plural(n, { one: "# vote", other: "# votes" })`).
pub fn votes_text(n: u32) -> String {
    tf(
        "{0, plural, one {# vote} other {# votes}}",
        &[(n as u64).into()],
    )
}

/// The label of a poll duration in hours.
pub fn duration_label(hours: u32) -> String {
    match hours {
        1 => t("1 hour"),
        4 => t("4 hours"),
        8 => t("8 hours"),
        24 => t("24 hours"),
        72 => t("3 days"),
        168 => t("1 week"),
        _ => t("2 weeks"),
    }
    .into_owned()
}

/// "6 days left": whole days, then hours, then minutes.
fn left_text(poll: &v0::Poll) -> String {
    let left = (poll.expires_at.to_unix_timestamp_ms() - chrono::Utc::now().timestamp_millis())
        .max(0)
        / 1000;
    // a minute of slack: a poll just posted for 24 hours says a day, not 23 hours
    let time = if left < 3600 - 60 {
        zrzur_i18n::t_args(
            "{n, plural, one {# minute} other {# minutes}}",
            &[("n", (((left + 59) / 60).max(1) as u64).into())],
        )
    } else if left < 86_400 - 60 {
        zrzur_i18n::t_args(
            "{n, plural, one {# hour} other {# hours}}",
            &[("n", (((left + 60) / 3600).max(1) as u64).into())],
        )
    } else {
        zrzur_i18n::t_args(
            "{days, plural, one {# day} other {# days}}",
            &[("days", (((left + 60) / 86_400).max(1) as u64).into())],
        )
    };
    zrzur_i18n::t_ctx_args("poll", "{0} left", &[("0", arg(time))])
}

/// The mark beside the time of a message that is a poll.
pub fn poll_label() -> impl IntoElement {
    use crate::ui::panels::z;
    crate::ui::kit::hrow()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(16.))
        .px(px(5.))
        .rounded(px(4.))
        .bg(z::card_hover())
        .text_color(z::fg_secondary())
        .text_size(px(11.))
        .line_height(px(11.))
        .font_weight(FontWeight::BOLD)
        .child(web_icon("poll", 12., z::fg_secondary()))
        .child(zrzur_i18n::t_ctx("message label", "Poll").into_owned())
}

// ------------------------------------------------------------- parts

/// The web's icons (`components/ui/icons/hugeicons`) this file and the poll
/// dialogs draw, tinted, as pictures (cached).
pub fn web_icon(name: &str, size: f32, color: Hsla) -> Img {
    const DRAWINGS: &[(&str, &str)] = &[
        ("smiley", include_str!("../../assets/hugeicons/smiley.svg")),
        ("medal", include_str!("../../assets/hugeicons/medal.svg")),
        ("poll", include_str!("../../assets/hugeicons/poll.svg")),
        ("check", include_str!("../../assets/hugeicons/check.svg")),
        (
            "caret-up",
            include_str!("../../assets/hugeicons/caret-up.svg"),
        ),
        (
            "caret-down",
            include_str!("../../assets/hugeicons/caret-down.svg"),
        ),
        ("x", include_str!("../../assets/hugeicons/x.svg")),
        ("plus", include_str!("../../assets/hugeicons/plus.svg")),
        // (lane dnd) the answers' bin and drag handle
        ("trash", include_str!("../../assets/hugeicons/trash.svg")),
        (
            "dots-six-vertical",
            include_str!("../../assets/hugeicons/dots-six-vertical.svg"),
        ),
    ];
    thread_local! {
        static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
    }
    let rgba = gpui::Rgba::from(color);
    let hex = format!(
        "#{:02x}{:02x}{:02x}",
        (rgba.r * 255.) as u8,
        (rgba.g * 255.) as u8,
        (rgba.b * 255.) as u8
    );
    let key = format!("{name}|{size}|{hex}|{}", rgba.a);
    let picture = CACHE.with(|c| {
        let mut drawn = c.borrow_mut();
        crate::ui::kit::icon::room(&mut drawn);
        drawn.entry(key)
            .or_insert_with(|| {
                let drawing = DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or("<svg></svg>");
                let start = drawing.find("<svg").and_then(|i| drawing[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
                let end = drawing.rfind("</svg>").unwrap_or(drawing.len());
                let body = drawing[start..end].replace("currentColor", &hex);
                let s = size; // GPUI draws an SVG picture at 2x its own size already
                let body = if name == "plus" { crate::ui::kit::icon::plus(s, &hex) } else { body };
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{}"><g stroke-width="1.5">{body}</g></svg>"#,
                    rgba.a
                );
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone()
    });
    img(picture).size(px(size)).flex_none()
}

/// An answer's emoji (`<Emoji>`): a custom one (an id) as its picture,
/// else the character.
pub fn emoji(state: &AppState, emoji: &str, size: f32) -> AnyElement {
    let custom = emoji.len() == 26 && emoji.chars().all(|c| c.is_ascii_alphanumeric());
    match (custom, state.config.as_ref().and_then(|c| c.files_url())) {
        (true, Some(base)) => img(SharedString::from(format!(
            "{}/emojis/{emoji}",
            base.trim_end_matches('/')
        )))
        .size(px(size))
        .flex_none()
        .into_any_element(),
        _ => super::emoji_box::unicode(emoji, size),
    }
}

/// `--z-border-subtle`
fn border_subtle() -> Hsla {
    gpui::white().opacity(0.06)
}
/// `--z-border-strong` (slate2)
fn border_strong() -> Hsla {
    crate::ui::frame::tok::current().border_strong
}
/// `--z-box-bg`
fn box_bg() -> Hsla {
    crate::ui::frame::tok::current().box_solid()
}
/// `--z-box-border`
fn box_border() -> Hsla {
    crate::ui::settings::parts::rgba(160, 170, 255, 0.08)
}

/// A message's poll in the store.
pub fn find_poll(state: &AppState, channel: &str, message: &str) -> Option<v0::Poll> {
    state
        .store
        .messages
        .get(channel)?
        .by_id
        .get(message)?
        .poll
        .clone()
}

/// Puts a poll the server sent back into the store.
pub fn store_poll(state: &mut AppState, channel: &str, message: &str, poll: v0::Poll) {
    if let Some(m) = state
        .store
        .messages
        .get_mut(channel)
        .and_then(|c| c.by_id.get_mut(message))
    {
        m.poll = Some(poll);
    }
}

// -------------------------------------------------------------- card

/// What a card is doing, per message: a request on its way, what went wrong,
/// the answers chosen but not sent yet, and whether the shares were asked for.
#[derive(Default)]
struct PollUi {
    busy: HashSet<String>,
    error: HashMap<String, String>,
    chosen: HashMap<String, Vec<u32>>,
    results: HashSet<String>,
}
impl gpui::Global for PollUi {}

fn ui(cx: &mut App) -> &mut PollUi {
    if !cx.has_global::<PollUi>() {
        cx.set_global(PollUi::default());
    }
    cx.global_mut::<PollUi>()
}

/// Development builds (lane features, `feat-vote <channel> <message|last>
/// <answer>`): the same as pressing an answer of a poll card.
#[cfg(debug_assertions)]
pub fn dev_press(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    answer: u32,
    cx: &mut App,
) {
    let message = if message == "last" {
        let s = state.read(cx);
        s.store
            .messages
            .get(channel)
            .and_then(|c| {
                c.by_id
                    .iter()
                    .rev()
                    .find(|(_, m)| m.poll.is_some())
                    .map(|(id, _)| id.clone())
            })
            .unwrap_or_default()
    } else {
        message.to_owned()
    };
    ui(cx).chosen.insert(message.clone(), vec![answer]);
    send(state, channel, &message, cx);
}

/// "Vote" sends the chosen answers; with a vote already given it is "Remove
/// vote" and takes them all back.
fn send(state: &Entity<AppState>, channel: &str, message: &str, cx: &mut App) {
    if ui(cx).busy.contains(message) {
        return;
    }
    let s = state.read(cx);
    let Some(api) = s.api.clone() else { return };
    let Some(poll) = find_poll(s, channel, message) else {
        return;
    };
    let mine = poll.me.clone().unwrap_or_default();
    let vote = mine.is_empty();
    let answers = if vote {
        ui(cx).chosen.get(message).cloned().unwrap_or_default()
    } else {
        mine
    };
    if answers.is_empty() {
        return;
    }
    ui(cx).busy.insert(message.to_owned());
    ui(cx).error.remove(message);
    state.update(cx, |_, cx| cx.notify());
    let (ch, msg) = (channel.to_owned(), message.to_owned());
    let fut = async move {
        // one request for each answer; what the server took before an error
        // stays, and shows as it is
        let mut last = None;
        for answer in answers {
            let done = if vote {
                api.vote_poll(&ch, &msg, answer).await
            } else {
                api.unvote_poll(&ch, &msg, answer).await
            };
            match done {
                Ok(poll) => last = Some(poll),
                Err(e) => return (last, Some(crate::errors::error_text(&e))),
            }
        }
        (last, None)
    };
    let state = state.clone();
    let (channel, message) = (channel.to_owned(), message.to_owned());
    cx.spawn(async move |cx: &mut AsyncApp| {
        let (poll, error) = match crate::runtime::run(fut).await {
            Ok(done) => done,
            Err(e) => (None, Some(e.to_string())),
        };
        let _ = cx.update(|cx| {
            let u = ui(cx);
            u.busy.remove(&message);
            match error {
                Some(e) => {
                    u.error.insert(message.clone(), e);
                }
                None => {
                    u.chosen.remove(&message);
                    u.results.remove(&message);
                }
            }
            state.update(cx, |s, cx| {
                if let Some(poll) = poll {
                    store_poll(s, &channel, &message, poll);
                }
                cx.notify();
            });
        });
    })
    .detach();
}

/// The poll card of a message, or nothing when it has no poll. For the
/// message list: `crate::ui::poll::render(&self.state, &channel, &id, cx)`.
pub fn render(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    cx: &mut App,
) -> Option<AnyElement> {
    let s = state.read(cx);
    let poll = find_poll(s, channel, message)?;
    let p = colors(cx);
    let u = cx.try_global::<PollUi>();
    let busy = u.is_some_and(|u| u.busy.contains(message));
    let error = u.and_then(|u| u.error.get(message).cloned());
    let chosen = u
        .and_then(|u| u.chosen.get(message).cloned())
        .unwrap_or_default();
    let asked = u.is_some_and(|u| u.results.contains(message));
    let closed = poll_closed(&poll);
    let total = poll_total(&poll);
    let percents = poll_percents(&poll);
    let winners = if closed { poll_winners(&poll) } else { vec![] };
    // threadIsReadOnly is not ported yet: a thread's own lock is not checked
    let can_vote = !closed && can(&s.store, channel, Permission::React);
    let multiple = poll.allow_multiselect;
    let voted = poll.me.as_ref().is_some_and(|m| !m.is_empty());
    let results = shows_results(closed, voted, asked, can_vote);
    let rtl = is_rtl();

    let mut answers = v_flex().w_full().gap(px(8.));
    for (i, answer) in poll.answers.iter().enumerate() {
        let id = answer.id;
        let mine = poll.me.as_ref().is_some_and(|m| m.contains(&id));
        let share = percents.get(i).copied().unwrap_or(0);
        let won = winners.contains(&id);
        // what the bar, the edge and the check are drawn in
        let ink = if won { p.success } else { p.accent };
        let marked = won || mine;
        let picked = !results && chosen.contains(&id);
        let (st, msg, before) = (state.clone(), message.to_owned(), chosen.clone());
        let strong = border_strong();
        let row = crate::ui::kit::hrow()
            .id(SharedString::from(format!("poll-{message}-{id}")))
            .relative()
            .overflow_hidden()
            .w_full()
            .items_center()
            // right to left: the answer on the right, the share or mark on the left
            .gap(px(8.))
            .min_h(px(50.))
            .px(px(16.))
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(if results && marked {
                ink.opacity(0.7)
            } else if picked {
                p.accent
            } else {
                border_subtle()
            })
            .bg(p.bg_input)
            .text_color(p.fg_primary)
            .text_size(px(14.))
            .line_height(px(20.))
            .when(results && share > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .when(!rtl, |d| d.left_0())
                        .when(rtl, |d| d.right_0())
                        .w(relative(share as f32 / 100.))
                        .bg(if marked { ink.opacity(0.22) } else { p.hover }),
                )
            })
            .when(!results, |d| {
                d.cursor_pointer()
                    .when(!picked, move |d| d.hover(move |d| d.border_color(strong)))
                    .when(!busy, |d| {
                        d.on_click(move |_, _, cx| {
                            ui(cx)
                                .chosen
                                .insert(msg.clone(), choose(&before, id, multiple));
                            ui(cx).error.remove(&msg);
                            st.update(cx, |_, cx| cx.notify());
                        })
                    })
            })
            .when_some(answer.emoji.as_ref(), |d, e| d.child(emoji(s, e, 24.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        crate::ui::bidi_text::BidiText::new(
                            SharedString::from(format!("poll-a-{message}-{id}")),
                            SharedString::from(answer.text.clone()),
                        )
                        .align(crate::ui::side::of_text()),
                    ),
            )
            .when(results, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.fg_secondary)
                        .child(votes_text(answer.count)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{share}%")),
                )
                .when(marked, |d| {
                    d.child(web_icon(if won { "medal" } else { "check" }, 20., ink))
                })
            })
            .when(!results, |d| d.child(mark(picked, multiple, p.accent)));
        answers = answers.child(row);
    }

    // "12 votes · 6 days left"; a press on the number shows who voted
    let after = if closed {
        zrzur_i18n::t_ctx("poll", "Poll closed").into_owned()
    } else {
        left_text(&poll)
    };
    let (st, ch, msg) = (state.clone(), channel.to_owned(), message.to_owned());
    let status = crate::ui::kit::hrow()
        .flex_1()
        .min_w(px(120.))
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(p.fg_muted)
        .child(
            div()
                .id(SharedString::from(format!("poll-voters-{message}")))
                .child(votes_text(total))
                .when(total > 0, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.underline())
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("See who voted").into_owned(),
                        ))
                        .on_click(move |_, window: &mut Window, cx| {
                            crate::ui::modals::poll::open_poll_voters(window, cx, &st, &ch, &msg);
                        })
                }),
        )
        .child(div().child("·"))
        .child(div().child(after))
        .when(!closed && !can_vote, |d| {
            d.child(div().child("·"))
                .child(div().child(t("You can't vote in this channel").into_owned()))
        });

    use crate::ui::panels::{Size, Variant, button};
    let (st, msg) = (state.clone(), message.to_owned());
    let look = move |on: bool| {
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let u = ui(cx);
            if on {
                u.results.insert(msg.clone())
            } else {
                u.results.remove(&msg)
            };
            st.update(cx, |_, cx| cx.notify());
        }
    };
    let (st, ch, msg) = (state.clone(), channel.to_owned(), message.to_owned());
    let go = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| send(&st, &ch, &msg, cx);
    let bid = |part: &str| SharedString::from(format!("poll-{part}-{message}"));
    let buttons = can_vote.then(|| {
        let row = crate::ui::kit::hrow()
            .flex_none()
            .items_center()
            .gap(px(8.));
        if voted {
            row.child(button(
                bid("remove"),
                Variant::Text,
                Size::Sm,
                busy,
                t("Remove vote").into_owned(),
                go,
            ))
        } else if asked {
            row.child(button(
                bid("back"),
                Variant::Text,
                Size::Sm,
                false,
                t("Back to voting").into_owned(),
                look(false),
            ))
        } else {
            row.child(button(
                bid("results"),
                Variant::Text,
                Size::Sm,
                false,
                t("Show results").into_owned(),
                look(true),
            ))
            .child(button(
                bid("vote"),
                Variant::Filled,
                Size::Sm,
                busy || chosen.is_empty(),
                zrzur_i18n::t_ctx("poll button", "Vote").into_owned(),
                go,
            ))
        }
    });

    Some(
        v_flex()
            .w_full()
            .max_w(px(CARD_W))
            .my(px(4.))
            .p(px(16.))
            .gap(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(box_border())
            .bg(box_bg())
            .child(
                div()
                    .w_full()
                    .text_size(px(16.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary)
                    .child(
                        crate::ui::bidi_text::BidiText::new(
                            SharedString::from(format!("poll-q-{message}")),
                            SharedString::from(poll.question.clone()),
                        )
                        .align(crate::ui::side::of_text()),
                    ),
            )
            .when(!closed, |d| {
                d.child(
                    crate::ui::kit::hrow()
                        .w_full()
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .text_color(p.fg_muted)
                        .child(if multiple {
                            t("Choose one or more answers").into_owned()
                        } else {
                            t("Choose one answer").into_owned()
                        }),
                )
            })
            .child(answers)
            .child(
                crate::ui::kit::hrow()
                    .w_full()
                    .min_h(px(32.))
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(status)
                    .children(buttons),
            )
            .when_some(error, |d, e| {
                d.child(
                    crate::ui::kit::hrow()
                        .w_full()
                        .text_size(px(13.))
                        .text_color(p.error)
                        .child(e),
                )
            })
            .into_any_element(),
    )
}

/// How wide a poll is.
const CARD_W: f32 = 440.;

/// What stands at the end of an answer while choosing: a ring, or a box
/// where more than one may be chosen.
fn mark(on: bool, multiple: bool, accent: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(if multiple { 6. } else { 12. }))
        .border_2()
        .border_color(if on { accent } else { border_strong() })
        .when(on && multiple, |d| {
            d.bg(accent).child(web_icon("check", 16., gpui::white()))
        })
        .when(on && !multiple, |d| {
            d.child(div().size(px(12.)).rounded(px(6.)).bg(accent))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(t: &str) -> (String, Option<String>) {
        (t.to_owned(), None)
    }

    #[test]
    fn choosing() {
        assert_eq!(choose(&[], 2, false), [2]);
        assert_eq!(choose(&[1], 2, false), [2]);
        assert_eq!(choose(&[2], 2, false), [0u32; 0]);
        assert_eq!(choose(&[1], 2, true), [1, 2]);
        assert_eq!(choose(&[1, 2], 1, true), [2]);
    }

    /// The shares stay covered until somebody voted or asked for them.
    #[test]
    fn results() {
        assert!(!shows_results(false, false, false, true));
        assert!(shows_results(false, true, false, true));
        assert!(shows_results(false, false, true, true));
        assert!(shows_results(true, false, false, false));
        assert!(shows_results(false, false, false, false));
    }

    #[test]
    fn problems() {
        assert_eq!(
            draft_problem("", &[a("x"), a("y")]),
            Some(Problem::Question)
        );
        assert_eq!(draft_problem("q", &[a("x"), a("")]), Some(Problem::Answers));
        assert_eq!(draft_problem("q", &[a("x"), a(" X ")]), Some(Problem::Same));
        assert_eq!(
            draft_problem("q", &[a("x"), ("".into(), Some("🙂".into()))]),
            Some(Problem::EmojiOnly)
        );
        assert_eq!(draft_problem("q", &[a("x"), a("y")]), None);
    }
}

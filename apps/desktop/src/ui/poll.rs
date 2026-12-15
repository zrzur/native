//! A poll in the message list (the web's
//! `components/app/interface/channels/text/poll/PollCard.tsx`) and the poll
//! rules and arithmetic (`pollModel.ts`), shared with the poll dialogs
//! (`ui/modals/poll.rs`).
//!
//! Each answer is a large row people press to vote, with a bar, the share
//! and the count; your own choice is marked; a closed poll marks what won.
//! Counts update live through the store's poll events.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use gpui::{
    AnyElement, App, AsyncApp, Entity, FontWeight, Hsla, Image, ImageFormat, Img, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, img, prelude::FluentBuilder, px,
    relative,
};
use gpui_component::{h_flex, v_flex};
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
    poll.answers.iter().filter(|a| a.count == most).map(|a| a.id).collect()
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
    let mut order: Vec<(usize, f64)> = exact.iter().enumerate().map(|(i, v)| (i, v - v.floor())).collect();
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

/// Pressing an answer chooses it, or takes it back if it is yours.
pub fn is_vote(poll: &v0::Poll, answer: u32) -> bool {
    !poll.me.as_ref().is_some_and(|m| m.contains(&answer))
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
    tf("{0, plural, one {# vote} other {# votes}}", &[(n as u64).into()])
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

/// When the poll ends, for "Ends {0}" (the web: `dayjs(expires_at).fromNow()`;
/// the app has no relative-time strings yet, so minutes, the time of day,
/// or days).
fn ends_text(poll: &v0::Poll) -> String {
    let ms = poll.expires_at.to_unix_timestamp_ms();
    let left = (ms - chrono::Utc::now().timestamp_millis()).max(0) / 1000;
    if left < 3600 {
        zrzur_i18n::t_args(
            "{n, plural, one {# minute} other {# minutes}}",
            &[("n", (((left + 59) / 60).max(1) as u64).into())],
        )
    } else if left < 86_400 - 60 {
        // the time of day alone only when it ends today; a poll posted for
        // 24 hours read "Ends 08:19" (the time it was posted) before
        let end = chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).date_naive());
        let style = if end == Some(chrono::Local::now().date_naive()) {
            zrzur_markdown::TimestampStyle::ShortTime
        } else {
            zrzur_markdown::TimestampStyle::ShortDateTime
        };
        crate::ui::time::timestamp(ms / 1000, style).trim().to_owned()
    } else {
        // a minute of slack: a 24-hour poll is "1 day", as the web's "in a day"
        zrzur_i18n::t_args(
            "{days, plural, one {# day} other {# days}}",
            &[("days", (((left + 60) / 86_400).max(1) as u64).into())],
        )
    }
}

// ------------------------------------------------------------- parts

/// The web's icons (`components/ui/icons/hugeicons`) this file and the poll
/// dialogs draw, tinted, as pictures (cached).
pub fn web_icon(name: &str, size: f32, color: Hsla) -> Img {
    const DRAWINGS: &[(&str, &str)] = &[
        ("smiley", include_str!("../../assets/hugeicons/smiley.svg")),
        ("medal", include_str!("../../assets/hugeicons/medal.svg")),
        ("check", include_str!("../../assets/hugeicons/check.svg")),
        ("caret-up", include_str!("../../assets/hugeicons/caret-up.svg")),
        ("caret-down", include_str!("../../assets/hugeicons/caret-down.svg")),
        ("x", include_str!("../../assets/hugeicons/x.svg")),
        ("plus", include_str!("../../assets/hugeicons/plus.svg")),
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
        c.borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let drawing = DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or("<svg></svg>");
                let start = drawing.find("<svg").and_then(|i| drawing[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
                let end = drawing.rfind("</svg>").unwrap_or(drawing.len());
                let body = drawing[start..end].replace("currentColor", &hex);
                let s = size; // GPUI draws an SVG picture at 2x its own size already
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
        _ => div()
            .flex_none()
            .text_size(px(size))
            .line_height(px(size))
            .child(emoji.to_owned())
            .into_any_element(),
    }
}

/// `--z-border-subtle`
fn border_subtle() -> Hsla {
    gpui::white().opacity(0.06)
}
/// `--z-border-strong` (slate2)
fn border_strong() -> Hsla {
    gpui::rgb(0x2E3249).into()
}
/// `--z-box-bg`
fn box_bg() -> Hsla {
    gpui::rgb(0x141522).into()
}
/// `--z-box-border`
fn box_border() -> Hsla {
    crate::ui::settings::parts::rgba(160, 170, 255, 0.08)
}

/// A message's poll in the store.
pub fn find_poll(state: &AppState, channel: &str, message: &str) -> Option<v0::Poll> {
    state.store.messages.get(channel)?.by_id.get(message)?.poll.clone()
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

/// What a card is doing (`busy`, `error`), per message.
#[derive(Default)]
struct PollUi {
    busy: HashMap<String, u32>,
    error: HashMap<String, String>,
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
pub fn dev_press(state: &Entity<AppState>, channel: &str, message: &str, answer: u32, cx: &mut App) {
    let message = if message == "last" {
        let s = state.read(cx);
        s.store
            .messages
            .get(channel)
            .and_then(|c| c.by_id.iter().rev().find(|(_, m)| m.poll.is_some()).map(|(id, _)| id.clone()))
            .unwrap_or_default()
    } else {
        message.to_owned()
    };
    press(state, channel, &message, answer, cx);
}

fn press(state: &Entity<AppState>, channel: &str, message: &str, answer: u32, cx: &mut App) {
    if ui(cx).busy.contains_key(message) {
        return;
    }
    let s = state.read(cx);
    let Some(api) = s.api.clone() else { return };
    let Some(poll) = find_poll(s, channel, message) else {
        return;
    };
    let vote = is_vote(&poll, answer);
    ui(cx).busy.insert(message.to_owned(), answer);
    ui(cx).error.remove(message);
    state.update(cx, |_, cx| cx.notify());
    let (ch, msg) = (channel.to_owned(), message.to_owned());
    let fut = async move {
        if vote {
            api.vote_poll(&ch, &msg, answer).await
        } else {
            api.unvote_poll(&ch, &msg, answer).await
        }
    };
    let state = state.clone();
    let (channel, message) = (channel.to_owned(), message.to_owned());
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = match crate::runtime::run(fut).await {
            Ok(Ok(poll)) => Ok(poll),
            Ok(Err(e)) => Err(crate::errors::error_text(&e)),
            Err(e) => Err(e.to_string()),
        };
        let _ = cx.update(|cx| {
            ui(cx).busy.remove(&message);
            match result {
                Ok(poll) => state.update(cx, |s, cx| {
                    store_poll(s, &channel, &message, poll);
                    cx.notify();
                }),
                Err(e) => {
                    ui(cx).error.insert(message.clone(), e);
                    state.update(cx, |_, cx| cx.notify());
                }
            }
        });
    })
    .detach();
}

/// The poll card of a message, or nothing when it has no poll. For the
/// message list: `crate::ui::poll::render(&self.state, &channel, &id, cx)`.
pub fn render(state: &Entity<AppState>, channel: &str, message: &str, cx: &mut App) -> Option<AnyElement> {
    let s = state.read(cx);
    let poll = find_poll(s, channel, message)?;
    let p = colors(cx);
    let busy = cx.try_global::<PollUi>().and_then(|u| u.busy.get(message).copied());
    let error = cx.try_global::<PollUi>().and_then(|u| u.error.get(message).cloned());
    let closed = poll_closed(&poll);
    let total = poll_total(&poll);
    let percents = poll_percents(&poll);
    let winners = if closed { poll_winners(&poll) } else { vec![] };
    // threadIsReadOnly is not ported yet: a thread's own lock is not checked
    let can_vote = !closed && can(&s.store, channel, Permission::React);
    let multiple = poll.allow_multiselect;
    let rtl = is_rtl();

    let mut answers = v_flex().gap(px(8.));
    for (i, answer) in poll.answers.iter().enumerate() {
        let id = answer.id;
        let mine = poll.me.as_ref().is_some_and(|m| m.contains(&id));
        let share = percents.get(i).copied().unwrap_or(0);
        let winner = winners.contains(&id);
        let is_busy = busy == Some(id);
        let bar = div()
            .absolute()
            .top_0()
            .bottom_0()
            .when(!rtl, |d| d.left_0())
            .when(rtl, |d| d.right_0())
            .w(relative(share as f32 / 100.))
            .bg(if mine { p.accent.opacity(0.16) } else { p.hover });
        let mark = div()
            .flex_none()
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if multiple { 4. } else { 9999. }))
            .border_2()
            .border_color(if mine { p.accent } else { border_strong() })
            .when(mine, |d| d.bg(p.accent).child(web_icon("check", 14., gpui::white())));
        let (st, ch, msg) = (state.clone(), channel.to_owned(), message.to_owned());
        let strong = border_strong();
        let hover_bg = p.hover;
        let row = h_flex()
            .id(SharedString::from(format!("poll-{message}-{id}")))
            .relative()
            .overflow_hidden()
            .items_center()
            // right to left: mark and answer on the right, the share on the left
            .when(rtl, |d| d.flex_row_reverse())
            .gap(px(8.))
            .min_h(px(44.))
            .p(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(if mine { p.accent } else { border_subtle() })
            .bg(p.bg_input)
            .text_color(p.fg_primary)
            .text_size(px(14.))
            .when(is_busy, |d| d.opacity(0.7))
            .when(can_vote, |d| {
                d.cursor_pointer()
                    .when(!mine, move |d| d.hover(move |d| d.border_color(strong)))
                    .active(move |d| d.bg(hover_bg))
                    .on_click(move |_, _, cx| press(&st, &ch, &msg, id, cx))
            })
            .child(bar)
            .child(mark)
            .when_some(answer.emoji.as_ref(), |d, e| d.child(emoji(s, e, 20.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(winner, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(crate::ui::bidi_text::BidiText::new(
                        SharedString::from(format!("poll-a-{message}-{id}")),
                        SharedString::from(answer.text.clone()),
                    )),
            )
            .when(winner, |d| d.child(web_icon("medal", 16., p.warning)))
            .child(
                v_flex()
                    .flex_none()
                    .when(!rtl, |d| d.items_end())
                    .when(rtl, |d| d.items_start())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{share}%"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(p.fg_muted)
                            .child(votes_text(answer.count)),
                    ),
            );
        answers = answers.child(row);
    }

    let mut status = if closed {
        format!("{} · {}", votes_text(total), t("Final results"))
    } else {
        format!("{} · {}", votes_text(total), tf("Ends {0}", &[arg(ends_text(&poll))]))
    };
    if !closed && !can_vote {
        status.push_str(" · ");
        status.push_str(&t("You can't vote in this channel"));
    }
    let (st, ch, msg) = (state.clone(), channel.to_owned(), message.to_owned());
    let footer = h_flex()
        .flex_wrap()
        .when(rtl, |d| d.flex_row_reverse())
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(div().text_size(px(12.)).text_color(p.fg_muted).child(status))
        .when(total > 0, |d| {
            d.child(
                div()
                    .id(SharedString::from(format!("poll-voters-{message}")))
                    .min_h(px(24.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent_text)
                    .hover(|d| d.underline())
                    .on_click(move |_, window: &mut Window, cx| {
                        crate::ui::modals::poll::open_poll_voters(window, cx, &st, &ch, &msg);
                    })
                    .child(t("See who voted").into_owned()),
            )
        });

    Some(
        v_flex()
            .w_full()
            .max_w(px(480.))
            .my(px(4.))
            .p(px(12.))
            .gap(px(8.))
            .rounded(px(16.))
            .border_1()
            .border_color(box_border())
            .bg(box_bg())
            .child(
                div()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary)
                    .child(crate::ui::bidi_text::BidiText::new(
                        SharedString::from(format!("poll-q-{message}")),
                        SharedString::from(poll.question.clone()),
                    )),
            )
            .child(div().text_size(px(12.)).text_color(p.fg_muted).child(if multiple {
                t("Choose one or more answers").into_owned()
            } else {
                t("Choose one answer").into_owned()
            }))
            .child(answers)
            .child(footer)
            .when_some(error, |d, e| {
                d.child(div().text_size(px(13.)).text_color(p.error).child(e))
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(t: &str) -> (String, Option<String>) {
        (t.to_owned(), None)
    }

    #[test]
    fn problems() {
        assert_eq!(draft_problem("", &[a("x"), a("y")]), Some(Problem::Question));
        assert_eq!(draft_problem("q", &[a("x"), a("")]), Some(Problem::Answers));
        assert_eq!(draft_problem("q", &[a("x"), a(" X ")]), Some(Problem::Same));
        assert_eq!(
            draft_problem("q", &[a("x"), ("".into(), Some("🙂".into()))]),
            Some(Problem::EmojiOnly)
        );
        assert_eq!(draft_problem("q", &[a("x"), a("y")]), None);
    }
}

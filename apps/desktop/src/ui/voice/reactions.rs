//! Quick reactions in a call: an emoji over someone's tile for a few
//! seconds. The server passes them to the people in the call and keeps
//! nothing; your own shows when it comes back, like everybody's.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Entity, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::tok;
use crate::state::AppState;
use crate::ui::{emoji_prefs, menus};
use crate::voice;

/// How long one stays on the tile
const SHOWN: Duration = Duration::from_millis(3500);
/// The ones offered first; the ones you use most come before them
const USUAL: [&str; 8] = ["👍", "❤️", "😂", "👏", "🎉", "😮", "🔥", "👋"];

struct Shown {
    channel: String,
    user: String,
    emoji: String,
    at: Instant,
    /// A second one of the same person moves again
    serial: u64,
}

#[derive(Default)]
struct Reactions {
    list: Vec<Shown>,
    serial: u64,
}

impl Reactions {
    /// The newest of a person replaces their last one
    fn add(&mut self, channel: &str, user: &str, emoji: &str, now: Instant) {
        self.list
            .retain(|s| s.user != user && now.duration_since(s.at) < SHOWN);
        self.serial += 1;
        self.list.push(Shown {
            channel: channel.to_owned(),
            user: user.to_owned(),
            emoji: emoji.to_owned(),
            at: now,
            serial: self.serial,
        });
    }

    fn of(&self, channel: &str, user: &str, now: Instant) -> Option<(String, u64)> {
        self.list
            .iter()
            .find(|s| s.user == user && s.channel == channel && now.duration_since(s.at) < SHOWN)
            .map(|s| (s.emoji.clone(), s.serial))
    }
}

thread_local! {
    static REACTIONS: RefCell<Reactions> = RefCell::new(Reactions::default());
}

/// Socket events; called for each one (subscribers.rs)
pub fn on_gateway(event: &zrzur_core::types::EventV1, cx: &mut App) {
    if let zrzur_core::types::EventV1::VoiceReaction {
        channel_id,
        user,
        emoji,
    } = event
    {
        show(channel_id, user, emoji, cx);
    }
}

pub fn show(channel: &str, user: &str, emoji: &str, cx: &mut App) {
    if !voice::get(cx).is_some_and(|v| v.read(cx).in_call(channel)) {
        return;
    }
    REACTIONS.with(|r| r.borrow_mut().add(channel, user, emoji, Instant::now()));
    voice::update(cx, |_, _| {});
    // drawn once more when its time is over
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(SHOWN + Duration::from_millis(30))
            .await;
        let _ = cx.update(|cx| voice::update(cx, |_, _| {}));
    })
    .detach();
}

/// The emoji over `user`'s tile now, `h` the tile's height
pub fn on_tile(channel: &str, user: &str, h: f32) -> Option<AnyElement> {
    let (emoji, serial) = REACTIONS.with(|r| r.borrow().of(channel, user, Instant::now()))?;
    let size = (h * 0.24).clamp(22., 56.);
    let glyph = crate::ui::interactions::components::emoji_element(&emoji, size)?;
    let place = div()
        .absolute()
        .top(px(if h < 110. { 5. } else { 12. }))
        .right(px(if h < 110. { 5. } else { 12. }))
        .child(glyph);
    if crate::ui::kit::presence::css_still() {
        return Some(place.into_any_element());
    }
    let total = SHOWN.as_secs_f32();
    Some(
        place
            .with_animation(
                SharedString::from(format!("vc-reaction:{user}:{serial}")),
                Animation::new(SHOWN),
                move |d, t| {
                    // up into place in a fifth of a second, away in the last third
                    let into = (t * total / 0.2).clamp(0., 1.);
                    let away = ((1. - t) * total / 0.3).clamp(0., 1.);
                    let settle = 1. - (1. - into).powi(3);
                    d.opacity(settle.min(away)).mt(px((1. - settle) * 14.))
                },
            )
            .into_any_element(),
    )
}

/// Your most used emoji, filled up with the usual ones, eight in all
fn offered() -> Vec<String> {
    let mine = emoji_prefs::most_used(4).into_iter().map(|p| p.reaction());
    fill(mine, USUAL.iter().map(|e| (*e).to_owned()))
}

fn fill(mine: impl Iterator<Item = String>, usual: impl Iterator<Item = String>) -> Vec<String> {
    // "❤" and "❤️" are one emoji
    let plain = |e: &str| e.replace('\u{fe0f}', "");
    let mut out: Vec<String> = Vec::new();
    for e in mine.chain(usual) {
        if out.len() < USUAL.len() && !out.iter().any(|o| plain(o) == plain(&e)) {
            out.push(e);
        }
    }
    out
}

/// The row of emoji, opened by the call's reaction button; it stays open so
/// several can be sent
pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let st = state.clone();
    let list = offered();
    let build: menus::Build = Rc::new(move |_, _| {
        let (st, list) = (st.clone(), list.clone());
        let row: menus::Custom = Rc::new(move |_, _| {
            crate::ui::kit::hrow()
                .gap(px(2.))
                .children(list.iter().enumerate().filter_map(|(i, e)| {
                    let (st, emoji) = (st.clone(), e.clone());
                    Some(
                        div()
                            .id(SharedString::from(format!("vc-react-{i}")))
                            .size(px(40.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .cursor_pointer()
                            .hover(|d| {
                                d.bg(crate::ui::frame::mix(
                                    tok::fg_primary(),
                                    tok::bg_raised(),
                                    0.12,
                                ))
                            })
                            .child(crate::ui::interactions::components::emoji_element(e, 26.)?)
                            .on_click(move |_, _, cx| send(&st, &emoji, cx)),
                    )
                }))
                .into_any_element()
        });
        let mut menu = menus::Menu::new(vec![menus::Entry::Custom(row)]);
        menu.min_w = 0.;
        // as wide as its eight emoji: the menus' 280 px cut the last ones off
        menu.max_w = None;
        menu.anchor = gpui::Anchor::BottomLeft;
        menu
    });
    let at = window.mouse_position();
    menus::open_at(
        gpui::point(at.x, at.y - px(28.)),
        Some(state),
        build,
        window,
        cx,
    );
}

fn send(state: &Entity<AppState>, emoji: &str, cx: &mut App) {
    let Some(channel) = voice::get(cx).and_then(|v| v.read(cx).channel.clone()) else {
        return;
    };
    let emoji = emoji.to_owned();
    menus::message::call::<()>(
        state,
        cx,
        move |api| Box::pin(async move { api.react_in_call(&channel, &emoji).await }),
        |_, _| {},
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_for_each_person_for_a_moment() {
        let (mut r, t) = (Reactions::default(), Instant::now());
        r.add("call", "a", "👍", t);
        r.add("call", "b", "🎉", t);
        r.add("call", "a", "❤️", t + SHOWN / 2);
        assert_eq!(r.of("call", "a", t + SHOWN / 2).unwrap().0, "❤️");
        assert_eq!(r.of("call", "b", t + SHOWN / 2).unwrap().0, "🎉");
        assert_eq!(r.of("other", "a", t + SHOWN / 2), None);
        // each one's own time
        assert_eq!(r.of("call", "b", t + SHOWN), None);
        assert!(r.of("call", "a", t + SHOWN).is_some());
        assert_eq!(r.of("call", "a", t + SHOWN * 2), None);
    }

    #[test]
    fn yours_first_and_none_twice() {
        let list = fill(
            ["🔥", "❤"].into_iter().map(String::from),
            USUAL.iter().map(|e| e.to_string()),
        );
        assert_eq!(list.len(), 8);
        assert_eq!(&list[..3], ["🔥", "❤", "👍"]);
        assert_eq!(list.iter().filter(|e| e.starts_with('❤')).count(), 1);
    }
}

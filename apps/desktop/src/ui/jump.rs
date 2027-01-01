//! (lane routes) Jumping to a message, the web's history controller
//! (`channels/text/history/controller.ts` `toMessage`, `around`, `newer`,
//! `toPresent`) and `HistoryScroller.tsx` (scroll to the row, then the
//! `zJumpFlash` highlight, here `kit::presence::flash`).
//!
//! - [`jump_to`]: a message link, a reply line, a pin, a search result, an
//!   inbox entry. When the message is in the held history the channel opens
//!   and scrolls to it; otherwise the history around it is fetched
//!   (`?nearby=<id>`) and replaces what the channel held, which is then
//!   "detached" from the present.
//! - [`load_newer`]: scrolling down in a detached history fetches the next
//!   page (`?after=<newest>&sort=Oldest`) until the present is reached.
//! - [`to_present`]: "Jump to present" in a detached history fetches the
//!   newest page again.
//! - [`after_rebuild`]: the chat calls it after its rows change; a waiting
//!   jump scrolls to its row and flashes it.
//! - [`take_skip`] / [`drop_detached`]: `AppState::load_messages` asks these
//!   so opening the channel for a jump does not fetch the newest page over
//!   the history around the message.

use std::collections::HashSet;

use gpui::{App, Entity, Global, ListOffset, ListState, px};
use zrzur_core::models as v0;

use crate::state::{AppState, Route, StateEvent};

#[derive(Default)]
struct Jumps {
    /// (channel, message) to scroll to once its row exists
    pending: Option<(String, String)>,
    /// channels whose held history does not reach the present
    detached: HashSet<String>,
    /// the next `load_messages` of this channel is the jump's own
    skip: Option<String>,
    /// channels fetching a newer page
    newer: HashSet<String>,
    /// the held history has the pending jump's page (held, or fetched)
    ready: bool,
}

impl Global for Jumps {}

fn jumps(cx: &mut App) -> &mut Jumps {
    cx.default_global::<Jumps>()
}

const PAGE: usize = AppState::PAGE;

fn route_of(s: &AppState, channel: &str) -> Route {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Route::Channel {
            server: server.clone(),
            channel: channel.to_owned(),
        },
        _ => match s
            .store
            .servers
            .iter()
            .find(|(_, sv)| sv.channels.iter().any(|c| c == channel))
        {
            Some((server, _)) => Route::Channel {
                server: server.clone(),
                channel: channel.to_owned(),
            },
            None => Route::Conversation(channel.to_owned()),
        },
    }
}

/// Shows `channel` (opening it if needed) and asks the chat to rebuild, so
/// [`after_rebuild`] finds the row. `keep`: the held history must stay as
/// it is (it does not reach the present), so opening fetches nothing.
fn show(state: &Entity<AppState>, channel: &str, keep: bool, cx: &mut App) {
    jumps(cx).ready = true;
    let here = state.read(cx).current_channel().as_deref() == Some(channel);
    let ch = channel.to_owned();
    if here {
        state.update(cx, |_, cx| cx.emit(StateEvent::Messages(ch)));
    } else {
        let route = route_of(state.read(cx), channel);
        if keep {
            jumps(cx).skip = Some(ch);
        }
        state.update(cx, |s, cx| s.navigate(route, cx));
    }
}

/// Opens `channel` at `message` with the highlight (`toMessage`).
pub fn jump_to(state: &Entity<AppState>, channel: &str, message: &str, cx: &mut App) {
    let j = jumps(cx);
    j.pending = Some((channel.to_owned(), message.to_owned()));
    j.ready = false;
    let held = state
        .read(cx)
        .store
        .messages
        .get(channel)
        .is_some_and(|l| l.by_id.contains_key(message));
    if held {
        let keep = is_detached(channel, cx);
        show(state, channel, keep, cx);
        return;
    }
    // `around`: the history around the message replaces what we hold
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let (ch, id) = (channel.to_owned(), message.to_owned());
    let state = state.clone();
    cx.spawn(async move |cx| {
        let opts: v0::OptionsQueryMessages = serde_json::from_value(serde_json::json!({
            "limit": PAGE, "nearby": id, "include_users": true
        }))
        .expect("options");
        let c2 = ch.clone();
        let result = crate::runtime::run(async move { api.messages(&c2, &opts).await }).await;
        let _ = cx.update(|cx| {
            let Ok(Ok(page)) = result else {
                // the history could not load: open the channel as it is
                jumps(cx).pending = None;
                show(&state, &ch, false, cx);
                return;
            };
            let (messages, users, members) = split(page);
            let whole = messages.len() < PAGE;
            state.update(cx, |s, _| {
                s.store.messages.remove(&ch);
                // requested 0: a page around a message says nothing on the start
                s.store.apply_page(&ch, messages, users, members, 0, false);
                if let Some(list) = s.store.messages.get_mut(&ch)
                    && whole
                {
                    // fewer than a page: the channel holds no more on either side
                    list.reached_start = true;
                    list.at_end = true;
                }
            });
            if whole {
                jumps(cx).detached.remove(&ch);
            } else {
                jumps(cx).detached.insert(ch.clone());
            }
            show(&state, &ch, !whole, cx);
        });
    })
    .detach();
}

fn split(page: v0::BulkMessageResponse) -> (Vec<v0::Message>, Vec<v0::User>, Vec<v0::Member>) {
    match page {
        v0::BulkMessageResponse::JustMessages(m) => (m, vec![], vec![]),
        v0::BulkMessageResponse::MessagesAndUsers {
            messages,
            users,
            members,
        } => (messages, users, members.unwrap_or_default()),
    }
}

/// Whether the held history of `channel` stops before the present.
pub fn is_detached(channel: &str, cx: &App) -> bool {
    cx.try_global::<Jumps>()
        .is_some_and(|j| j.detached.contains(channel))
}

/// `AppState::load_messages`: true when this load is the jump's own
/// opening of the channel (the history around the message stays).
pub fn take_skip(channel: &str, cx: &mut App) -> bool {
    let j = jumps(cx);
    if j.skip.as_deref() == Some(channel) {
        j.skip = None;
        true
    } else {
        false
    }
}

/// `AppState::load_messages` on a detached channel: it opens at the
/// present again, so the old history goes (true when it was detached).
pub fn drop_detached(channel: &str, cx: &mut App) -> bool {
    jumps(cx).detached.remove(channel)
}

/// `newer`: the reader is near the bottom of a detached history.
pub fn load_newer(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    if !is_detached(channel, cx) || jumps(cx).newer.contains(channel) {
        return;
    }
    let Some(after) = state
        .read(cx)
        .store
        .messages
        .get(channel)
        .and_then(|l| l.newest())
        .map(str::to_owned)
    else {
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    jumps(cx).newer.insert(channel.to_owned());
    let ch = channel.to_owned();
    let state = state.clone();
    cx.spawn(async move |cx| {
        let opts: v0::OptionsQueryMessages = serde_json::from_value(serde_json::json!({
            "limit": PAGE, "after": after, "sort": "Oldest", "include_users": true
        }))
        .expect("options");
        let c2 = ch.clone();
        let result = crate::runtime::run(async move { api.messages(&c2, &opts).await }).await;
        let _ = cx.update(|cx| {
            jumps(cx).newer.remove(&ch);
            let Ok(Ok(page)) = result else { return };
            let (messages, users, members) = split(page);
            let end = messages.len() < PAGE;
            state.update(cx, |s, cx| {
                s.store.apply_page(&ch, messages, users, members, 0, false);
                if end && let Some(list) = s.store.messages.get_mut(&ch) {
                    list.at_end = true;
                }
                cx.emit(StateEvent::Messages(ch.clone()));
                if end {
                    s.ack_current(cx);
                }
            });
            if end {
                jumps(cx).detached.remove(&ch);
            }
        });
    })
    .detach();
}

/// `toPresent` in a detached history: fetch the newest page again (true
/// when it did; the caller then scrolls to the end as usual).
pub fn to_present(state: &Entity<AppState>, channel: &str, cx: &mut App) -> bool {
    if !jumps(cx).detached.remove(channel) {
        return false;
    }
    let ch = channel.to_owned();
    state.update(cx, |s, cx| {
        s.store.messages.remove(&ch);
        s.load_messages(ch, cx);
    });
    true
}

/// The chat's rows changed: a waiting jump to one of them scrolls there
/// (with a few rows of context above it) and flashes the row.
pub fn after_rebuild(channel: &str, keys: &[String], list: &ListState, cx: &mut App) {
    let Some((ch, id)) = cx
        .try_global::<Jumps>()
        .filter(|j| j.ready)
        .and_then(|j| j.pending.clone())
    else {
        return;
    };
    if ch != channel {
        return;
    }
    // an id that is no longer there lands on the first message after it
    let target = keys.iter().position(|k| *k == id).or_else(|| {
        keys.iter().position(|k| {
            !k.starts_with("start")
                && !k.starts_with("day:")
                && !k.starts_with("pending:")
                && k.as_str() > id.as_str()
        })
    });
    let Some(ix) = target else { return };
    jumps(cx).pending = None;
    list.set_follow_mode(gpui::FollowMode::Normal);
    list.scroll_to(ListOffset {
        item_ix: ix.saturating_sub(2),
        offset_in_item: px(0.),
    });
    crate::ui::kit::presence::flash(&keys[ix]);
}

/// Dev command `jump <channel> old`: to the 10th message of the channel
/// from its start, which the open history does not hold (the `nearby` path).
pub fn dev_jump_old(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let ch = channel.to_owned();
    let state = state.clone();
    cx.spawn(async move |cx| {
        let opts: v0::OptionsQueryMessages =
            serde_json::from_value(serde_json::json!({ "limit": 10, "sort": "Oldest" }))
                .expect("options");
        let c2 = ch.clone();
        let result = crate::runtime::run(async move { api.messages(&c2, &opts).await }).await;
        let _ = cx.update(|cx| {
            let Ok(Ok(page)) = result else { return };
            let (messages, _, _) = split(page);
            if let Some(m) = messages.last() {
                log::warn!("dev jump: {} {}", ch, m.id);
                jump_to(&state, &ch, &m.id, cx);
            }
        });
    })
    .detach();
}

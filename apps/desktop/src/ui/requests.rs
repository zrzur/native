//! Conversations that wait (Zrzur Shield): the web's
//! `navigation/channels/MessageRequests.tsx` ("Message requests" at the top
//! of the conversations) and `SpamFolder.tsx` (the Spam folder under them,
//! proposal 0026), with `client/shield.ts isPendingRequest` and
//! `spamRequests.ts isSpamConversation`. Also opening Saved notes.
//!
//! Both groups are closed until opened and draw nothing when empty. The
//! conversation rows themselves are the sidebar's: the caller passes its
//! own row (`row(channel_id)`).

use gpui::{
    AnyElement, App, Entity, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models::{Channel, RelationshipStatus};
use zrzur_i18n::t;

use super::home_kit::{self as kit, hrow, icon, tok};
use crate::state::{AppState, Route};

/// Which of the two groups are open (kept for the session, as the web's
/// signals are).
#[derive(Default)]
struct Open {
    requests: bool,
    spam: bool,
}

impl Global for Open {}

fn open_state(cx: &App) -> (bool, bool) {
    cx.try_global::<Open>().map(|o| (o.requests, o.spam)).unwrap_or_default()
}

fn toggle(cx: &mut App, spam: bool) {
    let open = cx.default_global::<Open>();
    if spam {
        open.spam = !open.spam;
    } else {
        open.requests = !open.requests;
    }
    cx.refresh_windows();
}

/// Whether a conversation waits in Message requests (`isPendingRequest`):
/// a DM someone who isn't a friend started for you.
pub fn is_pending_request(s: &AppState, channel: &Channel) -> bool {
    let Channel::DirectMessage { request_for, .. } = channel else {
        return false;
    };
    let me = s.store.me.as_deref();
    request_for.is_some()
        && request_for.as_deref() == me
        && s.store
            .dm_partner(channel)
            .map(|u| u.relationship != RelationshipStatus::Friend)
            .unwrap_or(true)
}

/// Whether it is in the Spam folder (`isSpamConversation`).
pub fn is_spam_conversation(s: &AppState, channel: &Channel) -> bool {
    matches!(channel, Channel::DirectMessage { request_spam: true, .. }) && is_pending_request(s, channel)
}

/// The conversations in Message requests (not the spam ones), newest first
/// as the conversation list orders them.
pub fn message_requests(s: &AppState) -> Vec<String> {
    s.store
        .conversations()
        .into_iter()
        .filter(|c| is_pending_request(s, c) && !is_spam_conversation(s, c))
        .map(|c| c.id().to_owned())
        .collect()
}

/// The conversations in the Spam folder.
pub fn spam_conversations(s: &AppState) -> Vec<String> {
    s.store
        .channels
        .values()
        .filter(|c| is_spam_conversation(s, c))
        .map(|c| c.id().to_owned())
        .collect()
}

/// `MessageRequestsGroup`: the toggle (shield, words, count, caret), and
/// when open a line on what it is and the conversations.
pub fn message_requests_group(state: &Entity<AppState>, cx: &App, row: impl Fn(&str) -> AnyElement) -> Option<AnyElement> {
    let list = message_requests(state.read(cx));
    if list.is_empty() {
        return None;
    }
    let (open, _) = open_state(cx);
    let toggle_el = hrow()
        .id("message-requests-toggle")
        .w_full()
        .min_h(px(36.))
        .py(px(6.))
        .px(px(8.))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .bg(tok::bg_raised())
        .border_1()
        .border_color(tok::border_soft())
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_primary())
        .on_click(|_, _, cx| toggle(cx, false))
        .child(icon("shield-check", 16., tok::fg_primary()))
        .child(kit::start(
            div().flex_1().min_w_0().truncate().child(t("Message requests").into_owned()),
        ))
        .child(
            div()
                .flex_none()
                .min_w(px(20.))
                .px(px(6.))
                .rounded(px(999.))
                .bg(tok::accent())
                .text_size(px(12.))
                .line_height(px(20.))
                .text_center()
                .text_color(gpui::white())
                .child(list.len().to_string()),
        )
        .child(icon(if open { "caret-up" } else { "caret-down" }, 16., tok::fg_primary()));
    Some(
        v_flex()
            .gap(px(4.))
            .mb(px(8.))
            .mx(px(8.))
            .child(toggle_el)
            .when(open, |d| {
                d.child(kit::start(
                    div()
                        .mx(px(8.))
                        .mb(px(4.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(tok::fg_secondary())
                        .child(
                            t("Zrzur Shield keeps first messages from people who aren't your friends here until you accept them.")
                                .into_owned(),
                        ),
                ))
                .children(list.iter().map(|id| row(id)))
            })
            .into_any_element(),
    )
}

/// `SpamFolder`: under the conversations, closed until opened, no unread
/// mark.
pub fn spam_folder(state: &Entity<AppState>, cx: &App, row: impl Fn(&str) -> AnyElement) -> Option<AnyElement> {
    let list = spam_conversations(state.read(cx));
    if list.is_empty() {
        return None;
    }
    let (_, open) = open_state(cx);
    let count = if list.len() > 99 {
        "99+".to_owned()
    } else {
        list.len().to_string()
    };
    let toggle_el = hrow()
        .id(SharedString::from("spam-folder-toggle"))
        .mx(px(8.))
        .mt(px(8.))
        .min_h(px(40.))
        .px(px(8.))
        // `--gap-sm`
        .gap(px(4.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(tok::fg_secondary())
        .hover(|d| d.bg(tok::fg_5()))
        .on_click(|_, _, cx| toggle(cx, true))
        .child(icon("warning-octagon", 18., tok::fg_secondary()))
        .child(kit::start(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .child(t("Spam requests").into_owned()),
        ))
        .child(div().flex_none().text_size(px(12.)).child(count))
        .child(icon(if open { "caret-up" } else { "caret-down" }, 18., tok::fg_secondary()));
    Some(
        v_flex()
            .child(toggle_el)
            .when(open, |d| {
                d.child(kit::start(
                    div().mx(px(8.)).px(px(8.)).pb(px(4.)).text_size(px(12.)).line_height(px(17.)).text_color(tok::fg_secondary()).child(
                        t("Requests from accounts that look like mass senders. They don't notify you. Accept one to move it to your conversations.")
                            .into_owned(),
                    ),
                ))
                .children(list.iter().map(|id| row(id)))
            })
            .into_any_element(),
    )
}

/// Opens Saved notes: the conversation with yourself (made on first use).
pub fn open_saved_notes(state: &Entity<AppState>, cx: &mut App) {
    let existing = state
        .read(cx)
        .store
        .channels
        .values()
        .find(|c| matches!(c, Channel::SavedMessages { .. }))
        .map(|c| c.id().to_owned());
    state.update(cx, |s, cx| match existing {
        Some(id) => s.navigate(Route::Conversation(id), cx),
        None => {
            if let Some(me) = s.store.me.clone() {
                s.open_dm(&me, cx)
            }
        }
    });
}

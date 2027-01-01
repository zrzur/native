//! Smaller parts around messages and the message box, ported from the web
//! client (`components/app/interface/channels/text/` unless named):
//!
//! - `MessageSelectionBar.tsx`, `MessageSelectOverlay.tsx`,
//!   `messageSelection.ts`: moderators select messages to delete them
//!   ([`selection_bar`], [`select_overlay`], [`start_selection`])
//! - `DraftMessage.tsx` / `DraftMessages.tsx`: the buttons of a message that
//!   did not go out ([`draft_actions`]); the drafts themselves are drawn by
//!   the chat view
//! - `src/interface/channels/text/ComposerScheduling.tsx`: the clock and the
//!   muted bell in the message box ([`scheduled_mark`], [`silent_mark`])
//! - `EncryptionBar.tsx`: the bar above a locked encrypted chat
//!   ([`encryption_bar`]; layout only, the native app has no E2EE yet)
//! - `MessageRequestBanner.tsx`: Zrzur Shield above a message request
//!   ([`message_request_banner`])
//! - `ForwardedFrame.tsx`, `forwardOrigin.ts`: a forwarded copy
//!   ([`forwarded_frame`])
//! - `gameInvite/GameInviteCard.tsx`, `hiddenInvites.ts`: an invite to play
//!   ([`game_invite_card`])

use std::collections::{BTreeSet, HashSet};

use gpui::{
    AnyElement, App, ClipboardItem, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::panels::{self, Size, Variant, icon, row, z};
use super::{arg, tf};
use crate::state::{AppState, Route};
use crate::theme::Palette;

// --------------------------------------------------------------- selection

/// The most messages one bulk delete takes.
pub const BULK_DELETE_MAX: usize = 100;
/// The oldest message a bulk delete takes (7 days, a minute's margin).
const MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000 - 60 * 1000;

#[derive(Default, Clone)]
struct Selection {
    channel: String,
    ids: BTreeSet<String>,
    anchor: Option<String>,
    /// The last click hit the limit
    full: bool,
}

#[derive(Default)]
struct SelectionGlobal(Option<Selection>);
impl gpui::Global for SelectionGlobal {}

fn selection(cx: &App) -> Option<&Selection> {
    cx.try_global::<SelectionGlobal>()
        .and_then(|s| s.0.as_ref())
}

fn set_selection(sel: Option<Selection>, cx: &mut App) {
    cx.set_global(SelectionGlobal(sel));
    cx.refresh_windows();
}

/// "Select messages" (message menu, moderators): selection mode in
/// `channel`, with `first` selected.
pub fn start_selection(channel: &str, first: Option<&str>, cx: &mut App) {
    let mut sel = Selection {
        channel: channel.to_owned(),
        ..Default::default()
    };
    if let Some(id) = first {
        sel.ids.insert(id.to_owned());
        sel.anchor = Some(id.to_owned());
    }
    set_selection(Some(sel), cx);
}

pub fn is_selecting(channel: &str, cx: &App) -> bool {
    selection(cx).is_some_and(|s| s.channel == channel)
}

pub fn is_selected(channel: &str, id: &str, cx: &App) -> bool {
    selection(cx).is_some_and(|s| s.channel == channel && s.ids.contains(id))
}

/// Leaves selection mode (Escape, Cancel, leaving the channel).
pub fn cancel_selection(cx: &mut App) {
    set_selection(None, cx);
}

fn deletable(id: &str, now: i64) -> bool {
    now - crate::ui::time::ulid_ms(id) < MAX_AGE_MS
}

/// A click on a message: toggles it, Shift selects the range from the last
/// click (`clickMessage`). `ordered`: the channel's loaded ids, oldest first.
pub fn click_message(channel: &str, id: &str, shift: bool, ordered: &[String], cx: &mut App) {
    let Some(mut sel) = selection(cx).cloned().filter(|s| s.channel == channel) else {
        return;
    };
    sel.full = false;
    let from = sel
        .anchor
        .as_ref()
        .and_then(|a| ordered.iter().position(|x| x == a));
    let to = ordered.iter().position(|x| x == id);
    match (shift, from, to) {
        (true, Some(from), Some(to)) => {
            let (a, b) = if from < to { (from, to) } else { (to, from) };
            for x in &ordered[a..=b] {
                if sel.ids.contains(x) {
                    continue;
                }
                if sel.ids.len() >= BULK_DELETE_MAX {
                    sel.full = true;
                    break;
                }
                sel.ids.insert(x.clone());
            }
        }
        _ => {
            if !sel.ids.remove(id) {
                if sel.ids.len() >= BULK_DELETE_MAX {
                    sel.full = true;
                } else {
                    sel.ids.insert(id.to_owned());
                }
            }
        }
    }
    sel.anchor = Some(id.to_owned());
    set_selection(Some(sel), cx);
}

/// "Select all": the newest loaded messages young enough to delete, up to
/// the limit (`pickAll`).
pub fn select_all(channel: &str, ordered: &[String], cx: &mut App) {
    let now = chrono::Utc::now().timestamp_millis();
    let mut young: Vec<&String> = ordered.iter().filter(|id| deletable(id, now)).collect();
    young.sort_by(|a, b| b.cmp(a));
    let full = young.len() > BULK_DELETE_MAX;
    let ids = young.into_iter().take(BULK_DELETE_MAX).cloned().collect();
    set_selection(
        Some(Selection {
            channel: channel.to_owned(),
            ids,
            anchor: None,
            full,
        }),
        cx,
    );
}

fn loaded_ids(s: &AppState, channel: &str) -> Vec<String> {
    let mut ids: Vec<String> = s
        .store
        .messages
        .get(channel)
        .map(|l| l.by_id.keys().cloned().collect())
        .unwrap_or_default();
    ids.sort();
    ids
}

/// Deletes the selected messages (`POST /channels/{id}/messages/bulk`,
/// the web's `bulk_delete_messages` dialog sends the same); those too old
/// are left out by the server rule and said so.
pub fn delete_selected(state: &Entity<AppState>, cx: &mut App) {
    let Some(sel) = selection(cx).cloned() else {
        return;
    };
    let now = chrono::Utc::now().timestamp_millis();
    let ids: Vec<String> = sel
        .ids
        .iter()
        .filter(|id| deletable(id, now))
        .cloned()
        .collect();
    if ids.is_empty() {
        return;
    }
    let Some(api) = panels::api(state, cx) else {
        return;
    };
    let st = state.clone();
    let channel = sel.channel.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = panels::call(async move { api.bulk_delete(&channel, &ids).await }).await;
        let _ = cx.update(|cx| match result {
            Ok(()) => cancel_selection(cx),
            Err(e) => st.update(cx, |s, cx| s.show_error(e.text, cx)),
        });
    })
    .detach();
}

/// `MessageSelectionBar`: in place of the message box while selecting.
/// `None` when this channel is not in selection mode:
///
/// ```ignore
/// match crate::ui::message_extras::selection_bar(&self.state, &channel, cx) {
///     Some(bar) => column.child(bar),
///     None => column.child(composer),
/// }
/// ```
pub fn selection_bar(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let sel = selection(cx).filter(|s| s.channel == channel)?.clone();
    let count = sel.ids.len();
    let ch = channel.to_owned();
    let st = state.clone();
    let st2 = state.clone();
    let hint = if sel.full {
        zrzur_i18n::t_args(
            "Up to {BULK_DELETE_MAX} messages at a time.",
            &[(
                "BULK_DELETE_MAX",
                zrzur_i18n::Arg::from(BULK_DELETE_MAX as i64),
            )],
        )
    } else {
        t("Click messages to select them; Shift-click selects a range.").into_owned()
    };
    Some(
        row()
            .id("message-selection-bar")
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .mx(px(16.))
            .mb(px(12.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(z::border_subtle())
            .bg(z::bg_raised())
            .child(
                v_flex()
                    .gap(px(4.))
                    .min_w_0()
                    .child(
                        panels::start_text(div())
                            .text_size(px(16.))
                            .text_color(z::fg_primary())
                            .child(crate::ui::dir_text::says(tf(
                                "{0, plural, one {# selected} other {# selected}}",
                                &[zrzur_i18n::Arg::from(count as i64)],
                            ))),
                    )
                    .child(
                        panels::start_text(div())
                            .text_size(px(12.))
                            .text_color(z::fg_muted())
                            .child(hint),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(panels::button(
                        "select-all-messages",
                        Variant::Text,
                        Size::Md,
                        false,
                        t("Select all").into_owned(),
                        {
                            let ch = ch.clone();
                            let st = st.clone();
                            move |_, _, cx| {
                                let ids = loaded_ids(st.read(cx), &ch);
                                select_all(&ch, &ids, cx);
                            }
                        },
                    ))
                    .child(panels::button(
                        "select-cancel",
                        Variant::Text,
                        Size::Md,
                        false,
                        t("Cancel").into_owned(),
                        |_, _, cx| cancel_selection(cx),
                    ))
                    .child(panels::button(
                        "select-delete",
                        Variant::Error,
                        Size::Md,
                        count == 0,
                        t("Delete").into_owned(),
                        move |_, _, cx| delete_selected(&st2, cx),
                    )),
            )
            .into_any_element(),
    )
}

/// `MessageSelectOverlay`: over a message row while selecting, the whole
/// row is one checkbox. Put it last inside the row's `relative()` box:
///
/// ```ignore
/// .children(crate::ui::message_extras::select_overlay(&self.state, &channel, &message.id, cx))
/// ```
pub fn select_overlay(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    cx: &App,
) -> Option<AnyElement> {
    if !is_selecting(channel, cx) {
        return None;
    }
    let selected = is_selected(channel, message, cx);
    let (ch, id, st) = (channel.to_owned(), message.to_owned(), state.clone());
    let rtl = panels::rtl();
    Some(
        div()
            .id(SharedString::from(format!("select-{message}")))
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .when(rtl, |d| d.justify_end().pr(px(20.)))
            .when(!rtl, |d| d.justify_start().pl(px(20.)))
            .pt(px(4.))
            .cursor_pointer()
            .when(selected, |d| d.bg(z::accent_muted()))
            .when(!selected, |d| d.hover(|s| s.bg(z::message_hover())))
            .on_click(move |ev, _, cx| {
                cx.stop_propagation();
                let ordered = loaded_ids(st.read(cx), &ch);
                click_message(&ch, &id, ev.modifiers().shift, &ordered, cx);
            })
            .child(
                div()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_2()
                    .border_color(if selected {
                        z::accent()
                    } else {
                        z::border_strong()
                    })
                    .bg(if selected {
                        z::accent()
                    } else {
                        z::bg_raised()
                    })
                    .when(selected, |d| d.child(icon("check", 16., gpui::white()))),
            )
            .into_any_element(),
    )
}

// ------------------------------------------------------------------ drafts

/// What did not go out, as the draft keeps it.
pub enum DraftState {
    Sending,
    Failed { error: Option<String> },
    Unsent,
}

/// Refusals a second try can't change: the text is offered to copy instead.
const REFUSED: [&str; 3] = ["BlockedLink", "AutoModBlocked", "MediaBlocked"];

/// `DraftMessage`'s buttons under a message that did not go out: Retry
/// sending (or Copy text when the server refused the words) and Delete
/// message. `None` while it is still sending.
pub fn draft_actions(
    state: &Entity<AppState>,
    nonce: &str,
    content: &str,
    draft: DraftState,
) -> Option<AnyElement> {
    let refused = match &draft {
        DraftState::Sending => return None,
        DraftState::Failed { error } => error.as_deref().is_some_and(|e| REFUSED.contains(&e)),
        DraftState::Unsent => false,
    };
    let (st1, st2, n1, n2) = (
        state.clone(),
        state.clone(),
        nonce.to_owned(),
        nonce.to_owned(),
    );
    let text = content.to_owned();
    let label = |glyph: &'static str, words: &str| {
        row()
            .items_center()
            .gap(px(6.))
            .child(icon(glyph, 15., z::fg_primary()))
            .child(t(words).into_owned())
    };
    let first: Option<AnyElement> = if refused {
        (!text.is_empty()).then(|| {
            panels::button(
                SharedString::from(format!("draft-copy-{nonce}")),
                Variant::Tonal,
                Size::Xs,
                false,
                label("copy", "Copy text"),
                move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
            )
            .into_any_element()
        })
    } else {
        Some(
            panels::button(
                SharedString::from(format!("draft-retry-{nonce}")),
                Variant::Tonal,
                Size::Xs,
                false,
                label("arrow-clockwise", "Retry sending"),
                move |_, _, cx| st1.update(cx, |s, cx| s.retry(&n1, cx)),
            )
            .into_any_element(),
        )
    };
    Some(
        row()
            .flex_wrap()
            .gap(px(8.))
            .mt(px(4.))
            .children(first)
            .child(panels::button(
                SharedString::from(format!("draft-delete-{nonce}")),
                Variant::Text,
                Size::Xs,
                false,
                row()
                    .items_center()
                    .gap(px(6.))
                    .text_color(z::danger())
                    .child(icon("trash", 15., z::danger()))
                    .child(t("Delete message").into_owned()),
                move |_, _, cx| st2.update(cx, |s, cx| s.discard(&n2, cx)),
            ))
            .into_any_element(),
    )
}

// --------------------------------------------------------- composer marks

/// `ScheduledMark`: a clock in the message box with the number of this
/// channel's scheduled messages, red when one could not be sent.
/// `on_open` opens the list (the scheduled-messages dialog).
pub fn scheduled_mark(
    count: usize,
    failed: usize,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    if count == 0 {
        return None;
    }
    let label = if failed > 0 {
        tf(
            "{0, plural, one {# scheduled message could not be sent} other {# scheduled messages could not be sent}}",
            &[zrzur_i18n::Arg::from(failed as i64)],
        )
    } else {
        tf(
            "{0, plural, one {# scheduled message} other {# scheduled messages}}",
            &[zrzur_i18n::Arg::from(count as i64)],
        )
    };
    let tip = format!("{label}. {}", t("View scheduled messages"));
    let colour = if failed > 0 {
        z::danger()
    } else {
        z::icon_muted()
    };
    Some(
        div()
            .id("composer-scheduled")
            .relative()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(z::bg_raised()))
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            .on_click(move |_, window, cx| on_open(window, cx))
            .child(icon("clock", 20., colour))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .right(px(0.))
                    .min_w(px(14.))
                    .h(px(14.))
                    .px(px(3.))
                    .rounded_full()
                    .bg(if failed > 0 {
                        z::danger_strong()
                    } else {
                        z::accent()
                    })
                    .text_color(gpui::white())
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .justify_center()
                    .child(count.to_string()),
            )
            .into_any_element(),
    )
}

/// Whether the text makes the message go out silently (`@silent`).
pub fn typed_silent(text: &str) -> bool {
    let lower = text.get(..7).map(str::to_ascii_lowercase);
    lower.as_deref() == Some("@silent") && text[7..].chars().next().is_none_or(char::is_whitespace)
}

/// `SilentMark`: a muted bell in the message box while the next message
/// goes out silently; pressing it turns "Send silently" off (`on_off`).
pub fn silent_mark(
    silent: bool,
    text: &str,
    on_off: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    if !silent && !typed_silent(text) {
        return None;
    }
    let tip = t("Sent silently: no one is notified").into_owned();
    Some(
        div()
            .id("composer-silent")
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(z::bg_raised()))
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            .on_click(move |_, window, cx| on_off(window, cx))
            .child(icon("bell-slash", 20., z::icon_muted()))
            .into_any_element(),
    )
}

// -------------------------------------------------------------- encryption

/// What the native app knows of a chat's encryption on this device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum E2eeBar {
    /// Encrypted, this device is locked (or unlocking)
    Locked { unlocking: bool },
    /// Encryption is unlocked in another window
    Elsewhere,
}

/// `EncryptionBar`: above the message box of an encrypted DM or group
/// while this device cannot read or write it. The native app has no
/// end-to-end encryption yet: the caller passes the state once it does.
pub fn encryption_bar(
    bar: E2eeBar,
    on_unlock: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let words = match bar {
        E2eeBar::Locked { .. } => t(
            "This chat is end-to-end encrypted. Unlock encryption on this device to read and write here.",
        ),
        E2eeBar::Elsewhere => {
            t("Encryption is unlocked in another tab. Use that tab for encrypted chats.")
        }
    };
    row()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .mx(px(16.))
        .mb(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(crate::ui::kit::shape::field()))
        .bg(z::bg_input())
        .text_size(px(14.))
        .text_color(z::fg_primary())
        .child(icon("lock-simple", 14., z::fg_secondary()))
        .child(
            panels::start_text(div())
                .flex_1()
                .min_w(px(160.))
                .child(words.into_owned()),
        )
        .when_some(
            match bar {
                E2eeBar::Locked { unlocking } => Some(unlocking),
                E2eeBar::Elsewhere => None,
            },
            |d, unlocking| {
                d.child(panels::button(
                    "e2ee-unlock",
                    Variant::Tonal,
                    Size::Sm,
                    unlocking,
                    t("Unlock").into_owned(),
                    move |_, window, cx| on_unlock(window, cx),
                ))
            },
        )
        .into_any_element()
}

// --------------------------------------------------------- message request

/// Where Zrzur Shield's safety tips are (the Community Guidelines).
pub const SAFETY_TIPS_URL: &str = "https://zrzur.com/legal/community-guidelines";

/// `MessageRequestBar`: Zrzur Shield above the message box of a DM that
/// someone who isn't a friend started. Accept, Block, Report, Ignore; for
/// readers under 18 a warning and the safety tips. `None` when the DM is
/// not a request (the caller knows: `minor` comes from the age lane).
pub fn message_request_banner(
    state: &Entity<AppState>,
    channel: &str,
    minor: bool,
    cx: &App,
) -> Option<AnyElement> {
    let s = state.read(cx);
    let Some(dm @ v0::Channel::DirectMessage { recipients, .. }) = s.store.channels.get(channel)
    else {
        return None;
    };
    // only for a real request (web `isPendingRequest`): sent to me by someone
    // who is not my friend; never between friends (Maher 2026-12-15). The
    // under-18 warning also only for someone who is not a friend.
    let friends = s
        .store
        .dm_partner(dm)
        .is_some_and(|u| u.relationship == v0::RelationshipStatus::Friend);
    if friends || (!minor && !crate::ui::requests::is_pending_request(s, dm)) {
        return None;
    }
    let me = s.store.me().map(|u| u.id.clone())?;
    let other = recipients.iter().find(|r| **r != me)?.clone();
    let name = crate::ui::people::name_in(&s.store, &other, None);
    let (ch, st) = (channel.to_owned(), state.clone());
    let (title, body) = if minor {
        (
            t("Zrzur Shield: you haven't talked with this person before").into_owned(),
            t("Be careful with links and never share personal information or photos.").into_owned(),
        )
    } else {
        (
            t("Zrzur Shield: message request").into_owned(),
            tf(
                "You and {0} aren't friends. Accept to move this conversation to your direct messages.",
                &[arg(format!("\u{2068}{name}\u{2069}"))],
            ),
        )
    };
    let action =
        |id: &'static str, words: &str, primary: bool, f: Box<dyn Fn(&mut Window, &mut App)>| {
            div()
                .id(id)
                .h(px(32.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .when(primary, crate::ui::kit::button::filled_look)
                .when(!primary, |d| {
                    d.bg(z::bg_input())
                        .text_color(z::fg_primary())
                        .hover(|s| s.bg(z::slate2()))
                })
                .on_click(move |_, window, cx| f(window, cx))
                .child(t(words).into_owned())
        };
    // accepts the conversation itself (web `acceptRequest`), not a friend
    // request: between friends that answered "Already friends" and the box
    // stayed (Maher 2026-12-15)
    let accept = {
        let (st, ch) = (st.clone(), ch.clone());
        Box::new(move |_: &mut Window, cx: &mut App| {
            let Some(api) = panels::api(&st, cx) else {
                return;
            };
            let (st, ch) = (st.clone(), ch.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                let c = ch.clone();
                let result = panels::call(async move { api.accept_request(&c).await }).await;
                let _ = cx.update(|cx| match result {
                    Ok(()) => st.update(cx, |s, cx| {
                        if let Some(v0::Channel::DirectMessage {
                            request_for,
                            request_spam,
                            ..
                        }) = s.store.channels.get_mut(&ch)
                        {
                            *request_for = None;
                            *request_spam = false;
                        }
                        cx.notify();
                    }),
                    Err(e) => st.update(cx, |s, cx| s.show_error(e.text, cx)),
                });
            })
            .detach();
        })
    };
    let block = {
        let (st, other) = (st.clone(), other.clone());
        Box::new(move |_: &mut Window, cx: &mut App| {
            st.update(cx, |s, cx| {
                s.relation(crate::state::Relation::Block, &other, cx)
            })
        })
    };
    let report = {
        let (st, other) = (st.clone(), other.clone());
        Box::new(move |window: &mut Window, cx: &mut App| {
            crate::ui::menus::hooks::open(
                crate::ui::menus::hooks::Dialog::ReportContent {
                    kind: "User",
                    id: other.clone(),
                    message: None,
                    label: None,
                },
                window,
                cx,
                &st,
            )
        })
    };
    let ignore = {
        let (st, ch) = (st.clone(), ch.clone());
        Box::new(move |_: &mut Window, cx: &mut App| {
            let Some(api) = panels::api(&st, cx) else {
                return;
            };
            let (st, ch) = (st.clone(), ch.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                let c = ch.clone();
                let result = panels::call(async move { api.delete_channel(&c, false).await }).await;
                let _ = cx.update(|cx| match result {
                    Ok(()) => st.update(cx, |s, cx| s.navigate(Route::Friends, cx)),
                    Err(e) => st.update(cx, |s, cx| s.show_error(e.text, cx)),
                });
            })
            .detach();
        })
    };
    Some(
        v_flex()
            .id("message-request")
            .gap(px(14.))
            .mx(px(16.))
            // in the message box's place: same bottom margin as the box
            .mb(px(16.))
            .px(px(20.))
            .py(px(16.))
            .rounded(px(z::BOX_RADIUS))
            .border_1()
            .border_color(z::box_border())
            .bg(z::box_bg())
            .child(
                row()
                    .items_center()
                    .gap(px(12.))
                    // `Mark`: the bare shield in the accent, no tile (web
                    // MessageRequestBanner.tsx; Maher 2026-12-15: no icon tiles)
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("shield-check", 24., z::accent())),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                panels::start_text(div())
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(z::fg_primary())
                                    .child(title),
                            )
                            .child(
                                panels::start_text(div())
                                    .text_size(px(14.))
                                    .text_color(z::fg_secondary())
                                    // (lane sweep) a name in an Arabic sentence: laid out right to left
                                    .child(crate::ui::dir_text::says(body)),
                            ),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(action("request-accept", "Accept", true, accept))
                    .child(action("request-block", "Block", false, block))
                    .child(action("request-report", "Report", false, report))
                    .child(action("request-ignore", "Ignore", false, ignore))
                    .when(minor, |d| {
                        d.child(
                            div()
                                .id("request-tips")
                                .text_size(px(14.))
                                .text_color(z::link())
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                // our own page: no link warning needed
                                .on_click(|_, _, cx| cx.open_url(SAFETY_TIPS_URL))
                                .child(t("Safety tips").into_owned()),
                        )
                    }),
            )
            .into_any_element(),
    )
}

// -------------------------------------------------------------- forwarded

/// `ForwardedFrame`: a forwarded copy. The forwarder's note (`note`, drawn
/// by the caller with markdown) goes above; the copied text, files and
/// embeds (`content`) inside a frame marked "Forwarded", with a link back
/// to the original when this reader can open its channel.
pub fn forwarded_frame(
    state: &Entity<AppState>,
    origin: &v0::MessageForward,
    note: Option<AnyElement>,
    content: AnyElement,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let ms = origin.sent_at.to_unix_timestamp_ms();
    let sent = crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::ShortDateTime);
    let sent = format!("\u{2068}{sent}\u{2069}");
    // `originLink`: only channels this app knows (it only knows those it can see)
    let link = origin
        .channel
        .as_ref()
        .and_then(|c| match s.store.channels.get(c) {
            Some(v0::Channel::TextChannel { name, server, .. }) => {
                let place = match s.store.servers.get(server) {
                    Some(sv) => format!("#{name} · {}", sv.name),
                    None => format!("#{name}"),
                };
                Some((
                    Route::Channel {
                        server: server.clone(),
                        channel: c.clone(),
                    },
                    place,
                ))
            }
            _ => None,
        });
    let footer: AnyElement = match link {
        Some((route, place)) => {
            let st = state.clone();
            div()
                .id(SharedString::from(format!(
                    "forwarded-origin-{}",
                    origin.message
                )))
                .text_color(z::link())
                .cursor_pointer()
                .truncate()
                .hover(|s| s.underline())
                // (lane routes) to the original message, with the highlight (ui/jump.rs)
                .on_click({
                    let ch = match &route {
                        Route::Channel { channel, .. } | Route::Conversation(channel) => {
                            channel.clone()
                        }
                        _ => String::new(),
                    };
                    let id = origin.message.clone();
                    move |_, _, cx| crate::ui::jump::jump_to(&st, &ch, &id, cx)
                })
                .child(crate::ui::dir_text::says_line(tf(
                    "From {0} · {1}",
                    &[arg(format!("\u{2068}{place}\u{2069}")), arg(sent.clone())],
                )))
                .into_any_element()
        }
        None => div()
            .truncate()
            .child(crate::ui::dir_text::says_line(tf("Sent {0}", &[arg(sent)])))
            .into_any_element(),
    };
    let rtl = panels::rtl();
    v_flex()
        .min_w_0()
        .children(note.map(|n| div().mb(px(4.)).child(n)))
        .child(
            v_flex()
                .gap(px(4.))
                .min_w_0()
                .py(px(4.))
                .when(rtl, |d| d.pr(px(12.)).border_r_4())
                .when(!rtl, |d| d.pl(px(12.)).border_l_4())
                .border_color(z::border_strong())
                .child(
                    row()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(z::fg_muted())
                        .child(icon("arrow-bend-up-right", 16., z::icon_muted()))
                        .child(t("Forwarded").into_owned()),
                )
                .child(content)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(z::fg_muted())
                        .min_w_0()
                        .child(footer),
                ),
        )
        .into_any_element()
}

// ------------------------------------------------------------ game invite

#[derive(Default)]
struct HiddenInvites(HashSet<String>);
impl gpui::Global for HiddenInvites {}

#[derive(Clone)]
enum JoinState {
    Busy,
    Voice,
    Unavailable,
    Gone,
    Failed,
}

#[derive(Default)]
struct InviteJoins(std::collections::HashMap<String, JoinState>);
impl gpui::Global for InviteJoins {}

fn set_join(id: &str, s: JoinState, cx: &mut App) {
    if !cx.has_global::<InviteJoins>() {
        cx.set_global(InviteJoins::default());
    }
    cx.global_mut::<InviteJoins>().0.insert(id.to_owned(), s);
    cx.refresh_windows();
}

/// `GameInviteCard`: an invite to play in the message list. Join asks the
/// server where it leads (`POST /game-invites/{id}/join`); the native app
/// has no game bridge yet, so it meets in voice when there is a channel.
/// "Not now" hides the card for this session.
pub fn game_invite_card(
    state: &Entity<AppState>,
    message: &v0::Message,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let invite = message.game_invite.as_ref()?;
    if cx
        .try_global::<HiddenInvites>()
        .is_some_and(|h| h.0.contains(&invite.id))
    {
        return None;
    }
    let s = state.read(cx);
    let own = s.store.me().is_some_and(|u| u.id == message.author);
    let now = chrono::Utc::now().timestamp_millis();
    let end = invite.expires_at.to_unix_timestamp_ms();
    let join = cx
        .try_global::<InviteJoins>()
        .and_then(|j| j.0.get(&invite.id).cloned());
    let expired = end <= now || matches!(join, Some(JoinState::Gone));
    let minutes = ((end - now).max(0) + 59_999) / 60_000;
    let server = match s.store.channels.get(&message.channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let author = crate::ui::people::name_in(&s.store, &message.author, server.as_deref());
    let game = invite.game.name.clone();
    let art = invite
        .game
        .large_image
        .as_deref()
        .filter(|u| u.starts_with("https://"))
        // (privacy lane) set by another person's client: only through the proxy
        .and_then(|u| crate::ui::avatar::proxy_file(s, u));
    let id = invite.id.clone();
    let voice = invite.voice_channel.clone();
    let caption = if own {
        t("You invited people to play").into_owned()
    } else {
        tf("{0} invites you to play", &[arg(author)])
    };
    let time = if expired {
        t("This invite has expired.").into_owned()
    } else {
        tf(
            "{0, plural, one {Valid for # more minute} other {Valid for # more minutes}}",
            &[zrzur_i18n::Arg::from(minutes.max(1))],
        )
    };
    let result = match &join {
        Some(JoinState::Failed) => Some(t("That didn't work. Try again.").into_owned()),
        Some(JoinState::Voice) => {
            Some(t("Meet in voice, then join through the game's friends list.").into_owned())
        }
        Some(JoinState::Unavailable) => Some(t("That didn't work. Try again.").into_owned()),
        _ => None,
    };
    let busy = matches!(join, Some(JoinState::Busy));
    let st = state.clone();
    Some(
        v_flex()
            .id(SharedString::from(format!("game-invite-{id}")))
            .mt(px(6.))
            .max_w(px(432.))
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(z::BOX_RADIUS))
            .border_1()
            .border_color(z::box_border())
            .bg(z::box_bg())
            .when(expired, |d| d.opacity(0.7))
            .child(
                row()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(56.))
                            .rounded(px(10.))
                            .overflow_hidden()
                            .bg(z::bg_raised())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(match art {
                                Some(url) => gpui::img(url)
                                    .size_full()
                                    .rounded(px(10.))
                                    .into_any_element(),
                                None => div()
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(z::fg_secondary())
                                    .child(
                                        game.chars()
                                            .next()
                                            .map(|c| c.to_uppercase().to_string())
                                            .unwrap_or_default(),
                                    )
                                    .into_any_element(),
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                panels::start_text(div())
                                    .text_size(px(12.))
                                    .text_color(z::fg_muted())
                                    .child(caption),
                            )
                            .child(
                                panels::start_text(div())
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .truncate()
                                    .child(game.clone()),
                            )
                            .when_some(invite.party.as_ref(), |d, party| {
                                d.child(
                                    panels::start_text(div())
                                        .text_size(px(13.))
                                        .text_color(z::fg_secondary())
                                        .child(crate::ui::dir_text::says_line(tf(
                                            "{0} of {1} in the group",
                                            &[
                                                zrzur_i18n::Arg::from(party.size as i64),
                                                zrzur_i18n::Arg::from(party.max as i64),
                                            ],
                                        ))),
                                )
                            })
                            .child(
                                panels::start_text(div())
                                    .text_size(px(12.))
                                    .text_color(z::fg_muted())
                                    .child(time),
                            ),
                    ),
            )
            .when(!own && !expired, |d| {
                let (id1, id2) = (id.clone(), id.clone());
                d.child(
                    row()
                        .gap(px(8.))
                        .child(panels::button(
                            SharedString::from(format!("game-invite-join-{id}")),
                            Variant::Filled,
                            Size::Md,
                            busy,
                            t("Join").into_owned(),
                            move |_, _, cx| join_invite(&st, &id1, voice.clone(), cx),
                        ))
                        .child(panels::button(
                            SharedString::from(format!("game-invite-hide-{id}")),
                            Variant::Tonal,
                            Size::Md,
                            false,
                            t("Not now").into_owned(),
                            move |_, _, cx| {
                                if !cx.has_global::<HiddenInvites>() {
                                    cx.set_global(HiddenInvites::default());
                                }
                                cx.global_mut::<HiddenInvites>().0.insert(id2.clone());
                                cx.refresh_windows();
                            },
                        )),
                )
            })
            .when_some(result, |d, r| {
                d.child(
                    panels::start_text(div())
                        .text_size(px(13.))
                        .text_color(z::fg_secondary())
                        .child(r),
                )
            })
            .into_any_element(),
    )
}

fn join_invite(state: &Entity<AppState>, id: &str, voice: Option<String>, cx: &mut App) {
    let Some(api) = panels::api(state, cx) else {
        return;
    };
    set_join(id, JoinState::Busy, cx);
    let (st, id) = (state.clone(), id.to_owned());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let invite = id.clone();
        let result = panels::call(async move { api.join_game_invite(&invite).await }).await;
        let _ = cx.update(|cx| {
            let next = match result {
                Ok(join) => {
                    let channel = join
                        .get("voice_channel")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                        .or(voice);
                    match channel {
                        Some(c) => {
                            let server = match st.read(cx).store.channels.get(&c) {
                                Some(v0::Channel::TextChannel { server, .. }) => {
                                    Some(server.clone())
                                }
                                _ => None,
                            };
                            let route = match server {
                                Some(server) => Route::Channel { server, channel: c },
                                None => Route::Conversation(c),
                            };
                            st.update(cx, |s, cx| s.navigate(route, cx));
                            JoinState::Voice
                        }
                        None => JoinState::Unavailable,
                    }
                }
                Err(e) if e.status == Some(404) => JoinState::Gone,
                Err(_) => JoinState::Failed,
            };
            set_join(&id, next, cx);
        });
    })
    .detach();
}

// --------------------------------------------------------------------- dev

/// Every part with sample states, for `panel-preview extras`.
pub fn dev_preview(state: &Entity<AppState>, channel: &str, p: &Palette, cx: &App) -> AnyElement {
    let label = |s: &str| {
        div()
            .text_size(px(12.))
            .text_color(z::fg_muted())
            .child(s.to_owned())
    };
    let mut col = v_flex()
        .id("extras-preview")
        .size_full()
        .overflow_y_scroll()
        .gap(px(12.))
        .p(px(16.))
        .bg(z::bg_chat());
    col = col.child(label("MessageSelectionBar"));
    col = col.children(selection_bar(state, channel, cx));
    col = col
        .child(label("DraftMessage actions"))
        .children(draft_actions(
            state,
            "preview",
            "hello",
            DraftState::Failed {
                error: Some("InternalError".into()),
            },
        ));
    col = col.children(draft_actions(
        state,
        "preview2",
        "bad link",
        DraftState::Failed {
            error: Some("BlockedLink".into()),
        },
    ));
    col = col.child(label("ScheduledMark / SilentMark")).child(
        row()
            .gap(px(8.))
            .children(scheduled_mark(3, 0, |_, _| {}))
            .children(scheduled_mark(2, 1, |_, _| {}))
            .children(silent_mark(true, "", |_, _| {})),
    );
    col = col
        .child(label("EncryptionBar"))
        .child(encryption_bar(
            E2eeBar::Locked { unlocking: false },
            |_, _| {},
        ))
        .child(encryption_bar(E2eeBar::Elsewhere, |_, _| {}));
    col = col.child(label("MessageRequestBanner"));
    let dm = state
        .read(cx)
        .store
        .channels
        .values()
        .find_map(|c| match c {
            v0::Channel::DirectMessage { id, .. } => Some(id.clone()),
            _ => None,
        });
    if let Some(dm) = dm {
        col = col
            .children(message_request_banner(state, &dm, false, cx))
            .children(message_request_banner(state, &dm, true, cx));
    }
    col = col.child(label("ForwardedFrame"));
    if let Ok(origin) = serde_json::from_value::<v0::MessageForward>(serde_json::json!({
        "channel": channel, "message": "01J00000000000000000000000", "sent_at": "2026-12-01T10:00:00Z", "note": null
    })) {
        col = col.child(div().pl(px(60.)).child(forwarded_frame(
            state,
            &origin,
            None,
            div().text_color(p.fg_primary).child("…").into_any_element(),
            cx,
        )));
    }
    col.into_any_element()
}

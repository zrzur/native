//! A server voice channel (the web's `channels/voice/VoiceChannel.tsx`):
//! the call, and the room's chat beside it (`VoiceRoomChat.tsx`, open
//! unless closed, remembered for the run). Not in the call: the lobby with
//! the room, who is in it, and Join (with the microphone on or off) on the
//! bottom edge, or why joining is not possible. Viewing a channel never
//! changes the active call; joining needs an explicit action.
//!
//! Also the small list of people under a voice channel in the sidebar.
//!
//! Who is in a call comes from the server's voice states (`store.voice`)
//! for everyone; in your own call the voice server's live list, mute and
//! speaking take over.

use std::cell::Cell;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, relative,
};
use gpui_component::{h_flex, v_flex};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::avatar::{avatar, user_avatar};
use super::voice::{icon, room, tok};
use super::{arg, colors, tf};
use crate::state::AppState;
use crate::theme::sizes;
use crate::voice::{self, Phase};

thread_local! {
    /// The room's chat beside the call (`LAYOUT_SECTIONS.VOICE_ROOM_CHAT`)
    static CHAT_OPEN: Cell<bool> = const { Cell::new(true) };
}

/// Someone shown in a call
struct Shown {
    id: String,
    muted: bool,
    deafened: bool,
    speaking: bool,
}

/// The people in the call of `channel`: from your call if you are in it,
/// else from the server's voice states.
fn people(state: &Entity<AppState>, channel: &str, cx: &App) -> (Vec<Shown>, bool) {
    let s = state.read(cx);
    let server_list = s.store.voice.get(channel);
    let from_server = |id: &str| server_list.and_then(|l| l.iter().find(|v| v.id == id));
    if let Some(v) = voice::get(cx) {
        let vs = v.read(cx);
        // (fixU) a Disconnected call shows the server's list, not yours
        if vs.in_call(channel) && matches!(vs.phase, Phase::Connected | Phase::Reconnecting) {
            let me = vs.me.clone().unwrap_or_default();
            let mut list = vec![Shown {
                id: me.clone(),
                muted: vs.muted() || vs.deafened() || !vs.can_speak,
                deafened: vs.deafened(),
                speaking: vs.is_speaking(&me),
            }];
            for p in &vs.people {
                list.push(Shown {
                    id: p.id.clone(),
                    muted: p.muted,
                    deafened: from_server(&p.id).is_some_and(|v| !v.is_receiving),
                    speaking: vs.is_speaking(&p.id),
                });
            }
            return (list, true);
        }
    }
    let list = server_list
        .map(|l| {
            l.iter()
                .map(|v: &v0::UserVoiceState| Shown {
                    id: v.id.clone(),
                    muted: !v.is_publishing,
                    deafened: !v.is_receiving,
                    speaking: false,
                })
                .collect()
        })
        .unwrap_or_default();
    (list, false)
}

fn server_of(state: &AppState, channel: &str) -> Option<String> {
    match state.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// Is the room's chat open beside the call?
pub fn chat_open() -> bool {
    CHAT_OPEN.with(|c| c.get())
}

fn toggle_chat(cx: &mut App) {
    CHAT_OPEN.with(|c| c.set(!c.get()));
    cx.refresh_windows();
}

/// The room's header (the web's `ChannelHeader` on the call: no band, no
/// line): the speaker, the name, and the room chat button
/// where there is a place for that chat (`roomy`)
fn header(
    state: &Entity<AppState>,
    channel: &str,
    name: &str,
    roomy: bool,
    runs: Option<AnyElement>,
    tools: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let open = chat_open();
    let s = state.read(cx);
    let (now, may) = (
        s.store.voice_status.get(channel).cloned(),
        may_set_status(s, channel),
    );
    // the room's status after its name, as a channel's topic; a click changes it
    // (what runs in the room needs the place: then only a status somebody set)
    let status = (now.is_some() || may && runs.is_none()).then(|| {
        let (st, ch) = (state.clone(), channel.to_owned());
        let text = now
            .clone()
            .unwrap_or_else(|| t("Set room status").into_owned());
        div()
            .id("vc-room-status")
            .min_w_0()
            .truncate()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(8.))
            .text_size(px(14.))
            .font_weight(FontWeight::NORMAL)
            .text_color(if now.is_some() {
                tok::fg_secondary()
            } else {
                tok::fg_muted()
            })
            .child(crate::ui::dir_text::auto_one(&text))
            .when_some(now, |d, now| {
                d.tooltip(crate::ui::kit::tooltip::tooltip(now))
            })
            .when(may, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(tok::nav_hover()))
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::manage::open_voice_status(window, cx, &st, &ch);
                    })
            })
    });
    crate::ui::kit::hrow()
        .h(px(sizes::HEADER))
        .flex_none()
        .px(px(16.))
        .gap(px(8.))
        .text_color(tok::fg_primary())
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon("speaker-high", 22., tok::icon_muted())) // (lane icons) ChannelHeader.tsx HeaderIcon: 22
        .child(
            div()
                .flex_none()
                .max_w(relative(0.5))
                .truncate()
                .child(name.to_owned()),
        )
        .child(
            crate::ui::kit::hrow()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .children(runs)
                .children(status),
        )
        .children(tools)
        .children(roomy.then(|| {
            div()
                .id("vc-room-chat")
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .when(open, |d| d.bg(tok::nav_selected()))
                .child(icon(
                    "chat-circle",
                    20.,
                    if open {
                        tok::fg_primary()
                    } else {
                        tok::icon_neutral()
                    },
                ))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Room chat").into_owned(),
                ))
                .on_click(|_, _, cx| toggle_chat(cx))
        }))
        .into_any_element()
}

/// The chat of a voice room (`rooms/roomChat.ts`): the room's own messages,
/// or the text channel of the same server the room is linked to
/// (`voice.chat`). A link the reader cannot follow (gone, not loaded, not a
/// plain text channel of the server) falls back to the room's own
/// messages, and the panel says so. Returns (channel, linked, fallback).
pub fn room_chat_of(state: &AppState, room: &str) -> (String, bool, bool) {
    let (server, link) = match state.store.channels.get(room) {
        Some(v0::Channel::TextChannel {
            server,
            voice: Some(info),
            ..
        }) => (server.clone(), info.chat.clone().filter(|c| !c.is_empty())),
        _ => return (room.to_owned(), false, false),
    };
    let Some(id) = link else {
        return (room.to_owned(), false, false);
    };
    let candidate = match state.store.channels.get(&id) {
        Some(v0::Channel::TextChannel {
            server: s, voice, ..
        }) => *s == server && voice.is_none() && id != room,
        _ => false,
    };
    if candidate
        && super::menus::perm::channel(state, &id, zrzur_core::permissions::Permission::ViewChannel)
    {
        (id, true, false)
    } else {
        (room.to_owned(), false, true)
    }
}

/// The room's chat beside the call (`VoiceRoomChat`): a card of its own,
/// its top bar level with the room's header, then the chat the shell gives
fn room_chat(
    state: &Entity<AppState>,
    room: &str,
    chat: AnyElement,
    p: &crate::theme::Palette,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let (id, linked, fallback) = room_chat_of(s, room);
    let name = match s.store.channels.get(&id) {
        Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
        _ => String::new(),
    };
    let server = match s.store.channels.get(&id) {
        Some(v0::Channel::TextChannel { server, .. }) => server.clone(),
        _ => String::new(),
    };
    let (st, target) = (state.clone(), id.clone());
    v_flex()
        .flex_none()
        .w(px(380.))
        .min_h_0()
        .h_full()
        .bg(p.bg_chat)
        .when(!crate::ui::is_rtl(), |d| d.rounded_l(px(16.)))
        .when(crate::ui::is_rtl(), |d| d.rounded_r(px(16.)))
        .overflow_hidden()
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .h(px(sizes::HEADER))
                .pl(px(16.))
                .pr(px(8.))
                .when(crate::ui::is_rtl(), |d| d.pl(px(8.)).pr(px(16.)))
                .gap(px(10.))
                .border_b_1()
                .border_color(tok::border_subtle())
                .text_color(tok::fg_primary())
                .child(icon(if linked { "hash" } else { "chat-circle" }, 20., tok::fg_muted()))
                .child(div().flex_1().min_w_0().truncate().when(crate::ui::is_rtl(), |d| d.text_right()).text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(name))
                .when(linked, |h| {
                    h.child(
                        div()
                            .id("vc-room-chat-open")
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .child(icon("arrow-square-out", 18., tok::fg_secondary()))
                            .tooltip(crate::ui::kit::tooltip::tooltip(t("Open the channel").into_owned()))
                            .on_click(move |_, _, cx| {
                                let route = crate::state::Route::Channel { server: server.clone(), channel: target.clone() };
                                st.update(cx, |s, cx| s.navigate(route, cx));
                            }),
                    )
                })
                .child(
                    div()
                        .id("vc-room-chat-close")
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_hover()))
                        .child(icon("x", 18., tok::fg_secondary()))
                        .tooltip(crate::ui::kit::tooltip::tooltip(t("Close room chat").into_owned()))
                        .on_click(|_, _, cx| toggle_chat(cx)),
                ),
        )
        .when(fallback, |c| {
            c.child(
                crate::ui::kit::hrow()
                    .flex_none()
                    .items_start()
                    .gap(px(8.))
                    .mt(px(10.))
                    .mx(px(12.))
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .bg(tok::box_bg())
                    .border_1()
                    .border_color(tok::border_subtle())
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(tok::fg_secondary())
                    .child(div().mt(px(1.)).child(icon("info", 16., tok::fg_muted())))
                    .child(div().flex_1().child(crate::ui::dir_text::says(t("The chat linked to this room can't be shown to you. These are the room's own messages.")))),
            )
        })
        .child(div().flex_1().min_h_0().child(chat))
        .into_any_element()
}

thread_local! {
    /// (lane voicex) the width each voice page was drawn at, by window and channel
    static WIDTHS: std::cell::RefCell<std::collections::HashMap<(gpui::WindowId, String), f32>> = Default::default();
}

/// The page of a voice channel; goes where the chat is. `chat`: the room's
/// chat (the shell's chat view of this channel), drawn beside the call
/// while open.
pub fn render(
    state: &Entity<AppState>,
    channel: &str,
    chat: Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    render_with(state, channel, chat, None, window, cx)
}

/// The page; `fake`: (development) a made-up call drawn instead of yours,
/// for looking at the call view without joining (`voice-fake`)
pub fn render_with(
    state: &Entity<AppState>,
    channel: &str,
    chat: Option<AnyElement>,
    fake: Option<&voice::VoiceState>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let p = colors(cx);
    let name = match state.read(cx).store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
        _ => String::new(),
    };
    if let Some(vs) = fake {
        let stage = room::render(state, vs, &p, window, cx);
        return page(state, channel, &name, stage, chat, window, cx);
    }
    let in_call = voice::get(cx)
        .is_some_and(|v| v.read(cx).in_call(channel) && v.read(cx).phase != Phase::Idle);
    if in_call {
        voice::mark_seen(cx);
        super::voice::stage::ensure(state, cx);
        super::activity::ensure(state, false, window, cx);
    }
    let fullscreen = in_call
        && voice::get(cx)
            .is_some_and(|v| v.read(cx).fullscreen || v.read(cx).screen_full.is_some());
    let stage = if in_call {
        let v = voice::get(cx).expect("in a call");
        let vs = v.read(cx);
        room::render(state, vs, &p, window, cx)
    } else {
        unavailable(state, channel, &name, cx)
    };
    // full screen: the call alone over the whole window (the shell draws
    // `overlay` on top of everything)
    if fullscreen {
        return div()
            .size_full()
            .bg(tok::call_bg())
            .child(stage)
            .into_any_element();
    }
    page(state, channel, &name, stage, chat, window, cx)
}

/// The header, the call (or the lobby) and the room's chat beside it
fn page(
    state: &Entity<AppState>,
    channel: &str,
    name: &str,
    stage: AnyElement,
    chat: Option<AnyElement>,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let p = colors(cx);
    // (lane pagesx) `CommentaryStrip`: a tournament's commentary room
    let strip = server_of(state.read(cx), channel)
        .and_then(|sv| crate::ui::pages::commentary_strip::strip(state, &sv, channel, cx));
    // (lane voicex) the room chat beside the call only while the call keeps
    // room for itself (split view and Screen layout give narrow places)
    let key = (window.window_handle().window_id(), channel.to_owned());
    let roomy = WIDTHS
        .with(|w| w.borrow().get(&key).copied())
        .is_none_or(|w| w >= 820.);
    let beside = roomy && chat_open() && chat.is_some();
    let probe = gpui::canvas(
        move |b, window, cx| {
            let w = f32::from(b.size.width);
            let old = WIDTHS.with(|m| m.borrow_mut().insert(key.clone(), w));
            if old.is_none_or(|o| (o >= 820.) != (w >= 820.)) {
                crate::ui::kit::remeasure::redraw(window, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let column = v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .h_full()
        .bg(tok::call_bg())
        .when(beside && !crate::ui::is_rtl(), |c| {
            c.rounded_r(px(16.)).overflow_hidden()
        })
        .when(beside && crate::ui::is_rtl(), |c| {
            c.rounded_l(px(16.)).overflow_hidden()
        })
        .child(header(
            state,
            channel,
            name,
            roomy,
            super::activity::shown::in_head(state, channel, cx),
            super::activity::tools(state, channel, cx),
            cx,
        ))
        .children(strip)
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .bg(tok::call_bg())
                .child(stage),
        );
    crate::ui::kit::hrow()
        .relative()
        .size_full()
        .min_w_0()
        .min_h_0()
        .child(probe)
        .when(beside, |r| r.gap(px(8.)).bg(tok::bg_frame()))
        // (lane voicex) the room chat at the reading end, mirrored in Arabic
        .child(column)
        .when_some(chat.filter(|_| beside), |r, chat| {
            r.child(room_chat(state, channel, chat, &p, cx))
        })
        .into_any_element()
}

/// `Unavailable`: the room, who is in it, and Join on the bottom edge
fn unavailable(state: &Entity<AppState>, channel: &str, name: &str, cx: &App) -> AnyElement {
    let p = colors(cx);
    let s = state.read(cx);
    let server = server_of(s, channel);
    let (list, _) = people(state, channel, cx);
    let count = match list.len() {
        0 => t("No one is here yet. Start the call and others can join.").into_owned(),
        1 => t("1 person is here").into_owned(),
        n => tf("{0} people are here", &[arg(n.to_string())]),
    };
    let mut people_row = crate::ui::kit::hrow()
        .flex_wrap()
        .justify_center()
        .gap(px(16.))
        .mt(px(18.))
        .max_w(px(420.));
    for person in &list {
        let who = s
            .store
            .user(&person.id)
            .map(|u| u.username.clone())
            .unwrap_or_else(|| crate::ui::people::name_in(&s.store, &person.id, server.as_deref()));
        people_row = people_row.child(
            v_flex()
                .w(px(72.))
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .child(crate::ui::profile::worn::around(
                    s,
                    &person.id,
                    48.,
                    "vc-lobby",
                    avatar(user_avatar(s, &person.id, server.as_deref()), 48., &p, None)
                        .into_any_element(),
                    cx,
                ))
                .child(crate::ui::profile::name_style::name_in_look(
                    who,
                    crate::ui::profile::name_style::member_look(s, server.as_deref(), &person.id),
                    12.,
                    16.,
                    FontWeight::SEMIBOLD,
                    tok::fg_secondary(),
                )),
        );
    }
    let room_box = v_flex()
        .id("vc-lobby")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .pt(px(32.))
        .px(px(16.))
        .pb(px(16.))
        .child(
            div()
                .size(px(88.))
                .mb(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("speaker-high", 34., tok::accent())),
        )
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::fg_primary())
                .text_center()
                .child(name.to_owned()),
        )
        .child(
            div()
                .max_w(px(320.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(tok::fg_muted())
                .text_center()
                .child(count),
        )
        .when(!list.is_empty(), |d| d.child(people_row));
    v_flex()
        .flex_1()
        .min_h_0()
        .size_full()
        .child(room_box)
        .child(
            div()
                .flex_shrink_0()
                .pt(px(12.))
                .px(px(16.))
                .pb(px(16.))
                .child(action(state, channel, cx)),
        )
        .into_any_element()
}

/// `Unavailable.Action`: Join, or why joining is not possible
fn action(state: &Entity<AppState>, channel: &str, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let error = voice::get(cx).and_then(|v| v.read(cx).error.clone());
    let full = match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel {
            voice: Some(info), ..
        }) => {
            let limit = serde_json::to_value(info)
                .ok()
                .and_then(|j| j.get("max_users").and_then(|m| m.as_u64()));
            limit.is_some_and(|max| {
                s.store
                    .voice
                    .get(channel)
                    .map(|l| l.len() as u64)
                    .unwrap_or(0)
                    >= max
                    && max > 0
            })
        }
        _ => false,
    };
    let notice = v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .text_center()
        .text_size(px(15.))
        .text_color(tok::fg_muted());
    if full {
        return notice
            .child(t("This voice channel is full.").into_owned())
            .into_any_element();
    }
    let (st, ch) = (state.clone(), channel.to_owned());
    let join_button = |id: &'static str, big: bool, label: String| {
        let (st, ch) = (st.clone(), ch.clone());
        crate::ui::kit::hrow()
            .id(id)
            .justify_center()
            .gap(px(8.))
            .when(big, |d| {
                d.h(px(52.))
                    .w_full()
                    .max_w(px(360.))
                    .text_size(px(16.))
                    .rounded(px(16.))
            })
            .when(!big, |d| {
                d.h(px(36.)).px(px(18.)).text_size(px(14.)).rounded_full()
            })
            .font_weight(FontWeight::SEMIBOLD)
            .map(crate::ui::kit::button::filled_look)
            .cursor_pointer()
            .when(big, |d| d.child(icon("phone", 20., tok::on_accent())))
            .child(label)
            .on_click(move |_, _, cx| voice::join(&st, &ch, cx))
    };
    if let Some(e) = error {
        return notice
            .child(div().child(e))
            .child(join_button("vc-retry", false, t("Try again").into_owned()))
            .into_any_element();
    }
    // mute before joining: the choice is kept for the call
    let mic_on = voice::get(cx).is_none_or(|v| !(v.read(cx).muted() || v.read(cx).deafened()));
    let label = if mic_on {
        t("Join muted")
    } else {
        t("Join with microphone on")
    }
    .into_owned();
    let st2 = state.clone();
    notice
        .child(
            crate::ui::kit::hrow()
                .w_full()
                .justify_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("vc-join-mic")
                        .size(px(52.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(16.))
                        .bg(tok::bg_input())
                        // (trial, Maher) the edge of Join beside it, in a neutral tone
                        .shadow(crate::ui::kit::button::neutral_edge(
                            None,
                            &crate::ui::frame::tok::current(),
                        ))
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_hover()))
                        .child(icon(
                            if mic_on { "call-mic" } else { "call-mic-off" },
                            22.,
                            if mic_on {
                                tok::fg_primary()
                            } else {
                                tok::danger()
                            },
                        ))
                        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
                        .on_click(move |_, _, cx| voice::toggle_mute(&st2, cx)),
                )
                .child(join_button("vc-join", true, t("Join call").into_owned())),
        )
        .into_any_element()
}

/// The people in a voice channel, for the sidebar under the channel's row
/// (nothing when nobody is there).
pub fn sidebar_participants(
    state: &Entity<AppState>,
    channel: &str,
    cx: &App,
) -> Option<AnyElement> {
    super::voice::preview::render(state, channel, cx)
}

/// May you change the room's status line? The people in it who may speak
/// there, and anyone with Manage Channel; a stage has a topic instead.
pub fn may_set_status(s: &AppState, channel: &str) -> bool {
    use zrzur_core::permissions::Permission as P;
    let Some(people) = s.store.voice.get(channel).filter(|l| !l.is_empty()) else {
        return false;
    };
    // a server before 27.1 has no status lines
    if !crate::ui::modals::thread_follow::known(s)
        || !is_voice(s, channel)
        || super::voice::stage::is_stage(s, channel)
    {
        return false;
    }
    let here = s
        .store
        .me
        .as_ref()
        .is_some_and(|me| people.iter().any(|p| &p.id == me));
    crate::ui::menus::perm::channel(s, channel, P::ManageChannel)
        || (here && crate::ui::menus::perm::channel(s, channel, P::Speak))
}

/// Is this channel a voice channel? (the shell shows [`render`] for it)
pub fn is_voice(state: &AppState, channel: &str) -> bool {
    matches!(
        state.store.channels.get(channel),
        Some(v0::Channel::TextChannel { voice: Some(_), .. })
    )
}

/// Development command `voice-room <channel>` and friends: what the page
/// would look like, in its own window (until the shell draws it)
pub struct Preview {
    pub state: Entity<AppState>,
    pub channel: String,
}

impl gpui::Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let side = v_flex()
            .w(px(sizes::SIDEBAR))
            .h_full()
            .bg(p.bg_sidebar)
            .child(div().flex_1().p_2().children(sidebar_participants(
                &self.state,
                &self.channel,
                cx,
            )))
            .children(super::voice_panel::render(&self.state, cx));
        let page = render(&self.state, &self.channel, None, window, cx);
        let rings = super::voice::ringing::render(&self.state, window, cx);
        h_flex() // ltr-ok: dev preview window
            .relative()
            .size_full()
            .text_color(p.fg_primary)
            .font_family(crate::ui::reading::ui_font())
            .child(side)
            .child(div().flex_1().h_full().child(page))
            .children(rings)
    }
}

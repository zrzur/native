//! `VoiceParticipantContextMenu.tsx`: the menu of someone in a voice room
//! (participant row under a voice channel, call tile). It stays open while
//! a moderation change waits for the server's voice event, which (not the
//! PATCH answer) confirms it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Entity, Pixels, Point, SharedString, Window};
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::shared;
use super::{Build, Entry, Item, Menu, open_at, perm};
use crate::state::AppState;

#[derive(Clone, PartialEq)]
enum Action {
    Mute(bool),
    Deafen(bool),
    Disconnect,
    Move(String),
}

#[derive(Default)]
struct Live {
    pending: Option<Action>,
    status: String,
    failed: bool,
    moving: bool,
    serial: u64,
}

/// Opens it at `at` for `user` in voice `channel`. `stream`: opened on the
/// person's shared screen, so the volume is the stream's.
pub fn open_voice_participant_menu(
    state: &Entity<AppState>,
    channel: &str,
    user: &str,
    stream: bool,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let live = Rc::new(RefCell::new(Live::default()));
    fetch_members(state, channel, user, &live, cx);
    let (st, c, u) = (state.clone(), channel.to_owned(), user.to_owned());
    let build: Build = Rc::new(move |_, cx| {
        let mut menu = Menu::new(entries(&st, &c, &u, stream, &live, cx));
        menu.min_w = 250.;
        menu.max_h = Some(640.);
        menu
    });
    open_at(at, Some(state), build, window, cx);
}

/// The web fetches both members (the person and me) for fresh voice flags.
fn fetch_members(
    state: &Entity<AppState>,
    channel: &str,
    user: &str,
    live: &Rc<RefCell<Live>>,
    cx: &mut App,
) {
    let s = state.read(cx);
    let Some(server) = s
        .store
        .channels
        .get(channel)
        .and_then(super::prefs::server_of)
        .map(str::to_owned)
    else {
        return;
    };
    let Some(api) = s.api.clone() else { return };
    let me = s.store.me.clone().unwrap_or_default();
    let mut users = vec![user.to_owned()];
    if me != user {
        users.push(me);
    }
    for u in users {
        let (api, sv, st, live) = (api.clone(), server.clone(), state.downgrade(), live.clone());
        cx.spawn(async move |cx| {
            let (sv2, u2) = (sv.clone(), u.clone());
            let result = crate::runtime::run(async move { api.member(&sv2, &u2).await }).await;
            match result {
                Ok(Ok(member)) => {
                    let _ = st.update(cx, |s, cx| {
                        s.store.members.insert((sv, u), member);
                        cx.notify();
                    });
                }
                Ok(Err(e)) => {
                    let mut l = live.borrow_mut();
                    l.failed = true;
                    l.status = crate::errors::error_text(&e);
                }
                Err(e) => {
                    let mut l = live.borrow_mut();
                    l.failed = true;
                    l.status = e.to_string();
                }
            }
            super::refresh_async(cx);
        })
        .detach();
    }
}

fn participants(s: &AppState, channel: &str) -> Vec<String> {
    s.store
        .voice
        .get(channel)
        .map(|l| l.iter().map(|p| p.id.clone()).collect())
        .unwrap_or_default()
}

fn voice_info(c: &v0::Channel) -> Option<&v0::VoiceInformation> {
    match c {
        v0::Channel::TextChannel { voice, .. } => voice.as_ref(),
        _ => None,
    }
}

fn perform(
    state: &Entity<AppState>,
    server: &str,
    user: &str,
    action: Action,
    live: &Rc<RefCell<Live>>,
    cx: &mut App,
) {
    if live.borrow().pending.is_some() {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    if state.read(cx).store.member(server, user).is_none() {
        return;
    }
    let serial = {
        let mut l = live.borrow_mut();
        l.failed = false;
        l.status = t("Applying…").into_owned();
        l.pending = Some(action.clone());
        l.serial += 1;
        l.serial
    };
    super::refresh(cx);
    // no confirmation in 10 seconds: say so
    let timer_live = live.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(10)).await;
        {
            let mut l = timer_live.borrow_mut();
            if l.serial != serial || l.pending.is_none() {
                return;
            }
            l.pending = None;
            l.failed = true;
            l.status = t("The server has not confirmed the voice change. Check the participant state before retrying.").into_owned();
        }
        super::refresh_async(cx);
    })
    .detach();
    let body = match &action {
        Action::Mute(v) => json!({ "can_publish": v }),
        Action::Deafen(v) => json!({ "can_receive": v }),
        Action::Move(to) => json!({ "voice_channel": to }),
        Action::Disconnect => json!({ "remove": ["VoiceChannel"] }),
    };
    let (sv, who) = (server.to_owned(), user.to_owned());
    let live = live.clone();
    cx.spawn(async move |cx| {
        let result =
            crate::runtime::run(async move { api.edit_member_value(&sv, &who, &body).await }).await;
        {
            let mut l = live.borrow_mut();
            match result {
                Ok(Ok(_)) => {
                    if l.pending.is_some() {
                        l.status = t("Waiting for voice state…").into_owned();
                    }
                }
                Ok(Err(e)) => {
                    l.pending = None;
                    l.failed = true;
                    l.status = crate::errors::error_text(&e);
                }
                Err(e) => {
                    l.pending = None;
                    l.failed = true;
                    l.status = e.to_string();
                }
            }
        }
        super::refresh_async(cx);
    })
    .detach();
}

fn entries(
    state: &Entity<AppState>,
    channel_id: &str,
    user_id: &str,
    stream: bool,
    live: &Rc<RefCell<Live>>,
    cx: &mut App,
) -> Vec<Entry> {
    let s = state.read(cx);
    let Some(channel) = s.store.channels.get(channel_id).cloned() else {
        return vec![];
    };
    let server = super::prefs::server_of(&channel).map(str::to_owned);
    let me = s.store.me.clone().unwrap_or_default();
    let is_self = user_id == me;
    let member = server
        .as_ref()
        .and_then(|sv| s.store.member(sv, user_id))
        .cloned();
    let present = participants(s, channel_id).iter().any(|p| p == user_id);

    // the server's event confirms a pending change
    {
        let mut l = live.borrow_mut();
        if let Some(action) = l.pending.clone() {
            let confirmed = match &action {
                Action::Mute(v) => member.as_ref().is_some_and(|m| m.can_publish == *v),
                Action::Deafen(v) => member.as_ref().is_some_and(|m| m.can_receive == *v),
                Action::Move(to) => participants(s, to).iter().any(|p| p == user_id),
                Action::Disconnect => !present,
            };
            if confirmed {
                l.pending = None;
                l.status = t("Voice state updated.").into_owned();
            }
        }
    }

    // voiceModeration
    let (can_mute, can_deafen, can_move) = match &server {
        Some(sv) => {
            let sv_model = s.store.servers.get(sv);
            let owner = sv_model.map(|x| x.owner.clone()).unwrap_or_default();
            let elevated = member.is_some()
                && !is_self
                && s.store.member(sv, &me).is_some()
                && (me == owner
                    || (user_id != owner
                        && perm::ranking(s, sv, &me) < perm::ranking(s, sv, user_id)));
            let temporary = voice_info(&channel)
                .and_then(|v| v.temporary.clone())
                .is_some();
            (
                elevated && present && perm::server(s, sv, P::MuteMembers),
                elevated && present && perm::server(s, sv, P::DeafenMembers),
                elevated
                    && present
                    && perm::channel(s, channel_id, P::MoveMembers)
                    && (!temporary || perm::server(s, sv, P::MoveMembers)),
            )
        }
        None => (false, false, false),
    };
    let busy = live.borrow().pending.is_some();
    let name = crate::ui::people::name_in(&s.store, user_id, server.as_deref());
    let mut out: Vec<Entry> = vec![Entry::Heading(name.into())];

    let (st, u, sv) = (state.clone(), user_id.to_owned(), server.clone());
    out.push(
        Item::new("view-profile", t("View profile").into_owned())
            .icon("user-circle")
            .on(move |w, cx| {
                hooks::open(
                    Dialog::UserProfile {
                        user: u.clone(),
                        server: sv.clone(),
                    },
                    w,
                    cx,
                    &st,
                )
            })
            .into(),
    );
    if !is_self {
        let (st, u) = (state.clone(), user_id.to_owned());
        out.push(
            Item::new("send-message", t("Send message").into_owned())
                .icon("chat-circle")
                .on(move |_, cx| st.update(cx, |s, cx| s.open_dm(&u, cx)))
                .into(),
        );
        out.push(Entry::Divider);
        if stream {
            let (u1, u2) = (user_id.to_owned(), user_id.to_owned());
            out.push(shared::volume_entry(
                "stream-volume",
                user_id,
                t("Stream volume").into_owned().into(),
                move |cx| shared::stream_volume(&u1, cx),
                move |v, cx| shared::set_stream_volume(&u2, v, cx),
            ));
            let muted = shared::stream_muted(user_id, cx);
            let u = user_id.to_owned();
            out.push(
                Item::new(
                    "stream-sound",
                    if muted {
                        t("Unmute stream sound")
                    } else {
                        t("Mute stream sound")
                    }
                    .into_owned(),
                )
                .icon(if muted {
                    "speaker-high"
                } else {
                    "speaker-slash"
                })
                .keep_open()
                .on(move |_, cx| {
                    crate::voice::toggle_stream_sound(&u, cx);
                    super::refresh(cx);
                })
                .into(),
            );
        } else {
            let (u1, u2) = (user_id.to_owned(), user_id.to_owned());
            out.push(shared::volume_entry(
                "local-volume",
                user_id,
                t("Local volume").into_owned().into(),
                move |cx| shared::user_volume(&u1, cx),
                move |v, cx| shared::set_user_volume(&u2, v, cx),
            ));
            let muted = shared::user_muted(user_id);
            let u = user_id.to_owned();
            out.push(
                Item::new(
                    "mute-for-me",
                    if muted {
                        t("Unmute for me")
                    } else {
                        t("Mute for me")
                    }
                    .into_owned(),
                )
                .icon(if muted {
                    "speaker-high"
                } else {
                    "speaker-slash"
                })
                .keep_open()
                .on(move |_, cx| {
                    shared::set_user_muted(&u, !muted, cx);
                    super::refresh(cx);
                })
                .into(),
            );
        }
    }
    if is_self && crate::voice::current_channel(cx).as_deref() == Some(channel_id) {
        let (muted, deafened) = crate::voice::get(cx)
            .map(|v| (v.read(cx).muted(), v.read(cx).deafened()))
            .unwrap_or((false, false));
        let st = state.clone();
        out.push(
            Item::new(
                "toggle-mute",
                if !muted {
                    t("Mute microphone")
                } else {
                    t("Unmute microphone")
                }
                .into_owned(),
            )
            .icon(if !muted {
                "microphone-slash"
            } else {
                "microphone"
            })
            .keep_open()
            .on(move |_, cx| {
                crate::voice::toggle_mute(&st, cx);
                super::refresh(cx);
            })
            .into(),
        );
        let st = state.clone();
        out.push(
            Item::new(
                "toggle-deafen",
                if deafened {
                    t("Undeafen myself")
                } else {
                    t("Deafen myself")
                }
                .into_owned(),
            )
            .icon(if deafened {
                "headphones"
            } else {
                "headphones-slash"
            })
            .keep_open()
            .on(move |_, cx| {
                crate::voice::toggle_deafen(&st, cx);
                super::refresh(cx);
            })
            .into(),
        );
        out.push(
            Item::new("leave-voice", t("Leave voice").into_owned())
                .icon("phone-disconnect")
                .destructive()
                .on(|_, cx| crate::voice::leave(cx))
                .into(),
        );
    }

    if (can_mute || can_deafen || can_move)
        && let Some(sv) = &server
    {
        out.push(Entry::Divider);
        out.push(Entry::Heading(t("Voice moderation").into_owned().into()));
        if can_mute {
            let off = member.as_ref().is_some_and(|m| !m.can_publish);
            let (st, sv, u, l) = (state.clone(), sv.clone(), user_id.to_owned(), live.clone());
            out.push(
                Item::new(
                    "server-mute",
                    if off {
                        t("Remove server mute")
                    } else {
                        t("Server mute")
                    }
                    .into_owned(),
                )
                .icon(if off {
                    "microphone"
                } else {
                    "microphone-slash"
                })
                .disabled(busy)
                .keep_open()
                .on(move |_, cx| perform(&st, &sv, &u, Action::Mute(off), &l, cx))
                .into(),
            );
        }
        if can_deafen {
            let off = member.as_ref().is_some_and(|m| !m.can_receive);
            let (st, sv, u, l) = (state.clone(), sv.clone(), user_id.to_owned(), live.clone());
            out.push(
                Item::new(
                    "server-deafen",
                    if off {
                        t("Remove server deafen")
                    } else {
                        t("Server deafen")
                    }
                    .into_owned(),
                )
                .icon(if off {
                    "headphones"
                } else {
                    "headphones-slash"
                })
                .disabled(busy)
                .keep_open()
                .on(move |_, cx| perform(&st, &sv, &u, Action::Deafen(off), &l, cx))
                .into(),
            );
        }
        if can_move {
            let l = live.clone();
            out.push(
                Item::new("move", t("Move to voice channel").into_owned())
                    .icon("arrow-right")
                    .disabled(busy)
                    .keep_open()
                    .on(move |_, cx| {
                        let mut live = l.borrow_mut();
                        if live.pending.is_none() {
                            live.moving = !live.moving;
                        }
                        drop(live);
                        super::refresh(cx);
                    })
                    .into(),
            );
            if live.borrow().moving {
                // voiceDestinations: other voice channels of the server I may
                // move people into and the person may see and join
                // (`target.hasPermission(destination, "ViewChannel", "Connect")`:
                // their roles' permissions there; the owner everywhere; no
                // member known, no destination)
                let target_roles = s.store.member(sv, user_id).map(|m| m.roles.clone());
                let target_owner = s.store.servers.get(sv).is_some_and(|x| x.owner == user_id);
                let target_may = |c: &str| {
                    target_owner
                        || target_roles.as_ref().is_some_and(|roles| {
                            let perms = zrzur_core::permissions::Perms::new(&s.store)
                                .view_as(sv.to_owned(), roles.clone());
                            perms.can(c, P::ViewChannel) && perms.can(c, P::Connect)
                        })
                };
                let destinations: Vec<v0::Channel> = s
                    .store
                    .servers
                    .get(sv)
                    .map(|x| x.channels.clone())
                    .unwrap_or_default()
                    .iter()
                    .filter(|c| *c != channel_id)
                    .filter_map(|c| s.store.channels.get(c))
                    .filter(|c| voice_info(c).is_some())
                    .filter(|c| {
                        perm::channel(s, c.id(), P::ViewChannel)
                            && perm::channel(s, c.id(), P::Connect)
                            && perm::channel(s, c.id(), P::MoveMembers)
                            && target_may(c.id())
                    })
                    .cloned()
                    .collect();
                if destinations.is_empty() {
                    out.push(Entry::Note(
                        t("No accessible voice channels").into_owned().into(),
                        false,
                    ));
                }
                for (i, dest) in destinations.iter().enumerate() {
                    let count = participants(s, dest.id()).len();
                    let name = match dest {
                        v0::Channel::TextChannel { name, .. } => name.clone(),
                        _ => String::new(),
                    };
                    let label = match voice_info(dest).and_then(|v| v.max_users) {
                        Some(max) => format!("{name} · {count} / {max}"),
                        None => format!("{name} · {count}"),
                    };
                    let (st, sv, u, l, to) = (
                        state.clone(),
                        sv.clone(),
                        user_id.to_owned(),
                        live.clone(),
                        dest.id().to_owned(),
                    );
                    out.push(
                        Item::new(SharedString::from(format!("dest-{i}")), label)
                            .icon("speaker-high")
                            .disabled(busy)
                            .keep_open()
                            .on(move |_, cx| {
                                perform(&st, &sv, &u, Action::Move(to.clone()), &l, cx)
                            })
                            .into(),
                    );
                }
            }
            let (st, sv, u, l) = (state.clone(), sv.clone(), user_id.to_owned(), live.clone());
            out.push(
                Item::new("disconnect", t("Disconnect from voice").into_owned())
                    .icon("phone-disconnect")
                    .destructive()
                    .disabled(busy)
                    .keep_open()
                    .on(move |_, cx| perform(&st, &sv, &u, Action::Disconnect, &l, cx))
                    .into(),
            );
        }
    }

    let l = live.borrow();
    if !l.status.is_empty() {
        out.push(Entry::Note(l.status.clone().into(), l.failed));
    }
    out
}

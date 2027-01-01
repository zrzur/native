//! `ChannelContextMenu.tsx`: the menu of a channel (server channel list) or
//! a conversation (home list: DM, group).

use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, Window};
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::shared::{notification_entries, pin_entry};
use super::{Build, Entry, Item, Menu, copy, href, open_at, perm, prefs, unread};
use crate::state::AppState;

/// Opens it at `at` for `channel`.
pub fn open_channel_menu(
    state: &Entity<AppState>,
    channel: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    let (st, id) = (state.clone(), channel.to_owned());
    let build: Build = Rc::new(move |_, cx| Menu::new(entries(&st, &id, cx)));
    open_at(at, Some(state), build, window, cx);
}

/// A thread's own rows: who sees a private one, leaving it, when it is
/// archived, and opening or archiving it now.
fn thread_entries(
    state: &Entity<AppState>,
    s: &AppState,
    id: &str,
    thread: &v0::ThreadInformation,
) -> Vec<Entry> {
    use zrzur_core::thread_extra::{self, DEFAULT_QUIET, QUIET};
    let mut out: Vec<Entry> = Vec::new();
    let extra = thread_extra::of(id);
    let mine = s.store.me.as_ref() == Some(&thread.owner);
    let moderates = perm::channel(s, id, P::ManageMessages);
    if extra.private {
        let (st, c) = (state.clone(), id.to_owned());
        out.push(
            Item::new("thread-people", t("People in this thread").into_owned())
                .icon("group")
                .on(move |w, cx| {
                    hooks::open(Dialog::ThreadPeople { thread: c.clone() }, w, cx, &st)
                })
                .into(),
        );
    }
    let edit = |state: &Entity<AppState>, id: &str, body: serde_json::Value| {
        let (st, id) = (state.clone(), id.to_owned());
        move |_: &mut Window, cx: &mut App| {
            let (id, body, after) = (id.clone(), body.clone(), st.clone());
            super::message::call_with::<v0::Channel>(
                &st,
                cx,
                move |api| Box::pin(async move { api.edit_thread_as(&id, &body).await }),
                move |channel, _, cx| after.update(cx, |s, cx| s.upsert_channel(channel, cx)),
            );
        }
    };
    let forum = match s.store.channels.get(id) {
        Some(v0::Channel::TextChannel {
            parent: Some(parent),
            ..
        }) => match s.store.channels.get(parent) {
            Some(v0::Channel::TextChannel {
                forum: Some(forum), ..
            }) => Some((parent.clone(), forum.clone())),
            _ => None,
        },
        _ => None,
    };
    let post = forum.is_some();
    if mine && !thread.locked || moderates {
        let (st, c) = (state.clone(), id.to_owned());
        out.push(
            Item::new(
                "thread-rename",
                if post {
                    t("Rename post")
                } else {
                    t("Rename thread")
                }
                .into_owned(),
            )
            .icon("edit")
            .on(move |w, cx| crate::ui::forum::open_rename(&st, &c, w, cx))
            .into(),
        );
        if let Some((_, forum)) = forum.as_ref().filter(|(_, f)| !f.tags.is_empty()) {
            let rows = forum
                .tags
                .iter()
                .map(|tag| {
                    let on = thread.tags.contains(&tag.id);
                    let next: Vec<&String> = thread
                        .tags
                        .iter()
                        .filter(|t| **t != tag.id)
                        .chain((!on).then_some(&tag.id))
                        .collect();
                    // at most five, and one where the forum asks for it
                    let refused = next.len() > 5 || (forum.require_tag && next.is_empty());
                    Item::new(format!("post-tag-{}", tag.id), tag.name.clone())
                        .selected(on)
                        .disabled(refused)
                        .keep_open()
                        .on(edit(state, id, serde_json::json!({ "tags": next })))
                        .into()
                })
                .collect();
            out.push(Entry::Sub(
                Item::new("post-tags", t("Tags").into_owned()).icon("tag"),
                rows,
            ));
        }
        let words = match (thread.archived, post) {
            (false, false) => t("Archive thread"),
            (true, false) => t("Reopen thread"),
            (false, true) => t("Archive post"),
            (true, true) => t("Reopen post"),
        };
        out.push(
            Item::new("thread-archive", words.into_owned())
                .icon("inventory_2")
                .on(edit(
                    state,
                    id,
                    serde_json::json!({ "archived": !thread.archived }),
                ))
                .into(),
        );
    }
    if moderates {
        let words = match (thread.locked, post) {
            (false, false) => t("Lock thread"),
            (true, false) => t("Unlock thread"),
            (false, true) => t("Lock post"),
            (true, true) => t("Unlock post"),
        };
        out.push(
            Item::new("thread-lock", words.into_owned())
                .icon(if thread.locked { "lock_open" } else { "lock" })
                .on(edit(
                    state,
                    id,
                    serde_json::json!({ "locked": !thread.locked }),
                ))
                .into(),
        );
        if let Some((parent, _)) = forum.as_ref().filter(|_| crate::ui::forum::pages_known()) {
            let full = !extra.pinned
                && crate::ui::forum::pinned_in(s, parent) >= crate::ui::forum::MAX_PINNED;
            out.push(
                Item::new(
                    "post-pin",
                    if extra.pinned {
                        t("Unpin post")
                    } else {
                        t("Pin post")
                    }
                    .into_owned(),
                )
                .icon("pin")
                .disabled(full)
                .on(edit(
                    state,
                    id,
                    serde_json::json!({ "pinned": !extra.pinned }),
                ))
                .into(),
            );
        }
    }
    if (mine && !thread.locked || moderates) && crate::ui::modals::thread_follow::known(s) {
        let now = extra.quiet.unwrap_or(DEFAULT_QUIET);
        let rows = QUIET
            .iter()
            .map(|minutes| {
                Item::new(
                    format!("quiet-{minutes}"),
                    crate::ui::modals::thread_follow::quiet_label(*minutes),
                )
                .selected(*minutes == now)
                .on(edit(
                    state,
                    id,
                    serde_json::json!({ "auto_archive_minutes": minutes }),
                ))
                .into()
            })
            .collect();
        out.push(Entry::Sub(
            Item::new("thread-quiet", t("Archive when quiet for").into_owned()).icon("schedule"),
            rows,
        ));
    }
    if extra.private
        && !mine
        && !moderates
        && let Some(me) = s.store.me.clone()
    {
        let (st, c) = (state.clone(), id.to_owned());
        out.push(
            Item::new("thread-leave", t("Leave thread").into_owned())
                .icon("logout")
                .destructive()
                .on(move |_, cx| {
                    let (c, me) = (c.clone(), me.clone());
                    super::message::call::<()>(
                        &st,
                        cx,
                        move |api| Box::pin(async move { api.remove_thread_member(&c, &me).await }),
                        |_, cx| crate::ui::panels::close(cx),
                    );
                })
                .into(),
        );
    }
    if !out.is_empty() {
        out.push(Entry::Divider);
    }
    out
}

/// The category a channel is in (`getCategory`).
fn category_of(s: &AppState, server: &str, channel: &str) -> Option<String> {
    let sv = s.store.servers.get(server)?;
    sv.categories
        .as_ref()?
        .iter()
        .find(|c| c.channels.iter().any(|x| x == channel))
        .map(|c| c.id.clone())
}

/// "Move to category": the server's categories, and none (dragging does the
/// same). Nothing while the server has no category.
fn move_entry(
    state: &Entity<AppState>,
    s: &AppState,
    server: &str,
    channel: &str,
) -> Option<Entry> {
    use zrzur_logic::nav::{ordering::DEFAULT_ID, sidebar_drag::SidebarDrop};
    let categories = s.store.servers.get(server)?.categories.as_ref()?;
    let named: Vec<(String, String)> = categories
        .iter()
        .filter(|c| c.id != DEFAULT_ID)
        .map(|c| (c.id.clone(), c.title.clone()))
        .collect();
    if named.is_empty() {
        return None;
    }
    let now = category_of(s, server, channel).unwrap_or_else(|| DEFAULT_ID.to_owned());
    let places =
        std::iter::once((DEFAULT_ID.to_owned(), t("No category").into_owned())).chain(named);
    let rows = places
        .map(|(to, title)| {
            let (st, sv, id, here) = (
                state.clone(),
                server.to_owned(),
                channel.to_owned(),
                to == now,
            );
            Item::new(format!("move-{to}"), title)
                .selected(here)
                .on(move |_, cx| {
                    if !here {
                        let drop = SidebarDrop::Channel {
                            id: id.clone(),
                            to: to.clone(),
                            before: None,
                            after: None,
                        };
                        crate::ui::dnd::channels::apply_drop(&st, &sv, drop, cx);
                    }
                })
                .into()
        })
        .collect();
    Some(Entry::Sub(
        Item::new("move-channel", t("Move to category").into_owned()).icon("folder"),
        rows,
    ))
}

fn entries(state: &Entity<AppState>, channel_id: &str, cx: &App) -> Vec<Entry> {
    let s = state.read(cx);
    let Some(channel) = s.store.channels.get(channel_id).cloned() else {
        return vec![];
    };
    let id = channel_id.to_owned();
    let server = prefs::server_of(&channel).map(str::to_owned);
    let is_group = matches!(channel, v0::Channel::Group { .. });
    let manage_channel = perm::channel(s, &id, P::ManageChannel);
    let server_manage = server
        .as_deref()
        .is_some_and(|sv| perm::server(s, sv, P::ManageChannel));
    let invite = perm::channel(s, &id, P::InviteOthers);
    let news = unread::channel_has_news(s, &id, cx);
    let mut out: Vec<Entry> = Vec::new();

    let is_thread = matches!(
        channel,
        v0::Channel::TextChannel {
            thread: Some(_),
            ..
        }
    );
    let is_post = is_thread
        && crate::ui::channel_glyph::parent(s, &id)
            .and_then(|p| s.store.channels.get(&p))
            .is_some_and(|p| matches!(p, v0::Channel::TextChannel { forum: Some(_), .. }));

    // a post is pinned in its forum, not in the channel list
    if !is_post || prefs::is_pinned(cx, &id) {
        out.push(pin_entry(state, &id, cx));
    }
    if news || invite {
        if news {
            let (st, c) = (state.clone(), id.clone());
            out.push(
                Item::new("mark-read", t("Mark as read").into_owned())
                    .icon("mark_chat_read")
                    .on(move |_, cx| st.update(cx, |s, cx| s.ack_channel(&c, cx)))
                    .into(),
            );
        }
        if invite {
            let (st, c) = (state.clone(), id.clone());
            out.push(
                Item::new("create-invite", t("Create invite").into_owned())
                    .icon("person_add")
                    .on(move |w, cx| {
                        hooks::open(Dialog::CreateInvite { channel: c.clone() }, w, cx, &st)
                    })
                    .into(),
            );
        }
        out.push(Entry::Divider);
    }

    if crate::ui::voice_channel::may_set_status(s, &id) {
        let (st, c) = (state.clone(), id.clone());
        out.push(
            Item::new("voice-status", t("Set room status").into_owned())
                .icon("edit")
                .on(move |w, cx| {
                    hooks::open(Dialog::VoiceStatus { channel: c.clone() }, w, cx, &st)
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    if let v0::Channel::TextChannel {
        thread: Some(thread),
        ..
    } = &channel
    {
        out.extend(thread_entries(state, s, &id, thread));
    }
    if crate::ui::modals::thread_follow::can_follow(s, &id) {
        let (st, c) = (state.clone(), id.clone());
        out.push(
            Item::new("follow-channel", t("Follow channel").into_owned())
                .icon("campaign")
                .on(move |w, cx| {
                    hooks::open(Dialog::FollowChannel { channel: c.clone() }, w, cx, &st)
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    out.extend(notification_entries(state, &channel, cx));
    out.push(Entry::Divider);

    // a channel on the side screen (proposal 0040)
    if prefs::own_window() {
        out.push(
            Item::new("own-window", t("Open in a new window").into_owned())
                .icon("open_in_new")
                // (lane screens) a window of its own, on the side screen (ui/screens/windows.rs)
                .on({
                    let st = state.clone();
                    let route = match &server {
                        Some(sv) => crate::state::Route::Channel {
                            server: sv.clone(),
                            channel: id.clone(),
                        },
                        None => crate::state::Route::Conversation(id.clone()),
                    };
                    let path = crate::ui::tabs::route_path(&route);
                    move |_, cx| crate::ui::screens::windows::open_place(&st, path.clone(), cx)
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    // new channels and categories are made in the channel list
    if server_manage
        && !is_thread
        && let Some(sv) = &server
    {
        let (st, sid, cat) = (state.clone(), sv.clone(), category_of(s, sv, &id));
        out.push(
            Item::new("create-channel", t("Create channel").into_owned())
                .icon("plus")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::CreateChannel {
                            server: sid.clone(),
                            category: cat.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        let (st, sid) = (state.clone(), sv.clone());
        out.push(
            Item::new("create-category", t("Create category").into_owned())
                .icon("folder-plus")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::CreateCategory {
                            server: sid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        out.extend(move_entry(state, s, sv, &id));
    }
    if manage_channel {
        let (st, c) = (state.clone(), id.clone());
        out.push(
            Item::new("channel-settings", t("Open channel settings").into_owned())
                .icon("settings")
                .on(move |w, cx| {
                    hooks::open(Dialog::ChannelSettings { channel: c.clone() }, w, cx, &st)
                })
                .into(),
        );
    }
    // every member may leave a group; deleting needs Manage Channel
    if is_group || manage_channel {
        let (st, c) = (state.clone(), id.clone());
        out.push(
            Item::new(
                "delete-channel",
                match (is_group, is_post, is_thread) {
                    (true, ..) => t("Leave group"),
                    (_, true, _) => t("Delete post"),
                    (_, _, true) => t("Delete thread"),
                    _ => t("Delete channel"),
                }
                .into_owned(),
            )
            .icon(if is_group { "logout" } else { "delete" })
            .destructive()
            .on(move |w, cx| hooks::open(Dialog::DeleteChannel { channel: c.clone() }, w, cx, &st))
            .into(),
        );
    }
    if server_manage || manage_channel {
        out.push(Entry::Divider);
    }

    let link = match &server {
        Some(sv) => href(&format!("/server/{sv}/channel/{id}")),
        None => href(&format!("/channel/{id}")),
    };
    out.push(
        Item::new("copy-link", t("Copy link").into_owned())
            .icon("link")
            .on(move |_, cx| copy(cx, link.clone()))
            .into(),
    );
    if prefs::copy_id() {
        let c = id.clone();
        out.push(
            Item::new("copy-id", t("Copy channel ID").into_owned())
                .icon("badge")
                .on(move |_, cx| copy(cx, c.clone()))
                .into(),
        );
    }
    // server channels only: DMs and groups are reported via messages or members
    if let Some(sv) = &server
        && !perm::is_owner(s, sv)
    {
        out.push(Entry::Divider);
        let (st, c, name) = (state.clone(), id.clone(), channel_name(&channel));
        out.push(
            Item::new(
                "report-channel",
                (if is_post {
                    t("Report post")
                } else if is_thread {
                    t("Report thread")
                } else {
                    t("Report channel")
                })
                .into_owned(),
            )
            .icon("report")
            .destructive()
            .on(move |w, cx| {
                hooks::open(
                    Dialog::ReportContent {
                        kind: "Channel",
                        id: c.clone(),
                        message: None,
                        label: name.clone(),
                    },
                    w,
                    cx,
                    &st,
                )
            })
            .into(),
        );
    }
    out
}

fn channel_name(c: &v0::Channel) -> Option<String> {
    match c {
        v0::Channel::TextChannel { name, .. } | v0::Channel::Group { name, .. } => {
            Some(name.clone())
        }
        _ => None,
    }
}

//! `ServerContextMenu.tsx`: the menu of a server (rail icon, server header).
//!
//! The phone sheet's head and quick row (`sheet`) are not shown on the
//! desktop, as on the web's desktop layout.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, SharedString, Window};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::prefs::{self, Mute};
use super::shared::{mute_lengths, muted_until, suppress_entries};
use super::{Build, Entry, Item, Menu, copy, open_at, perm, unread};
use crate::state::{AppState, Route};

/// Opens the server menu at `at`. `open_server_info` is the header's
/// "Server info" (the web's `openServerInfo` prop), when opened from there.
///
/// Rail icon: `.on_mouse_down(MouseButton::Right, move |ev, window, cx|
/// crate::ui::menus::open_server_menu(&state, &server_id, None, ev.position, window, cx))`
pub fn open_server_menu(
    state: &Entity<AppState>,
    server: &str,
    open_server_info: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    billing_check(state, cx);
    let (st, id) = (state.clone(), server.to_owned());
    let build: Build =
        Rc::new(move |_, cx| Menu::new(entries(&st, &id, open_server_info.clone(), cx)));
    open_at(at, Some(state), build, window, cx);
}

/// The header's menu (`contextMenuPlacement: "bottom"`): centred under
/// `at`, the middle of the header's bottom edge
pub fn open_server_menu_below(
    state: &Entity<AppState>,
    server: &str,
    open_server_info: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    billing_check(state, cx);
    let (st, id) = (state.clone(), server.to_owned());
    let build: Build = Rc::new(move |_, cx| {
        let mut menu = Menu::new(entries(&st, &id, open_server_info.clone(), cx));
        menu.anchor = gpui::Anchor::TopCenter;
        menu
    });
    open_at(at, Some(state), build, window, cx);
}

thread_local! {
    /// `billingAvailable()` (`/billing/plans` `available`), asked once
    static BILLING: Cell<Option<bool>> = const { Cell::new(None) };
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

fn billing_check(state: &Entity<AppState>, cx: &mut App) {
    if ASKED.with(|a| a.replace(true)) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    cx.spawn(async move |cx| {
        if let Ok(Ok(v)) =
            crate::runtime::run(async move { api.billing_plans_as::<Value>().await }).await
        {
            BILLING.with(|b| {
                b.set(Some(
                    v.get("available")
                        .and_then(|a| a.as_bool())
                        .unwrap_or(false),
                ))
            });
            super::refresh_async(cx);
        }
    })
    .detach();
}

/// `billingAvailable() || hasUnplacedGrants()` (grants are read by the billing
/// pages; the menu knows only the store's own answer)
fn billing_available() -> bool {
    BILLING.with(|b| b.get()).unwrap_or(false)
}

/// The first channel, in sidebar order, the person may invite to.
fn invite_channel(s: &AppState, server: &v0::Server) -> Option<String> {
    s.store
        .server_layout(server)
        .into_iter()
        .flat_map(|(_, list)| list)
        .find(|c| perm::channel(s, c, P::InviteOthers))
}

/// The ticket this person has open in the server, if any.
fn my_ticket(s: &AppState, server: &v0::Server) -> Option<String> {
    let me = s.store.me.as_deref()?;
    server
        .channels
        .iter()
        .find_map(|c| match s.store.channels.get(c) {
            Some(v0::Channel::TextChannel {
                id,
                ticket: Some(tk),
                ..
            }) if tk.opener == me && !tk.closed => Some(id.clone()),
            _ => None,
        })
}

fn go_channel(state: &Entity<AppState>, server: &str, channel: &str, cx: &mut App) {
    let route = Route::Channel {
        server: server.to_owned(),
        channel: channel.to_owned(),
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// `openTicket`: go to the open one, ask the kind first, or open one.
fn open_ticket(state: &Entity<AppState>, server: &str, window: &mut Window, cx: &mut App) {
    let s = state.read(cx);
    let Some(sv) = s.store.servers.get(server).cloned() else {
        return;
    };
    if let Some(ticket) = my_ticket(s, &sv) {
        go_channel(state, server, &ticket, cx);
        return;
    }
    if sv.tickets.as_ref().is_some_and(|tk| !tk.types.is_empty()) {
        hooks::open(
            Dialog::OpenTicket {
                server: server.to_owned(),
            },
            window,
            cx,
            state,
        );
        return;
    }
    let Some(api) = s.api.clone() else { return };
    let (st, sid) = (state.downgrade(), server.to_owned());
    let id = sid.clone();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move {
            api.open_server_ticket_as::<v0::Channel>(&id, &serde_json::json!({}))
                .await
        })
        .await;
        let _ = st.update(cx, |s, cx| match result {
            Ok(Ok(channel)) => {
                let id = channel.id().to_owned();
                s.store.channels.insert(id.clone(), channel);
                s.navigate(
                    Route::Channel {
                        server: sid,
                        channel: id,
                    },
                    cx,
                );
            }
            Ok(Err(e)) => s.show_error(crate::errors::error_text(&e), cx),
            Err(e) => s.show_error(e.to_string(), cx),
        });
    })
    .detach();
}

fn entries(
    state: &Entity<AppState>,
    server_id: &str,
    open_server_info: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    cx: &mut App,
) -> Vec<Entry> {
    let app_entries = crate::ui::pages::applications::apply::menu_entries(state, server_id, cx);
    let s = state.read(cx);
    let Some(server) = s.store.servers.get(server_id).cloned() else {
        return vec![];
    };
    let id = server.id.clone();
    let mut out: Vec<Entry> = Vec::new();

    let invite_others = server
        .channels
        .iter()
        .any(|c| perm::channel(s, c, P::InviteOthers));
    let edit_identity =
        perm::server(s, &id, P::ChangeNickname) || perm::server(s, &id, P::ChangeAvatar);
    let server_settings = perm::can_open_server_settings(s, &id);
    let owner_self = perm::is_owner(s, &id);
    let me = s.store.me.clone().unwrap_or_default();

    if let Some(info) = open_server_info.clone() {
        out.push(
            Item::new("server-info", t("Server info").into_owned())
                .icon("info")
                .on(move |w, cx| info(w, cx))
                .into(),
        );
        out.push(Entry::Divider);
    }

    if unread::server_has_news(s, &id, cx) {
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("mark-read", t("Mark as read").into_owned())
                .icon("mark_chat_read")
                .on(move |_, cx| st.update(cx, |s, cx| s.ack_server(&sid, cx)))
                .into(),
        );
        out.push(Entry::Divider);
    }

    // roles by interest: change your answers any time
    if server
        .lobby
        .as_ref()
        .is_some_and(|l| l.onboarding.iter().any(|q| !q.options.is_empty()))
    {
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("interests", t("Your interests").into_owned())
                .icon("smiley")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::Interests {
                            server: sid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    if billing_available() {
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("wings", t("Give Wings").into_owned())
                .icon("feather")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::SuperchargeServer {
                            server: sid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        if perm::server(s, &id, P::ManageServer) {
            let (st, sid) = (state.clone(), id.clone());
            out.push(
                Item::new("promote", t("Promote on Discover").into_owned())
                    .icon("campaign")
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::PromoteServer {
                                server: sid.clone(),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
        out.push(Entry::Divider);
    }

    match prefs::server_mute(cx, &id) {
        Some(mute) => {
            let (st, sid) = (state.clone(), id.clone());
            let mut item = Item::new("unmute-server", t("Unmute server").into_owned())
                .icon("bell-ringing")
                .on(move |_, cx| prefs::set_server_mute(&st, &sid, None, cx));
            if let Some(text) = muted_until(&mute) {
                item = item.sub(text);
            }
            out.push(item.into());
        }
        None => {
            let (st, sid) = (state.clone(), id.clone());
            let row = Item::new("mute-server", t("Mute server").into_owned())
                .icon("bell-slash")
                .on(move |_, cx| prefs::set_server_mute(&st, &sid, Some(Mute::default()), cx));
            let children = mute_lengths()
                .into_iter()
                .enumerate()
                .map(|(i, (min, label))| {
                    let (st, sid) = (state.clone(), id.clone());
                    Item::new(SharedString::from(format!("mute-{i}")), label)
                        .on(move |_, cx| {
                            let until = min.map(|m| prefs::now_ms() + m * 60_000);
                            prefs::set_server_mute(&st, &sid, Some(Mute { until }), cx)
                        })
                        .into()
                })
                .collect();
            out.push(Entry::Sub(row, children));
        }
    }

    // Add to folder: a click makes a new folder with this server (desktop
    // with a mouse, as on the web)
    {
        let (st, sid) = (state.clone(), id.clone());
        let row = Item::new("add-to-folder", t("Add to folder").into_owned())
            .icon("folder")
            .on(move |_, cx| {
                prefs::create_folder(&st, t("New folder").into_owned(), vec![sid.clone()], cx);
            });
        let mut children: Vec<Entry> = prefs::folders(cx)
            .into_iter()
            .map(|folder| {
                let (st, sid, fid) = (state.clone(), id.clone(), folder.id.clone());
                let name = if folder.name.is_empty() {
                    t("Unnamed folder").into_owned()
                } else {
                    folder.name.clone()
                };
                Item::new(SharedString::from(format!("folder-{}", folder.id)), name)
                    .on(move |_, cx| prefs::add_to_folder(&st, &fid, &sid, cx))
                    .into()
            })
            .collect();
        let (st, sid) = (state.clone(), id.clone());
        children.push(
            Item::new("new-folder", t("New folder").into_owned())
                .icon("create_new_folder")
                .on(move |_, cx| {
                    prefs::create_folder(&st, t("New folder").into_owned(), vec![sid.clone()], cx);
                })
                .into(),
        );
        out.push(Entry::Sub(row, children));
    }

    if prefs::folder_of(cx, &id).is_some() {
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("remove-from-folder", t("Remove from folder").into_owned())
                .icon("folder_off")
                .on(move |_, cx| prefs::remove_from_folder(&st, &sid, cx))
                .into(),
        );
    }

    out.push(Entry::Divider);

    // Notifications
    {
        let own = prefs::server_level(cx, &id);
        let default_all = server
            .default_notifications
            .as_ref()
            .is_some_and(|d| format!("{d:?}") == "All");
        let level = |key: &'static str,
                     value: Option<&'static str>,
                     label: String,
                     icon: Option<&'static str>| {
            let (st, sid) = (state.clone(), id.clone());
            let on = own.as_deref() == value;
            let mut item = Item::new(key, label)
                .action(if on {
                    "radio_button_checked"
                } else {
                    "radio_button_unchecked"
                })
                .on(move |_, cx| prefs::set_server_level(&st, &sid, value, cx));
            if let Some(i) = icon {
                item = item.icon(i);
            }
            item
        };
        let mut children: Vec<Entry> = vec![
            level(
                "level-default",
                None,
                t("Server default").into_owned(),
                None,
            )
            .sub(
                if default_all {
                    t("All messages")
                } else {
                    t("Mentions only")
                }
                .into_owned(),
            )
            .into(),
            level(
                "level-all",
                Some("all"),
                t("All messages").into_owned(),
                Some("notifications_active"),
            )
            .into(),
            level(
                "level-mention",
                Some("mention"),
                t("Mentions only").into_owned(),
                Some("alternate_email"),
            )
            .into(),
            level(
                "level-none",
                Some("none"),
                t("None").into_owned(),
                Some("notifications_off"),
            )
            .into(),
            Entry::Divider,
        ];
        children.extend(suppress_entries(state, &id, None, cx));
        out.push(Entry::Sub(
            Item::new("notifications", t("Notifications").into_owned())
                .icon("notification_settings"),
            children,
        ));
    }
    out.push(Entry::Divider);

    if server.tickets.as_ref().is_some_and(|tk| tk.enabled) {
        let label = if my_ticket(s, &server).is_some() {
            t("Your ticket").into_owned()
        } else {
            server
                .tickets
                .as_ref()
                .and_then(|tk| tk.label.clone())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| t("Open a ticket").into_owned())
        };
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("ticket-entry", label)
                .icon("ticket")
                .on(move |w, cx| open_ticket(&st, &sid, w, cx))
                .into(),
        );
        out.push(Entry::Divider);
    }

    // ApplicationMenuItems (server applications)
    out.extend(app_entries);

    if invite_others {
        let st = state.clone();
        let channel = invite_channel(s, &server);
        out.push(
            Item::new("create-invite", t("Create invite").into_owned())
                .icon("person_add")
                .on(move |w, cx| {
                    if let Some(c) = &channel {
                        hooks::open(Dialog::CreateInvite { channel: c.clone() }, w, cx, &st);
                    }
                })
                .into(),
        );
    }
    out.extend(super::server_sidebar::entries(state, &id, cx));
    if edit_identity {
        let (st, sid, me) = (state.clone(), id.clone(), me.clone());
        out.push(
            Item::new("edit-identity", t("Edit your identity").into_owned())
                .icon("user-edit")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::ServerIdentity {
                            server: sid.clone(),
                            user: me.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }
    if server_settings {
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("server-settings", t("Open server settings").into_owned())
                .icon("settings")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::ServerSettings {
                            server: sid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }
    // the owner neither reports nor leaves their own server
    if !owner_self {
        if invite_others || edit_identity || server_settings {
            out.push(Entry::Divider);
        }
        let (st, sid, name) = (state.clone(), id.clone(), server.name.clone());
        out.push(
            Item::new("report-server", t("Report server").into_owned())
                .icon("report")
                .destructive()
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::ReportContent {
                            kind: "Server",
                            id: sid.clone(),
                            message: None,
                            label: Some(name.clone()),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        let (st, sid) = (state.clone(), id.clone());
        out.push(
            Item::new("leave-server", t("Leave server").into_owned())
                .icon("logout")
                .destructive()
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::LeaveServer {
                            server: sid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }

    if prefs::copy_id() {
        let sid = id.clone();
        out.push(
            Item::new("copy-id", t("Copy server ID").into_owned())
                .icon("badge")
                .on(move |_, cx| copy(cx, sid.clone()))
                .into(),
        );
    }
    out
}

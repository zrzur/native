//! `CategoryContextMenu.tsx`: the menu of a category title in a server's
//! channel list.

use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, Window};
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::{Build, Entry, Item, Menu, copy, open_at, perm, prefs, unread};
use crate::state::AppState;

/// Opens it at `at`. `channels` are the category's channels as the list
/// shows them; `category` is the stored category id, or the list's own id
/// for the built-in groups (`"default"`), which have nothing to set up.
pub fn open_category_menu(
    state: &Entity<AppState>,
    server: &str,
    category: &str,
    channels: Vec<String>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    let (st, sid, cid) = (state.clone(), server.to_owned(), category.to_owned());
    let build: Build = Rc::new(move |_, cx| Menu::new(entries(&st, &sid, &cid, &channels, cx)));
    open_at(at, Some(state), build, window, cx);
}

fn entries(
    state: &Entity<AppState>,
    server: &str,
    category: &str,
    channels: &[String],
    cx: &App,
) -> Vec<Entry> {
    let s = state.read(cx);
    let mut out = Vec::new();
    let has_unread = channels.iter().any(|c| unread::channel_has_news(s, c, cx));
    // a category saved on the server (not the built-in groups)
    let stored = category != "default"
        && s.store
            .servers
            .get(server)
            .and_then(|sv| sv.categories.as_ref())
            .is_some_and(|cs| cs.iter().any(|c| c.id == category));

    if has_unread {
        let (st, list) = (state.clone(), channels.to_vec());
        out.push(
            Item::new("mark-read", t("Mark as read").into_owned())
                .icon("mark_chat_read")
                .on(move |_, cx| {
                    st.update(cx, |s, cx| {
                        for c in &list {
                            if s.store.is_unread(c) || s.store.mention_count(c) > 0 {
                                s.ack_channel(c, cx);
                            }
                        }
                    })
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    if perm::server(s, server, P::ManageChannel) {
        let (st, sid, cid) = (state.clone(), server.to_owned(), category.to_owned());
        let category_id = if stored { Some(cid) } else { None };
        out.push(
            Item::new("create-channel", t("Create channel").into_owned())
                .icon("plus")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::CreateChannel {
                            server: sid.clone(),
                            category: category_id.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        let (st, sid) = (state.clone(), server.to_owned());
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
    }

    if stored
        && (perm::server(s, server, P::ManageChannel)
            || perm::server(s, server, P::ManagePermissions))
    {
        let (st, sid, cid) = (state.clone(), server.to_owned(), category.to_owned());
        out.push(
            Item::new("category-settings", t("Category settings").into_owned())
                .icon("settings")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::CategorySettings {
                            server: sid.clone(),
                            category: cid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }
    if stored && perm::server(s, server, P::ManageChannel) {
        out.push(Entry::Divider);
        let (st, sid, cid) = (state.clone(), server.to_owned(), category.to_owned());
        out.push(
            Item::new("delete-category", t("Delete category").into_owned())
                .icon("delete")
                .destructive()
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::DeleteCategory {
                            server: sid.clone(),
                            category: cid.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }
    if stored && prefs::copy_id() {
        out.push(Entry::Divider);
        let cid = category.to_owned();
        out.push(
            Item::new("copy-id", t("Copy category ID").into_owned())
                .icon("badge")
                .on(move |_, cx| copy(cx, cid.clone()))
                .into(),
        );
    }
    out
}

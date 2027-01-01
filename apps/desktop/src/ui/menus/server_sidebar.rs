//! `ServerSidebarContextMenu.tsx`: the menu of the empty part of a server's
//! channel list.

use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, Window};
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::{Build, Entry, Item, Menu, open_at, perm};
use crate::state::AppState;

/// Opens it at `at` (a right click on the list's background).
pub fn open_server_sidebar_menu(
    state: &Entity<AppState>,
    server: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (st, id) = (state.clone(), server.to_owned());
    let build: Build = Rc::new(move |_, cx| Menu::new(entries(&st, &id, cx)));
    open_at(at, Some(state), build, window, cx);
}

/// "Create channel" and "Create category", for who may; the server's own
/// menu shows them too.
pub(super) fn entries(state: &Entity<AppState>, server: &str, cx: &App) -> Vec<Entry> {
    let s = state.read(cx);
    let mut out = Vec::new();
    if perm::server(s, server, P::ManageChannel) {
        let (st, sid) = (state.clone(), server.to_owned());
        out.push(
            Item::new("create-channel", t("Create channel").into_owned())
                .icon("plus")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::CreateChannel {
                            server: sid.clone(),
                            category: None,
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
    out
}

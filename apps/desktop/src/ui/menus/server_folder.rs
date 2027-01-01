//! `ServerFolderContextMenu.tsx`: the menu of a folder on the server rail.

use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, Window};
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::{Build, Entry, Item, Menu, open_at, prefs};
use crate::state::AppState;

/// Opens it at `at` (a right click on the folder).
pub fn open_server_folder_menu(
    state: &Entity<AppState>,
    folder: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    let (st, id) = (state.clone(), folder.to_owned());
    let build: Build = Rc::new(move |_, _| Menu::new(entries(&st, &id)));
    open_at(at, Some(state), build, window, cx);
}

fn entries(state: &Entity<AppState>, folder: &str) -> Vec<Entry> {
    let (st, fid) = (state.clone(), folder.to_owned());
    let (st2, fid2) = (state.clone(), folder.to_owned());
    vec![
        Item::new("edit-folder", t("Edit folder").into_owned())
            .icon("drive_file_rename_outline")
            .on(move |w, cx| {
                hooks::open(
                    Dialog::EditServerFolder {
                        folder: fid.clone(),
                    },
                    w,
                    cx,
                    &st,
                )
            })
            .into(),
        Entry::Divider,
        Item::new("delete-folder", t("Delete folder").into_owned())
            .icon("delete")
            .destructive()
            .on(move |_, cx| prefs::delete_folder(&st2, &fid2, cx))
            .into(),
    ]
}

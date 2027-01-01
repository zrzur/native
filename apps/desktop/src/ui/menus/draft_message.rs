//! `DraftMessageContextMenu.tsx`: the menu of a message still being sent,
//! or that failed (the outbox).

use std::rc::Rc;

use gpui::{App, Entity, Pixels, Point, Window};
use zrzur_i18n::t;

use super::{Build, Entry, Item, Menu, copy, open_at};
use crate::state::AppState;

/// Opens it at `at` for the outbox entry `nonce` in `channel`. Nothing opens
/// while it is still sending.
pub fn open_draft_message_menu(
    state: &Entity<AppState>,
    channel: &str,
    nonce: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (st, c, n) = (state.clone(), channel.to_owned(), nonce.to_owned());
    let build: Build = Rc::new(move |_, cx| Menu::new(entries(&st, &c, &n, cx)));
    open_at(at, Some(state), build, window, cx);
}

fn entries(state: &Entity<AppState>, channel: &str, nonce: &str, cx: &App) -> Vec<Entry> {
    let s = state.read(cx);
    let Some(draft) = s.pending_in(channel).find(|p| p.nonce == nonce) else {
        return vec![];
    };
    // `status !== "sending"`: failed or not sent yet
    if draft.status == zrzur_core::outbox::Status::Sending {
        return vec![];
    }
    let content = draft.content.clone();
    let mut out = Vec::new();
    let (st, n) = (state.clone(), nonce.to_owned());
    out.push(
        Item::new("retry", t("Retry sending").into_owned())
            .icon("refresh")
            .on(move |_, cx| st.update(cx, |s, cx| s.retry(&n, cx)))
            .into(),
    );
    if !content.is_empty() {
        out.push(
            Item::new("copy-text", t("Copy text").into_owned())
                .icon("content_copy")
                .on(move |_, cx| copy(cx, content.clone()))
                .into(),
        );
    }
    out.push(Entry::Divider);
    let (st, n) = (state.clone(), nonce.to_owned());
    out.push(
        Item::new("delete", t("Delete message").into_owned())
            .icon("delete")
            .destructive()
            .on(move |_, cx| st.update(cx, |s, cx| s.discard(&n, cx)))
            .into(),
    );
    out
}

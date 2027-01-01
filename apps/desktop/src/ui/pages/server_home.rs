//! (lane pagesx) `src/interface/ServerHome.tsx`: `/server/:server` with no
//! channel in the address. A server with a lobby opens on it, else on its
//! first channel; a server without channels shows the empty state, with
//! "Create channel" for those who may.

use gpui::{App, Entity, IntoElement, ParentElement, Styled, Window, div};
use zrzur_core::permissions::{Permission, Perms};
use zrzur_i18n::t;

use crate::state::{AppState, Route};
use crate::ui::home_kit::tok;
use crate::ui::kit::button::Button;
use crate::ui::kit::empty_state::{EmptyArt, EmptyState};

pub fn render(
    state: &Entity<AppState>,
    server: &str,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let s = state.read(cx);
    let lobby = super::lobby::lobby_row_shown(s, server);
    let first = s.first_text_channel(server);
    let known = s.store.servers.contains_key(server);
    if !known || lobby || first.is_some() {
        // `Navigate`: done after this frame
        let (st, sv) = (state.clone(), server.to_owned());
        window.defer(cx, move |_, cx| {
            st.update(cx, |s, cx| {
                if !matches!(&s.route, Route::Server(id) if *id == sv) {
                    return;
                }
                let route = if !s.store.servers.contains_key(&sv) {
                    Route::Home
                } else if super::lobby::lobby_row_shown(s, &sv) {
                    Route::Lobby { server: sv.clone() }
                } else if let Some(channel) = s.first_text_channel(&sv) {
                    Route::Channel {
                        server: sv.clone(),
                        channel,
                    }
                } else {
                    return;
                };
                s.navigate(route, cx);
            })
        });
        return div().size_full().bg(tok::bg_page()).into_any_element();
    }
    let manage = Perms::new(&s.store).can_in_server(server, Permission::ManageChannel);
    let mut empty = EmptyState::new(
        EmptyArt::Chats,
        t("This server has no channels yet").into_owned(),
    )
    .description(
        if manage {
            t("Create a channel so members have a place to talk.")
        } else {
            t("Channels you can see will show up here once they are added.")
        }
        .into_owned(),
    );
    if manage {
        let (st, sv) = (state.clone(), server.to_owned());
        empty = empty.action(
            Button::new("server-home-create")
                .label(t("Create channel"))
                .on_click(move |_, window, cx| {
                    crate::ui::modals::create_channel(window, cx, &st, &sv, None);
                }),
        );
    }
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tok::bg_page())
        .child(empty)
        .into_any_element()
}

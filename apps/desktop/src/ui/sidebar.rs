//! The second column: direct messages at home, the server's channels with
//! its categories elsewhere, and the person's own panel at the bottom
//! (the web's `HomeSidebar`, `ServerSidebar` and `UserPanel`).

use gpui::{
    App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::avatar::{avatar, initials, presence_of, user_avatar};
use super::colors;
use crate::state::{AppState, Route};
use crate::theme::{Palette, sizes};

pub fn render(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let p = colors(cx);
    let s = state.read(cx);
    let body = match s.current_server() {
        Some(server) => server_list(state, server, cx).into_any_element(),
        None => home_list(state, cx).into_any_element(),
    };
    v_flex()
        .w(px(sizes::SIDEBAR))
        .h_full()
        .flex_none()
        .bg(p.bg_sidebar)
        .child(div().flex_1().min_h_0().child(body))
        .child(user_panel(state, cx))
}

fn header(p: &Palette, child: impl IntoElement) -> impl IntoElement {
    h_flex()
        .h(px(sizes::HEADER))
        .flex_none()
        .px_4()
        .border_b_1()
        .border_color(p.border_soft)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.header_primary)
        .child(child)
}

fn home_list(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let p = colors(cx);
    let s = state.read(cx);
    let mut list = v_flex().id("home-list").flex_1().overflow_y_scroll().px_2().py_2().gap_0p5();

    let friends_selected = matches!(s.route, Route::Friends);
    let st = state.clone();
    let requests = s.store.incoming_requests().len();
    list = list.child(
        row(&p, "friends", friends_selected, false)
            .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Friends, cx)))
            .child(Icon::new(IconName::User).size(px(20.)))
            .child(div().flex_1().child(t("Friends").into_owned()))
            .when(requests > 0, |d| d.child(count_badge(&p, requests))),
    );

    list = list.child(
        div()
            .pt_4()
            .pb_1()
            .px_2()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_muted)
            .child(t("Direct messages").into_owned().to_uppercase()),
    );

    for channel in s.store.conversations() {
        let (id, name, icon, presence) = match channel {
            v0::Channel::SavedMessages { id, .. } => {
                (id.clone(), t("Saved Notes").into_owned(), s.store.me.as_deref().and_then(|me| user_avatar(s, me, None)), None)
            }
            v0::Channel::DirectMessage { id, .. } => {
                let partner = s.store.dm_partner(channel);
                let name = partner.map(|u| s.store.display_name(&u.id, None)).unwrap_or_default();
                let icon = partner.and_then(|u| user_avatar(s, &u.id, None));
                (id.clone(), name, icon, Some(presence_of(&p, partner)))
            }
            v0::Channel::Group { id, name, icon, .. } => {
                (id.clone(), name.clone(), icon.as_ref().and_then(|f| super::avatar::file_url(s, f)), None)
            }
            v0::Channel::TextChannel { .. } => continue,
        };
        let selected = matches!(&s.route, Route::Conversation(c) if *c == id);
        let unread = s.store.is_unread(&id);
        let mentions = s.store.mention_count(&id);
        let st = state.clone();
        let open = id.clone();
        list = list.child(
            row(&p, id, selected, unread)
                .h(px(42.))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Conversation(open.clone()), cx)))
                .child(avatar(icon, 32., &p, presence))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .when(mentions > 0, |d| d.child(count_badge(&p, mentions))),
        );
    }
    v_flex().size_full().child(header(&p, div().text_sm().child(t("Direct messages").into_owned()))).child(list)
}

fn server_list(state: &Entity<AppState>, server_id: &str, cx: &App) -> impl IntoElement {
    let p = colors(cx);
    let s = state.read(cx);
    let Some(server) = s.store.servers.get(server_id) else { return v_flex().into_any_element() };
    let current = s.current_channel();
    let mut list = v_flex().id("channel-list").flex_1().overflow_y_scroll().px_2().py_2().gap_0p5();

    for (category, channels) in s.store.server_layout(server) {
        if let Some((_, title)) = &category {
            list = list.child(
                div()
                    .pt_4()
                    .pb_1()
                    .px_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_muted)
                    .child(title.to_uppercase()),
            );
        }
        for id in channels {
            let Some(v0::Channel::TextChannel { name, voice, parent, .. }) = s.store.channels.get(&id) else { continue };
            if parent.is_some() {
                continue; // threads are shown inside their channel
            }
            let selected = current.as_deref() == Some(id.as_str());
            let unread = s.store.is_unread(&id);
            let mentions = s.store.mention_count(&id);
            let icon = if voice.is_some() { Icon::new(L::Volume2) } else { Icon::new(L::Hash) };
            let st = state.clone();
            let route = Route::Channel { server: server_id.to_owned(), channel: id.clone() };
            list = list.child(
                row(&p, id.clone(), selected, unread)
                    .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(route.clone(), cx)))
                    .child(icon.size(px(18.)).text_color(p.fg_muted))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .when(mentions > 0, |d| d.child(count_badge(&p, mentions))),
            );
        }
    }
    v_flex()
        .size_full()
        .child(header(&p, div().truncate().child(server.name.clone())))
        .child(list)
        .into_any_element()
}

fn row(p: &Palette, id: impl Into<gpui::ElementId>, selected: bool, unread: bool) -> gpui::Stateful<gpui::Div> {
    let hover = p.hover;
    h_flex()
        .id(id.into())
        .h(px(34.))
        .px_2()
        .gap_2()
        .rounded(px(6.))
        .cursor_pointer()
        .text_sm()
        .when(selected, |d| d.bg(p.selected).text_color(p.header_primary))
        .when(!selected && unread, |d| d.text_color(p.header_primary).font_weight(FontWeight::SEMIBOLD))
        .when(!selected && !unread, |d| d.text_color(p.channels_default))
        .hover(move |d| d.bg(hover))
}

fn count_badge(p: &Palette, n: usize) -> impl IntoElement {
    div()
        .min_w(px(16.))
        .h(px(16.))
        .px_1()
        .rounded_full()
        .bg(p.mention_badge)
        .text_color(gpui::white())
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(if n > 99 { "99+".to_string() } else { n.to_string() })
}

fn user_panel(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let p = colors(cx);
    let s = state.read(cx);
    let me = s.store.me();
    let name = me.map(|u| s.store.display_name(&u.id, None)).unwrap_or_default();
    let tag = me.map(|u| format!("{}#{}", u.username, u.discriminator)).unwrap_or_default();
    let icon = me.and_then(|u| user_avatar(s, &u.id, None));
    let st = state.clone();
    h_flex()
        .h(px(56.))
        .flex_none()
        .px_2()
        .gap_2()
        .bg(p.bg_rail.opacity(0.6))
        .child(if icon.is_some() {
            avatar(icon, 32., &p, Some(presence_of(&p, me)))
        } else {
            div().child(initials(&name)).into_any_element()
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.header_primary).truncate().child(name))
                .child(div().text_xs().text_color(p.fg_muted).truncate().child(tag)),
        )
        .child(
            Button::new("sign-out")
                .ghost()
                .small()
                .icon(Icon::new(L::LogOut))
                .tooltip(t("Log out").into_owned())
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.sign_out(cx))),
        )
}

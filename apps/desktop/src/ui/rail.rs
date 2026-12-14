//! The server rail on the start side: home, then the servers in the
//! person's own order (synced `ordering` setting), with unread and mention
//! marks like the web's `ServerList`.

use gpui::prelude::*;
use gpui::{
    App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, IconName, tooltip::Tooltip, v_flex};
use zrzur_i18n::t;

use super::avatar::{file_url, initials};
use super::colors;
use crate::state::{AppState, Route};
use crate::theme::sizes;

pub fn render(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let p = colors(cx);
    let s = state.read(cx);
    let home_selected = matches!(s.route, Route::Friends | Route::Conversation(_));
    let current = s.current_server().map(str::to_owned);

    let mut list = v_flex().id("rail").w(px(sizes::RAIL)).h_full().flex_none().items_center().gap_2().py_3().bg(p.bg_rail).overflow_y_scroll();

    // Home (friends and direct messages).
    let home_state = state.clone();
    let dm_unread: usize = s.store.conversations().iter().map(|c| s.store.mention_count(channel_id(c))).sum();
    list = list.child(item(
        "home".into(),
        home_selected,
        false,
        dm_unread,
        div().size_full().flex().items_center().justify_center().bg(if home_selected { p.accent } else { p.boxed }).child(
            Icon::new(IconName::Inbox).size(px(22.)).text_color(if home_selected { gpui::white() } else { p.fg_secondary }),
        ),
        t("Home").into_owned(),
        move |cx| home_state.update(cx, |s, cx| s.navigate(Route::Friends, cx)),
        &p,
    ));
    list = list.child(div().w(px(32.)).h(px(2.)).rounded_full().bg(p.float_divider));

    for server in s.store.ordered_servers() {
        let id = server.id.clone();
        let selected = current.as_deref() == Some(id.as_str());
        let (unread, mentions) = s.store.server_unread(&id);
        let icon = match server.icon.as_ref().and_then(|f| file_url(s, f)) {
            Some(url) => gpui::img(SharedString::from(url)).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(if selected { p.accent } else { p.boxed })
                .text_color(p.fg_primary)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(initials(&server.name))
                .into_any_element(),
        };
        let st = state.clone();
        let open_id = id.clone();
        list = list.child(item(
            id.into(),
            selected,
            unread,
            mentions,
            icon,
            server.name.clone(),
            move |cx| st.update(cx, |s, cx| s.open_server(&open_id, cx)),
            &p,
        ));
    }
    list
}

fn channel_id(c: &zrzur_core::models::Channel) -> &str {
    use zrzur_core::models::Channel::*;
    match c {
        SavedMessages { id, .. } | DirectMessage { id, .. } | Group { id, .. } | TextChannel { id, .. } => id,
    }
}

#[allow(clippy::too_many_arguments)]
fn item(
    id: SharedString,
    selected: bool,
    unread: bool,
    mentions: usize,
    icon: impl IntoElement,
    name: String,
    on_click: impl Fn(&mut App) + 'static,
    p: &crate::theme::Palette,
) -> impl IntoElement {
    let size = sizes::RAIL_ICON;
    let pill_h = if selected { 40. } else if unread { 8. } else { 0. };
    let fg = p.fg_primary;
    let badge_bg = p.mention_badge;
    let ring = p.bg_rail;
    div()
        .relative()
        .w_full()
        .flex()
        .justify_center()
        // the pill on the start edge
        .child(
            div()
                .absolute()
                .left_0()
                .top(px((size - pill_h) / 2.))
                .w(px(4.))
                .h(px(pill_h))
                .rounded_r(px(4.))
                .bg(fg),
        )
        .child(
            div()
                .id(id)
                .size(px(size))
                .overflow_hidden()
                .rounded(px(if selected { 16. } else { 24. }))
                .hover(|d| d.rounded(px(16.)))
                .cursor_pointer()
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .on_click(move |_, _, cx| on_click(cx))
                .child(icon),
        )
        .when(mentions > 0, |d| {
            d.child(
                div()
                    .absolute()
                    .right(px(10.))
                    .bottom(px(-2.))
                    .min_w(px(18.))
                    .h(px(18.))
                    .px_1()
                    .rounded_full()
                    .border_2()
                    .border_color(ring)
                    .bg(badge_bg)
                    .text_color(gpui::white())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if mentions > 99 { "99+".to_string() } else { mentions.to_string() }),
            )
        })
}

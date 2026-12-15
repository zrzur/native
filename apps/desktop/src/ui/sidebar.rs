//! The second column (the web's `channels/HomeSidebar.tsx`,
//! `channels/ServerSidebar.tsx` and `channels/common.tsx` `sidebarBase`):
//! Home's navigation rows and conversations, or a server's header and its
//! channels by category. The rows are the web's `MenuButton`.

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::{h_flex, v_flex};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, Perms};
use zrzur_i18n::t;

use super::avatar::{avatar, presence_of, user_avatar};
use super::frame::{icon, tok};
use super::rail::DOCK_SPACE;
use crate::state::{AppState, Route};
use crate::theme::sizes;

/// `sidebarBase`: 260 wide, rounded where it meets the frame (top start,
/// 10 px), a hairline on its top and both sides, on `--z-bg-nav`; the lists
/// keep clear of the floating account card.
pub fn render(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let s = state.read(cx);
    let rtl = super::is_rtl();
    let body = match s.current_server() {
        Some(server) => server_list(state, server, cx).into_any_element(),
        None => home_list(state, cx).into_any_element(),
    };
    v_flex()
        .w(px(sizes::SIDEBAR))
        .h_full()
        .flex_none()
        // (lane screens) phones: `--layout-width-channel-sidebar: auto`, the
        // list takes the screen beside the rail
        .when(crate::ui::screens::phone(), |d| d.flex_1().min_w_0())
        .overflow_hidden()
        .bg(tok::bg_sidebar())
        .text_color(tok::fg_primary())
        .border_t_1()
        .border_l_1()
        .border_r_1()
        .border_color(tok::border_subtle())
        .when(!rtl, |d| d.rounded_tl(px(10.)))
        .when(rtl, |d| d.rounded_tr(px(10.)))
        .pb(px(DOCK_SPACE))
        .child(body)
}

/// `MenuButton`'s attention.
#[derive(Clone, Copy, PartialEq)]
pub enum Attention {
    Muted,
    Normal,
    Active,
    Selected,
}

/// The web's `MenuButton` (size "normal"): a 34 px row (`--z-row-height`),
/// 8 px in from the list and 8 px inside, 8 px between icon and text,
/// 15 px / 500, radius 8 (`--z-shape-chip`). The chosen row is filled with
/// `--z-nav-selected`, 600, with a small accent bar at its start. Icons take
/// `--z-nav-icon` (`--z-icon-hover` when chosen) unless `icon_follows_text`
/// (the channel glyphs, `SidebarIcon`: currentColor).
pub fn menu_button(
    id: impl Into<gpui::ElementId>,
    attention: Attention,
    icon_el: impl IntoElement,
    icon_follows_text: bool,
) -> gpui::Stateful<gpui::Div> {
    let id: gpui::ElementId = id.into();
    let group: SharedString = format!("mb:{id:?}").into();
    let rtl = super::is_rtl();
    let color = match attention {
        Attention::Muted => tok::fg_muted(),
        Attention::Normal => tok::fg_secondary(),
        Attention::Active | Attention::Selected => tok::fg_primary(),
    };
    let icon_color = match (icon_follows_text, attention) {
        (true, _) => None,
        (false, Attention::Selected) => Some(tok::icon_hover()),
        (false, _) => Some(tok::icon_muted()),
    };
    h_flex()
        .id(id)
        .group(group)
        .relative()
        .when(rtl, |d| d.flex_row_reverse())
        .flex_none()
        .h(px(sizes::ROW))
        .mx(px(8.))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(15.))
        .line_height(px(22.5))
        .font_weight(if attention == Attention::Selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .text_color(color)
        .when(attention == Attention::Selected, |d| {
            d.bg(tok::nav_selected()).child(
                div()
                    .absolute()
                    .top(px((sizes::ROW - 16.) / 2.))
                    .when(rtl, |d| d.right_0())
                    .when(!rtl, |d| d.left_0())
                    .w(px(3.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(tok::accent()),
            )
        })
        .when(attention == Attention::Normal, |d| d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary())))
        .when(matches!(attention, Attention::Muted | Attention::Active), |d| d.hover(|d| d.bg(tok::nav_hover())))
        .when(attention != Attention::Selected, |d| d.active(|d| d.bg(tok::nav_selected())))
        .child(match icon_color {
            Some(c) => div().flex_none().flex().text_color(c).child(icon_el).into_any_element(),
            None => div().flex_none().flex().child(icon_el).into_any_element(),
        })
}

/// `Unreads` at the end of a row: the mention count (0.85rem, the badge
/// colour) or the unread dot (0.4rem, `--z-unread`).
fn alert(mentions: usize) -> AnyElement {
    if mentions > 0 {
        div()
            .flex_none()
            .min_w(px(12.75))
            .h(px(12.75))
            .rounded_full()
            .bg(tok::mention_badge())
            .flex()
            .items_center()
            .justify_center()
            .text_color(gpui::white())
            .text_size(px(if mentions < 10 { 12.75 } else if mentions < 100 { 8.9 } else { 7. }))
            .line_height(px(12.75))
            .font_weight(FontWeight::SEMIBOLD)
            .child(if mentions > 99 { "99+".to_string() } else { mentions.to_string() })
            .into_any_element()
    } else {
        div().flex_none().size(px(6.)).rounded_full().bg(tok::unread()).into_any_element()
    }
}

/// The header over a list (`HomeSidebar` `Header` / `layout/Header`
/// secondary): 56 px, 16 px in, a hairline under it.
fn header() -> gpui::Div {
    h_flex()
        .flex_none()
        .when(super::is_rtl(), |d| d.flex_row_reverse())
        .h(px(sizes::HEADER))
        .px(px(16.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_sidebar())
        .text_color(tok::fg_primary())
}

/// The saved notes channel, when it exists.
fn saved_notes(s: &AppState) -> Option<String> {
    s.store.channels.values().find_map(|c| match c {
        v0::Channel::SavedMessages { id, .. } => Some(id.clone()),
        _ => None,
    })
}

/// `HomeSidebarWide`: Conversations; Home, Friends, Teams, Designs, Saved
/// notes; Direct messages and the conversations.
fn home_list(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let p = super::colors(cx);
    let s = state.read(cx);
    let attention = |selected: bool| if selected { Attention::Selected } else { Attention::Normal };
    let rtl = super::is_rtl();
    let title = move |text: String| div().flex_1().min_w_0().truncate().when(rtl, |d| d.text_right()).child(text);

    // List: a column, 4 px apart
    let mut list = v_flex().id("home-list").flex_1().min_h_0().overflow_y_scroll().pt(px(4.)).gap(px(4.));
    let spacer = || div().flex_none().h(px(5.));

    // Home (the web's /app page)
    let st = state.clone();
    list = list
        .child(
            menu_button("home-home", attention(matches!(s.route, Route::Home)), icon("house", 20.), false)
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
                .child(title(t("Home").into_owned())),
        )
        .child(spacer());

    // Friends, with the pending requests
    let requests = s.store.incoming_requests().len();
    let st = state.clone();
    list = list
        .child(
            menu_button("home-friends", attention(matches!(s.route, Route::Friends)), icon("users", 20.), false)
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Friends, cx)))
                .child(title(t("Friends").into_owned()))
                .when(requests > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .min_w(px(18.))
                            .h(px(16.))
                            .px(px(5.))
                            .rounded(px(8.))
                            .bg(tok::danger_strong())
                            .text_color(gpui::white())
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(requests.to_string()),
                    )
                }),
        )
        .child(spacer());

    // My events, when the node has server events
    if s.config.as_ref().is_some_and(|c| c.feature("server_events")) {
        let st = state.clone();
        list = list
            .child(
                menu_button("home-events", attention(matches!(s.route, Route::MyEvents)), icon("calendar", 20.), false)
                    .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::MyEvents, cx)))
                    .child(title(t("My events").into_owned())),
            )
            .child(spacer());
    }

    // Teams, when the server has them
    if s.config.as_ref().is_some_and(|c| c.feature("teams")) {
        list = list
            .child(
                menu_button("home-teams", attention(matches!(s.route, Route::Teams)), icon("users-three", 20.), false)
                    .on_click({
                        let st = state.clone();
                        move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Teams, cx))
                    })
                    .child(title(t("Teams").into_owned())),
            )
            .child(spacer());
    }

    list = list
        .child(
            menu_button("home-designs", attention(matches!(s.route, Route::Designs { .. })), icon("palette", 20.), false)
                .on_click({
                    let st = state.clone();
                    move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Designs { path: Vec::new() }, cx))
                })
                .child(title(t("Designs").into_owned())),
        )
        .child(spacer());

    // Saved notes
    let saved = saved_notes(s);
    let saved_selected = matches!((&s.route, &saved), (Route::Conversation(c), Some(id)) if c == id);
    let st = state.clone();
    list = list.child(
        menu_button("home-saved", attention(saved_selected), icon("notebook", 20.), false)
            .on_click(move |_, _, cx| super::requests::open_saved_notes(&st, cx))
            .child(title(t("Saved notes").into_owned())),
    );

    // Category: Direct messages, with "Create a new group"
    let st = state.clone();
    list = list.child(
        h_flex()
            .flex_none()
            .items_start()
            .justify_between()
            .when(rtl, |d| d.flex_row_reverse())
            .px(px(16.))
            .pt(px(16.))
            .pb(px(8.))
            .text_size(px(12.))
            .line_height(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_muted())
            .child(t("Direct messages").into_owned())
            .child(
                div()
                    .id("create-group")
                    .p(px(2.))
                    .pt(px(4.))
                    .flex()
                    .cursor_pointer()
                    .text_color(tok::icon_muted())
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Create a new group").into_owned()))
                    .on_click(move |_, window, cx| {
                        super::modals::create_group(window, cx, &st);
                    })
                    .child(icon("plus", 20.)),
            ),
    );

    let conversations: Vec<&v0::Channel> = s
        .store
        .conversations()
        .into_iter()
        .filter(|c| matches!(c, v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. }))
        .filter(|c| !super::requests::is_pending_request(s, c))
        .collect();
    // a conversation row by id (for Message requests and the Spam folder)
    let row = |id: &str| match s.store.channels.get(id) {
        Some(channel) => conversation(state, s, channel, &p),
        None => div().into_any_element(),
    };
    list = list.children(super::requests::message_requests_group(state, cx, row));
    if conversations.is_empty() {
        list = list.child(
            div()
                .flex_none()
                .px(px(18.))
                .py(px(4.))
                .text_size(px(12.))
                .line_height(px(20.4))
                .text_color(tok::fg_muted())
                // laid out in its own reading order (Arabic wraps right to left)
                .child(super::bidi_text::BidiText::new(
                    "dm-empty",
                    t("Your conversations will appear here. Start a group or find a friend to begin.").into_owned(),
                )),
        );
    }
    for channel in conversations {
        list = list.child(conversation(state, s, channel, &p));
    }
    list = list.children(super::requests::spam_folder(state, cx, row));

    v_flex()
        .size_full()
        .child(
            header()
                .text_size(px(16.))
                .line_height(px(sizes::HEADER))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("Conversations").into_owned()),
        )
        .child(list)
}

/// One conversation (`HomeSidebar` `Entry`): a 44 px row with the picture
/// (32), the name and the status line (12 px).
fn conversation(state: &Entity<AppState>, s: &AppState, channel: &v0::Channel, p: &crate::theme::Palette) -> AnyElement {
    let p = *p;
    let (id, name, url, presence, line, group) = match channel {
        v0::Channel::DirectMessage { id, .. } => {
            let partner = s.store.dm_partner(channel);
            let name = partner.map(|u| s.store.display_name(&u.id, None)).unwrap_or_default();
            let url = partner.and_then(|u| user_avatar(s, &u.id, None));
            let line = partner.map(|u| crate::ui::dir_text::auto_line(status_text(u)).to_string()).unwrap_or_default();
            (id.clone(), name, url, Some(presence_of(&p, partner)), line, false)
        }
        v0::Channel::Group { id, name, icon, recipients, .. } => {
            let url = icon.as_ref().and_then(|f| super::avatar::file_url(s, f));
            let line = super::tf("{0, plural, one {# member} other {# members}}", &[zrzur_i18n::Arg::Int(recipients.len() as i64)]);
            (id.clone(), name.clone(), url, None, line, true)
        }
        _ => return div().into_any_element(),
    };
    let active = matches!(&s.route, Route::Conversation(c) if *c == id);
    let unread = s.store.is_unread(&id);
    let mentions = s.store.mention_count(&id);
    let attention = if active { Attention::Selected } else if unread { Attention::Active } else { Attention::Normal };
    let st = state.clone();
    let open = id.clone();
    let (mst, mid) = (state.clone(), id.clone());
    let partner_id = if group { None } else { s.store.dm_partner(channel).map(|u| u.id.clone()) };
    // `isOfficialChannel`: a DM with an official account says so
    let official = !group && s.store.dm_partner(channel).is_some_and(|u| u.official);
    menu_button(SharedString::from(format!("conv:{id}")), attention, avatar(url, 32., &p, presence), true)
        .h(px(44.))
        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Conversation(open.clone()), cx)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .justify_center()
                .when(super::is_rtl(), |d| d.items_end())
                .child(
                    gpui_component::h_flex()
                        .min_w_0()
                        .gap(px(4.))
                        .when(super::is_rtl(), |d| d.flex_row_reverse())
                        .child(div().min_w_0().truncate().child(crate::ui::dir_text::auto_one(&name)))
                        .when(official, |d| d.child(crate::ui::profile::official_label())),
                )
                .when(!line.is_empty(), |d| {
                    d.child(div().truncate().text_size(px(12.)).line_height(px(18.)).font_weight(FontWeight::NORMAL).child(line))
                }),
        )
        .when(!active && unread, |d| d.child(alert(mentions)))
        // DM: the person's menu for this row; group: the channel's menu
        .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
            if group {
                super::menus::open_channel_menu(&mst, &mid, ev.position, window, cx);
            } else if let Some(user) = partner_id.clone() {
                let target = super::menus::UserMenuTarget { user, channel: Some(mid.clone()), ..Default::default() };
                super::menus::open_user_menu(&mst, target, ev.position, window, cx);
            }
        })
        .into_any_element()
}

/// A person's status line: their own text, else their presence.
pub fn status_text(u: &v0::User) -> String {
    if let Some(text) = u.status.as_ref().and_then(|s| s.text.clone()).filter(|t| !t.is_empty()) {
        return text;
    }
    let presence = u.status.as_ref().and_then(|s| s.presence.as_ref()).map(|p| format!("{p:?}"));
    match (u.online, presence.as_deref()) {
        (false, _) => t("Offline"),
        (true, Some("Busy")) => t("Busy"),
        (true, Some("Focus")) => t("Focus"),
        (true, Some("Idle")) => t("Idle"),
        (true, Some("Invisible")) => t("Offline"),
        (true, _) => t("Online"),
    }
    .into_owned()
}

/// `ServerSidebar`: the header (`ServerInfo`) and the channels by category.
fn server_list(state: &Entity<AppState>, server_id: &str, cx: &App) -> impl IntoElement {
    let s = state.read(cx);
    let rtl = super::is_rtl();
    let Some(server) = s.store.servers.get(server_id) else { return v_flex().into_any_element() };
    let current = s.current_channel();
    let perms = view_perms(s, server_id);
    let viewing = perms_view(server_id).is_some();
    let manage = perms.can_in_server(server_id, Permission::ManageChannel);
    let (sst, ssid) = (state.clone(), server_id.to_owned());
    let mut list = v_flex()
        .id("channel-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        // UnreadCallout (messages/unread_callout.rs)
        .track_scroll(&super::messages::unread_callout::handle(server_id))
        .mb(px(8.))
        // the empty part of the list: the server sidebar's menu
        .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
            super::menus::open_server_sidebar_menu(&sst, &ssid, ev.position, window, cx)
        });
    let columns = LIST_COLUMNS.with(std::cell::Cell::get).max(1);
    let mut sections: Vec<(usize, AnyElement)> = Vec::new();
    // the server's events, first row
    list = list.children(super::pages::events::events_link(state, server_id, cx));
    // (lane pagesx) `TournamentsLink`, then the Lobby, then `ServerStats`
    list = list.children(super::pages::server_rows::tournaments_link(state, server_id, cx));
    list = list.children(super::pages::lobby::lobby_link(state, server_id, cx));
    list = list.children(super::pages::lobby::rules_link(state, server_id, cx));
    list = list.children(super::pages::server_rows::server_stats(state, server_id, cx));

    for (category, channels) in s.store.server_layout(server) {
        let channels: Vec<String> = channels
            .into_iter()
            .filter(|id| matches!(s.store.channels.get(id), Some(v0::Channel::TextChannel { parent: None, .. })))
            // viewing as a role: only the channels that role can see
            .filter(|id| !viewing || perms.can(id, Permission::ViewChannel))
            .collect();
        if viewing && category.is_some() && channels.is_empty() {
            continue;
        }
        // CategorySection: 16 px above a titled one, 2 px above the server's own
        let mut section = v_flex().flex_none().gap(px(2.)).pt(px(if category.is_some() { 16. } else { 2. }));
        if category.is_none() && channels.is_empty() {
            continue;
        }
        // (lane voicex) its share of the columns' height
        let weight = channels.len() + 1;
        let mut pieces: Vec<AnyElement> = Vec::new();
        let top = if category.is_some() { 16. } else { 2. };
        // a titled category opens and closes (`layout` section state, open by
        // default); closed, it keeps the channels with news and the open one
        let open = match &category {
            Some((cat_id, _)) => crate::logic::stores().lock().layout.get_section_state(cat_id, true),
            None => true,
        };
        if let Some((cat_id, title)) = &category {
            let (st, sid, cid) = (state.clone(), server_id.to_owned(), cat_id.clone());
            let group: SharedString = format!("cat:{cat_id}").into();
            { let piece = (
                h_flex()
                    .group(group.clone())
                    .gap(px(4.))
                    .when(!rtl, |d| d.pr(px(8.)))
                    .when(rtl, |d| d.pl(px(8.)).flex_row_reverse())
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("cat-title:{cat_id}")))
                            .on_mouse_down(gpui::MouseButton::Right, {
                                let (st, sid, cid, list) = (state.clone(), server_id.to_owned(), cat_id.clone(), channels.clone());
                                move |ev, window, cx| {
                                    cx.stop_propagation();
                                    super::menus::open_category_menu(&st, &sid, &cid, list.clone(), ev.position, window, cx)
                                }
                            })
                            .flex_1()
                            .min_w_0()
                            .h(px(24.))
                            .pb(px(4.))
                            .when(!rtl, |d| d.pl(px(16.)).pr(px(8.)))
                            .when(rtl, |d| d.pr(px(16.)).pl(px(8.)))
                            .gap(px(2.))
                            .when(rtl, |d| d.flex_row_reverse())
                            .cursor_pointer()
                            .on_click({
                                let cid = cat_id.clone();
                                // useListToggle("channelList"): the leaving rows animate
                                // out first, the new ones in (when Animations are on)
                                move |_, _, cx| {
                                    let c = cid.clone();
                                    crate::ui::kit::presence::list_toggle(
                                        &format!("cat:{cid}"),
                                        crate::ui::kit::motion::MotionArea::ChannelList,
                                        open,
                                        move |_| {
                                            crate::logic::stores().lock().update("layout", |st| st.layout.toggle_section_state(&c, true));
                                        },
                                        cx,
                                    );
                                }
                            })
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_muted())
                            .hover(|d| d.text_color(tok::fg_primary()))
                            // the chevron points down while open, along the line when closed
                            // (lane motion: turns 90 degrees, --transitions-fast)
                            .child(crate::ui::kit::presence::tweened(
                                SharedString::from(format!("cat-chevron:{cat_id}")),
                                if open { 1. } else { 0. },
                                120,
                                crate::ui::kit::presence::Curve::Standard,
                                move |v| {
                                    let turn = std::f32::consts::FRAC_PI_2 * v * if rtl { -1. } else { 1. };
                                    icon(if rtl { "caret-left" } else { "caret-right" }, 12.)
                                        .transform(gpui::Transformation::rotate(gpui::radians(turn)))
                                        .into_any_element()
                                },
                            ))
                            .child(div().min_w_0().truncate().child(title.clone())),
                    )
                    .when(manage, |d| {
                        d.child(
                            tool_button(SharedString::from(format!("add-channel:{cat_id}")), "plus", t("Create channel").into_owned())
                                .opacity(0.)
                                .group_hover(group, |d| d.opacity(1.))
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    super::modals::create_channel(window, cx, &st, &sid, Some(cid.clone()));
                                }),
                        )
                    })
            ).into_any_element(); if columns > 1 { pieces.push(piece) } else { section = section.child(piece) } };
        }
        let toggle_key = category.as_ref().map(|(cid, _)| format!("cat:{cid}"));
        let mut moving = 0;
        for id in channels {
            let active = current.as_deref() == Some(id.as_str());
            let kept = active || s.store.is_unread(&id);
            if !open && !kept {
                continue;
            }
            let row = channel_entry(state, s, server_id, &id, active, cx);
            let row = super::messages::unread_callout::mark(&id, !active && s.store.is_unread(&id), s.store.mention_count(&id), row);
            match &toggle_key {
                Some(key) => {
                    let ix = moving;
                    if !kept {
                        moving += 1;
                    }
                    { let piece = (crate::ui::kit::presence::list_item(
                        div().child(row),
                        key,
                        crate::ui::kit::motion::MotionArea::ChannelList,
                        ix,
                        kept,
                        cx,
                    )).into_any_element(); if columns > 1 { pieces.push(piece) } else { section = section.child(piece) } };
                }
                None => { let piece = (row).into_any_element(); if columns > 1 { pieces.push(piece) } else { section = section.child(piece) } },
            }
        }
        if columns > 1 {
            // row by row, so a long category runs on in the next column
            let _ = (weight, section);
            for (i, piece) in pieces.into_iter().enumerate() {
                let piece = div().pb(px(2.)).when(i == 0, |d| d.pt(px(top))).child(piece);
                sections.push((1, piece.into_any_element()));
            }
        } else {
            list = list.child(section);
        }
    }
    // (lane voicex) Screen layout's channel-list part: the categories flow
    // down columns 230 px wide, 12 px apart (ScreenParts.tsx ListColumns)
    if columns > 1 && !sections.is_empty() {
        let total: usize = sections.iter().map(|(w, _)| *w).sum();
        let per = total.div_ceil(columns).max(1);
        let mut cols: Vec<gpui::Div> = Vec::new();
        let (mut current, mut filled) = (v_flex().flex_1().min_w_0(), 0usize);
        for (weight, section) in sections {
            if filled > 0 && filled + weight > per && cols.len() + 1 < columns {
                cols.push(std::mem::replace(&mut current, v_flex().flex_1().min_w_0()));
                filled = 0;
            }
            current = current.child(section);
            filled += weight;
        }
        cols.push(current);
        while cols.len() < columns {
            cols.push(v_flex().flex_1().min_w_0());
        }
        list = list.child(h_flex().w_full().items_start().gap(px(12.)).when(rtl, |d| d.flex_row_reverse()).children(cols));
    }

    // ServerInfo: the name and the arrow; a click on the row opens the
    // server's menu under it
    let name = server.name.clone();
    let (hst, hid) = (state.clone(), server_id.to_owned());
    v_flex()
        .size_full()
        .child(
            header().child(
                h_flex()
                    .id("server-header")
                    .group("server-header")
                    .on_mouse_down(gpui::MouseButton::Left, {
                        let (st, id) = (hst.clone(), hid.clone());
                        move |ev, window, cx| {
                            super::menus::open_server_menu(&st, &id, Some(server_info(&st, &id)), ev.position, window, cx)
                        }
                    })
                    .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                        super::menus::open_server_menu(&hst, &hid, Some(server_info(&hst, &hid)), ev.position, window, cx)
                    })
                    .flex_1()
                    .min_w_0()
                    .h(px(36.))
                    .py(px(3.))
                    .mx(px(-8.))
                    .px(px(8.))
                    .gap(px(6.))
                    .rounded(px(6.))
                    .justify_start()
                    .when(super::is_rtl(), |d| d.flex_row_reverse())
                    .cursor_pointer()
                    // `ServerStatusBadges` before the name, xs (16 px)
                    .children(crate::ui::profile::server_status_badges(server.flags as u32, 16., "server-sidebar"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(super::is_rtl(), |d| d.text_right())
                            .text_size(px(15.))
                            .line_height(px(22.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            // (lane setx) dir="auto", "…" on the end side (dir_text::auto_one)
                            .when(crate::ui::dir_text::has_arabic(&name), |d| d.flex().when(super::is_rtl(), |d| d.justify_end()))
                            .child(crate::ui::dir_text::auto_one(&name)),
                    )
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(tok::icon_neutral())
                            .group_hover("server-header", |d| d.text_color(tok::icon_hover()))
                            .child(icon("caret-down", 18.)),
                    ),
            ),
        )
        .children(view_as_banner(s, server_id))
        .child(
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .children(super::messages::unread_callout::callout(server_id, &super::colors(cx), cx)),
        )
        .into_any_element()
}

/// "View server as role" for this server, if it is on (the settings' view).
fn perms_view(server_id: &str) -> Option<zrzur_core::permissions::ViewAs> {
    super::settings::server::layout::view_as().filter(|v| v.server_id == server_id)
}

/// The permission calculator as the list shows the server: as the viewed
/// roles while "View server as role" is on, otherwise as yourself.
fn view_perms<'a>(s: &'a AppState, server_id: &str) -> Perms<'a> {
    Perms::new(&s.store).with_view(perms_view(server_id))
}

/// `ViewAsBanner`: which roles the server is shown as, and the way back.
fn view_as_banner(s: &AppState, server_id: &str) -> Option<AnyElement> {
    let view = perms_view(server_id)?;
    let server = s.store.servers.get(server_id)?;
    let rtl = super::is_rtl();
    let roles: Vec<(String, Option<gpui::Hsla>)> = view
        .role_ids
        .iter()
        .filter_map(|id| server.roles.get(id))
        .map(|r| (r.name.clone(), r.colour.as_deref().and_then(super::chat::css_colour)))
        .collect();
    let mut names = h_flex().flex_wrap().when(rtl, |d| d.flex_row_reverse());
    if roles.is_empty() {
        names = names.child(div().font_weight(FontWeight::BOLD).child("@everyone"));
    }
    let count = roles.len();
    for (i, (name, colour)) in roles.into_iter().enumerate() {
        let sep = if i + 1 < count { ", " } else { "" };
        names = names.child(
            div()
                .font_weight(FontWeight::BOLD)
                .when_some(colour, |d, c| d.text_color(c))
                .child(format!("{name}{sep}")),
        );
    }
    Some(
        h_flex()
            .flex_none()
            .gap(px(8.))
            .mx(px(8.))
            .mt(px(8.))
            .mb(px(4.))
            .py(px(8.))
            .px(px(10.))
            .rounded(px(10.))
            .bg(tok::accent().opacity(0.16))
            .text_color(tok::fg_primary())
            .text_size(px(13.))
            .line_height(px(18.))
            .when(rtl, |d| d.flex_row_reverse())
            .child(icon("eye", 18.))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .gap(px(4.))
                    .when(rtl, |d| d.flex_row_reverse())
                    .child(t("Viewing as").into_owned())
                    .child(names),
            )
            .child(
                div()
                    .id("view-as-exit")
                    .flex_none()
                    .rounded(px(8.))
                    .py(px(4.))
                    .px(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .text_color(gpui::white())
                    .bg(tok::accent())
                    .hover(|d| d.opacity(0.92))
                    .on_click(|_, window, _| {
                        super::settings::server::layout::clear_view_as();
                        window.refresh();
                    })
                    .child(t("Exit").into_owned()),
            )
            .into_any_element(),
    )
}

/// `ToolButtonBase`: 26 x 26, radius 6, `--z-fg-muted`; on hover the nav
/// hover fill and the primary colour. Icons 16.
fn tool_button(id: SharedString, glyph: &str, label: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(26.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(tok::fg_muted())
        .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .child(icon(glyph, 16.))
}

/// The channels of a server as the list shows them, top to bottom: a
/// closed category keeps only those with news and the open one (the web's
/// `visibleChannels`, for the channel and unread shortcuts).
pub fn visible_channels(s: &AppState, server_id: &str) -> Vec<String> {
    let Some(server) = s.store.servers.get(server_id) else { return Vec::new() };
    let current = s.current_channel();
    let perms = view_perms(s, server_id);
    let viewing = perms_view(server_id).is_some();
    let mut out = Vec::new();
    for (category, channels) in s.store.server_layout(server) {
        let open = match &category {
            Some((cat_id, _)) => crate::logic::stores().lock().layout.get_section_state(cat_id, true),
            None => true,
        };
        for id in channels {
            if !matches!(s.store.channels.get(&id), Some(v0::Channel::TextChannel { parent: None, .. })) {
                continue;
            }
            if viewing && !perms.can(&id, Permission::ViewChannel) {
                continue;
            }
            if open || s.store.is_unread(&id) || current.as_deref() == Some(id.as_str()) {
                out.push(id);
            }
        }
    }
    out
}

/// `VoiceOccupancy`: "count | limit" in two-digit cells (Discord's user
/// limit pill), or just the count while anyone is in; amber when full.
fn occupancy(count: usize, maximum: Option<usize>, rtl: bool) -> Option<AnyElement> {
    if maximum.is_none() && count == 0 {
        return None;
    }
    let full = maximum.is_some_and(|m| count >= m);
    let tip = if full {
        t("This voice channel is full.").into_owned()
    } else if let Some(m) = maximum {
        super::tf("{0} of {1} participants", &[zrzur_i18n::Arg::Int(count as i64), zrzur_i18n::Arg::Int(m as i64)])
    } else {
        t("Participants").into_owned()
    };
    let cell = |n: usize| div().px(px(5.)).child(format!("{n:02}"));
    Some(
        h_flex()
            .id("voice-occupancy")
            .flex_none()
            .h(px(18.))
            .rounded(px(6.))
            .overflow_hidden()
            .text_size(px(11.))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .border_1()
            .border_color(if full { tok::status_warning().opacity(0.45) } else { tok::border_subtle() })
            .text_color(if full { tok::status_warning() } else { tok::fg_secondary() })
            .bg(super::frame::mix(tok::fg_primary(), tok::bg_raised(), 0.08))
            .when(rtl, |d| d.flex_row_reverse())
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            .child(cell(count))
            .children(maximum.map(|m| {
                cell(m)
                    .h_full()
                    .flex()
                    .items_center()
                    .text_color(if full { tok::status_warning() } else { tok::fg_muted() })
                    .bg(super::frame::mix(tok::fg_primary(), tok::bg_frame(), 0.04))
                    .when(!rtl, |d| d.border_l_1())
                    .when(rtl, |d| d.border_r_1())
                    .border_color(tok::border_subtle())
            }))
            .into_any_element(),
    )
}

/// One channel (`ServerSidebar` `Entry` in a `ChannelRow`): the row, its
/// tools on hover and on the open channel, the people in a voice channel.
fn channel_entry(
    state: &Entity<AppState>,
    s: &AppState,
    server_id: &str,
    id: &str,
    active: bool,
    cx: &App,
) -> AnyElement {
    let Some(v0::Channel::TextChannel { name, voice, .. }) = s.store.channels.get(id) else {
        return div().into_any_element();
    };
    let is_voice = voice.is_some();
    let rtl = super::is_rtl();
    let perms = view_perms(s, server_id);
    let can_invite = perms.can(id, Permission::InviteOthers);
    let can_edit = perms.can(id, Permission::ManageChannel)
        || perms.can(id, Permission::ManagePermissions)
        || perms.can(id, Permission::ManageWebhooks);
    let tools = can_invite || can_edit;
    let unread = s.store.is_unread(id);
    let mentions = s.store.mention_count(id);
    let in_call = crate::voice::current_channel(cx).as_deref() == Some(id);
    let attention = if active {
        Attention::Selected
    } else if in_call || unread {
        Attention::Active
    } else {
        Attention::Normal
    };
    let glyph = if is_voice { "speaker-high" } else { "hash" };
    let group: SharedString = format!("ch:{id}").into();
    let st = state.clone();
    let route = Route::Channel { server: server_id.to_owned(), channel: id.to_owned() };
    let join = id.to_owned();
    let (mst, mid) = (state.clone(), id.to_owned());

    let row = menu_button(
        SharedString::from(format!("ch-row:{id}")),
        attention,
        div().when(in_call, |d| d.text_color(tok::presence_online())).child(icon(glyph, 20.)),
        true,
    )
    .mx_0()
    .on_click(move |_, _, cx| {
        st.update(cx, |s, cx| s.navigate(route.clone(), cx));
        if is_voice && crate::voice::current_channel(cx).as_deref() != Some(join.as_str()) {
            crate::voice::join(&st, &join, cx);
        }
    })
    // while the tools show, the name makes room for them
    .when(tools && active, |d| d.when(!rtl, |d| d.pr(px(64.))).when(rtl, |d| d.pl(px(64.))))
    .when(tools && !active, |d| {
        d.group_hover(group.clone(), |d| if rtl { d.pl(px(64.)) } else { d.pr(px(64.)) })
    })
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(rtl, |d| d.text_right())
            // (lane setx) dir="auto", "…" on the end side
            .when(crate::ui::dir_text::has_arabic(&name), |d| d.flex().when(rtl, |d| d.justify_end()))
            .child(crate::ui::dir_text::auto_one(&name)),
    )
    // VoiceOccupancy: the people in it, and the limit; the tools take its place
    .children(voice.as_ref().and_then(|info| {
        let count = s.store.voice.get(id).map(|l| l.len()).unwrap_or(0);
        occupancy(count, info.max_users.map(|m| m as usize).filter(|m| *m > 0), rtl).map(|pill| {
            div()
                .flex_none()
                .when(tools && active, |d| d.opacity(0.))
                // `hover-hide`: gone while the row is hovered
                .group_hover(group.clone(), |d| d.opacity(0.))
                .child(pill)
        })
    }))
    .when(!active && unread && mentions > 0, |d| d.child(div().group_hover(group.clone(), |d| d.opacity(0.)).child(alert(mentions))))
    .when(!active && unread && mentions == 0, |d| d.child(div().group_hover(group.clone(), |d| d.opacity(0.)).child(alert(0))))
    .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
        cx.stop_propagation();
        super::menus::open_channel_menu(&mst, &mid, ev.position, window, cx)
    });

    let tools_el = tools.then(|| {
        let (ist, ich) = (state.clone(), id.to_owned());
        let (est, ech) = (state.clone(), id.to_owned());
        h_flex()
            .absolute()
            .top_0()
            .h_full()
            .when(!rtl, |d| d.right(px(4.)))
            .when(rtl, |d| d.left(px(4.)))
            .gap(px(2.))
            .when(rtl, |d| d.flex_row_reverse())
            .when(!active, |d| d.opacity(0.).group_hover(group.clone(), |d| d.opacity(1.)))
            .when(can_invite, |d| {
                d.child(tool_button(SharedString::from(format!("ch-invite:{id}")), "user-plus", t("Create invite").into_owned()).on_click(
                    move |_, window, cx| {
                        cx.stop_propagation();
                        super::modals::create_invite(window, cx, &ist, &ich);
                    },
                ))
            })
            .when(can_edit, |d| {
                d.child(
                    tool_button(SharedString::from(format!("ch-settings:{id}")), "gear-six", t("Open channel settings").into_owned()).on_click(
                        move |_, _, cx| {
                            cx.stop_propagation();
                            let target = crate::state::SettingsTarget::Channel { channel: ech.clone(), page: "overview".into() };
                            est.update(cx, |s, cx| s.open_settings(target, cx));
                        },
                    ),
                )
            })
    });

    v_flex()
        .flex_none()
        .gap(px(4.))
        .child(div().group(group.clone()).relative().mx(px(8.)).child(row).children(tools_el))
        .children(if is_voice { super::voice_channel::sidebar_participants(state, id, cx) } else { None })
        .into_any_element()
}


/// The header's "Server info" (`ServerInfo.tsx` `openServerInfo`).
fn server_info(state: &Entity<AppState>, server: &str) -> std::rc::Rc<dyn Fn(&mut gpui::Window, &mut App)> {
    let (st, id) = (state.clone(), server.to_owned());
    std::rc::Rc::new(move |window, cx| {
        crate::ui::modals::server_manage::open_server_info(window, cx, &st, &id);
    })
}

thread_local! {
    /// (lane voicex) how many columns `server_list` flows its categories into
    static LIST_COLUMNS: std::cell::Cell<usize> = const { std::cell::Cell::new(1) };
}

/// (lane voicex) The channel list in as many 230 px columns as `width`
/// holds (Screen layout's channel-list part, ScreenParts.tsx `ListColumns`)
pub fn channel_list_columns(state: &Entity<AppState>, server: Option<&str>, width: f32, cx: &App) -> AnyElement {
    let columns = (((width - 24.) + 12.) / (230. + 12.)).floor().max(1.) as usize;
    LIST_COLUMNS.with(|c| c.set(columns));
    let list = channel_list(state, server, cx);
    LIST_COLUMNS.with(|c| c.set(1));
    list
}

/// (lane voicex) The channel list of `server` (Home's list without one),
/// for the split view's side and Screen layout's channel-list part.
pub fn channel_list(state: &Entity<AppState>, server: Option<&str>, cx: &App) -> AnyElement {
    match server {
        Some(server) => server_list(state, server, cx).into_any_element(),
        None => home_list(state, cx).into_any_element(),
    }
}

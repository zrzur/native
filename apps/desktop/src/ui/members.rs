//! The member list on the end side of a server channel, ported from the
//! web's `src/interface/channels/text/MemberSidebar.tsx` (`ServerMemberSidebar`,
//! `CategoryTitle`, `Member`), `memberRowLook.ts` and `design/MenuButton.tsx`
//! (`size normal`, `attention active|muted`): online people grouped under
//! their highest hoisted role, then offline. Rows are 44 px, as the web's
//! virtual list. The conversation view (`chat.rs`) places it under the
//! channel header, as the web's `TextChannel.tsx` does.

use gpui::{
    App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, px,
    prelude::FluentBuilder,
};
use gpui_component::{h_flex, v_flex};
use zrzur_i18n::t;

use super::avatar::{avatar, presence_of, user_avatar};
use super::chat::{icons, tokens};
use super::colors;
use crate::state::AppState;
use crate::theme::sizes;

/// Shell's slot beside the conversation. The member list now lives inside
/// the conversation view (under the header, like the web), so this draws
/// nothing; kept so the shell's call stays valid.
pub fn render(_state: &Entity<AppState>, _cx: &App) -> Option<gpui::Div> {
    None
}

/// One entry of the list: a category title or a member.
enum Item {
    Title(String, usize),
    Member(String, bool),
}

/// The member sidebar for the server on screen.
pub fn panel(state: &Entity<AppState>, cx: &App) -> Option<gpui::AnyElement> {
    let p = colors(cx);
    let rtl = super::is_rtl();
    let rows = rows(state, cx)?;
    let mut list = v_flex()
        .id("members")
        .w(px(sizes::MEMBERS))
        .h_full()
        .flex_none()
        .bg(p.bg_chat)
        .when(!rtl, |d| d.border_l_1())
        .when(rtl, |d| d.border_r_1())
        .border_color(tokens::border_subtle())
        .overflow_y_scroll();
    for row in rows {
        list = list.child(row);
    }
    Some(list.into_any_element())
}

/// (lane screens) The Members part of the Screen layout in columns: a wide
/// part fills its width (`membersClass`: `columnWidth 220px`, gap 12), the
/// columns filled one after the other, as CSS columns are.
pub fn panel_columns(state: &Entity<AppState>, width: f32, cx: &App) -> Option<gpui::AnyElement> {
    let rows = rows(state, cx)?;
    let n = (((width - 16.) + 12.) / (220. + 12.)).floor().max(1.) as usize;
    let per = rows.len().div_ceil(n).max(1);
    let rtl = super::is_rtl();
    let mut columns = h_flex().w_full().items_start().gap(px(12.)).when(rtl, |d| d.flex_row_reverse());
    let mut rows = rows.into_iter().peekable();
    while rows.peek().is_some() {
        let mut col = v_flex().flex_1().min_w_0();
        for row in rows.by_ref().take(per) {
            col = col.child(row);
        }
        columns = columns.child(col);
    }
    Some(div().id("members-columns").size_full().overflow_y_scroll().child(columns).into_any_element())
}

/// The rows of the member list: group titles and members.
fn rows(state: &Entity<AppState>, cx: &App) -> Option<Vec<gpui::AnyElement>> {
    let p = colors(cx);
    let s = state.read(cx);
    let server_id = s.current_server()?;
    s.current_channel()?;
    let server = s.store.servers.get(server_id)?;
    let rtl = super::is_rtl();

    // hoisted roles, highest first (lowest rank number)
    let mut hoisted: Vec<(&String, &zrzur_core::models::Role)> = server.roles.iter().filter(|(_, r)| r.hoist).collect();
    hoisted.sort_by_key(|(_, r)| r.rank);

    let mut groups: Vec<(String, Vec<String>, bool)> = hoisted.iter().map(|(_, r)| (r.name.clone(), vec![], true)).collect();
    let mut online = Vec::new();
    let mut offline = Vec::new();
    for ((sid, uid), member) in &s.store.members {
        if sid != server_id {
            continue;
        }
        let user = s.store.user(uid);
        let is_online = user.is_some_and(|u| {
            u.online && !matches!(u.status.as_ref().and_then(|st| st.presence.as_ref()), Some(zrzur_core::models::Presence::Invisible))
        });
        if !is_online {
            offline.push(uid.clone());
            continue;
        }
        let top = hoisted.iter().position(|(rid, _)| member.roles.contains(rid));
        match top {
            Some(i) => groups[i].1.push(uid.clone()),
            None => online.push(uid.clone()),
        }
    }
    groups.push((t("Online").into_owned(), online, true));
    groups.push((t("Offline").into_owned(), offline, false));

    let mut items = Vec::new();
    for (title, mut ids, is_online) in groups {
        if ids.is_empty() {
            continue;
        }
        ids.sort_by_cached_key(|u| s.store.display_name(u, Some(server_id)).to_lowercase());
        items.push(Item::Title(title, ids.len()));
        items.extend(ids.into_iter().map(|u| Item::Member(u, is_online)));
    }

    let owner = server.owner.clone();
    let mut list: Vec<gpui::AnyElement> = Vec::new();
    for item in items {
        list.push(match item {
            // CategoryTitle: bottom-aligned in its 44 px slot
            Item::Title(title, count) => h_flex()
                .h(px(sizes::MEMBER_ROW))
                .flex_none()
                .items_end()
                .pb(px(6.))
                .when(!rtl, |d| d.pl(px(16.)).pr(px(8.)))
                .when(rtl, |d| d.pr(px(16.)).pl(px(8.)).flex_row_reverse())
                .gap(px(4.))
                .text_size(px(12.))
                .line_height(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .whitespace_nowrap()
                .child(title)
                .child(format!("– {count}"))
                .into_any_element(),
            Item::Member(uid, is_online) => {
                let user = s.store.user(&uid);
                let name = s.store.display_name(&uid, Some(server_id));
                let status = user.and_then(|u| u.status.as_ref()).and_then(|st| st.text.clone()).filter(|t| !t.is_empty());
                let colour = if is_online { p.fg_primary } else { p.fg_muted };
                let is_owner = owner == uid;
                let (st, open_uid, sid) = (state.clone(), uid.clone(), server_id.to_owned());
                let (st2, menu_uid, menu_sid, menu_ch) =
                    (state.clone(), uid.clone(), server_id.to_owned(), s.current_channel());
                h_flex()
                    .id(gpui::SharedString::from(format!("member:{uid}")))
                    .h(px(sizes::MEMBER_ROW))
                    .flex_none()
                    .mx(px(8.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(rtl, |d| d.flex_row_reverse())
                    .hover(|d| d.bg(p.hover))
                    // `floatingUserMenus`: the card beside the row (`UserCard`)
                    .on_click(move |ev, window, cx| super::profile::open_card_at(
                        window,
                        cx,
                        &st,
                        &open_uid,
                        Some(sid.clone()),
                        // beside the list, never over it
                        gpui::point(if rtl { ev.position().x + gpui::px(24.) } else { ev.position().x - gpui::px(24.) }, ev.position().y),
                        if rtl { gpui::Anchor::TopLeft } else { gpui::Anchor::TopRight },
                    ))
                    .on_mouse_down(gpui::MouseButton::Right, move |ev: &gpui::MouseDownEvent, window, cx| {
                        crate::ui::menus::open_user_menu(
                            &st2,
                            crate::ui::menus::UserMenuTarget {
                                user: menu_uid.clone(),
                                server: Some(menu_sid.clone()),
                                channel: menu_ch.clone(),
                                ..Default::default()
                            },
                            ev.position,
                            window,
                            cx,
                        )
                    })
                    .child(
                        div()
                            .when(!is_online, |d| d.opacity(0.3))
                            .child(avatar(user_avatar(s, &uid, Some(server_id)), 32., &p, Some(presence_of(&p, user)))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .justify_center()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap(px(5.))
                                    .when(rtl, |d| d.flex_row_reverse())
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colour)
                                            .child(name),
                                    )
                                    .when(is_owner, |d| {
                                        d.child(
                                            div()
                                                .id(gpui::SharedString::from(format!("owner:{uid}")))
                                                .flex_none()
                                                .tooltip(|window, cx| {
                                                    crate::ui::kit::tooltip::tooltip(t("Server owner").into_owned())(window, cx)
                                                })
                                                .child(icons::owner_badge(16.)),
                                        )
                                    }),
                            )
                            .children(status.map(|st| div().text_size(px(12.)).line_height(px(16.)).truncate().text_color(p.fg_muted).child(st))),
                    )
                    .into_any_element()
            }
        });
    }
    Some(list)
}

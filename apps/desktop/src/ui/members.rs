//! The member list on the end side of a server channel, ported from the
//! web's `src/interface/channels/text/MemberSidebar.tsx` (`ServerMemberSidebar`,
//! `CategoryTitle`, `Member`), `memberRowLook.ts` and `design/MenuButton.tsx`
//! (`size normal`, `attention active|muted`): online people grouped under
//! their highest hoisted role, then offline. Rows are 44 px, as the web's
//! virtual list. The conversation view (`chat.rs`) places it under the
//! channel header, as the web's `TextChannel.tsx` does.

use gpui::{
    App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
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
    let mut columns = crate::ui::kit::hrow().w_full().items_start().gap(px(12.));
    let mut rows = rows.into_iter().peekable();
    while rows.peek().is_some() {
        let mut col = v_flex().flex_1().min_w_0();
        for row in rows.by_ref().take(per) {
            col = col.child(row);
        }
        columns = columns.child(col);
    }
    Some(
        div()
            .id("members-columns")
            .size_full()
            .overflow_y_scroll()
            .child(columns)
            .into_any_element(),
    )
}

/// The rows of the member list: group titles and members.
fn rows(state: &Entity<AppState>, cx: &App) -> Option<Vec<gpui::AnyElement>> {
    let p = colors(cx);
    let s = state.read(cx);
    // (lane features) MemberSidebar.tsx `GroupMemberSidebar`
    if s.current_server().is_none() {
        return group_rows(state, cx);
    }
    let server_id = s.current_server()?;
    s.current_channel()?;
    let server = s.store.servers.get(server_id)?;
    let rtl = super::is_rtl();

    // hoisted roles, highest first (lowest rank number)
    let mut hoisted: Vec<(&String, &zrzur_core::models::Role)> =
        server.roles.iter().filter(|(_, r)| r.hoist).collect();
    hoisted.sort_by_key(|(_, r)| r.rank);

    let mut groups: Vec<(String, Vec<String>, bool)> = hoisted
        .iter()
        .map(|(_, r)| (r.name.clone(), vec![], true))
        .collect();
    let mut online = Vec::new();
    let mut offline = Vec::new();
    for ((sid, uid), member) in &s.store.members {
        if sid != server_id {
            continue;
        }
        let user = s.store.user(uid);
        let is_online = user.is_some_and(|u| {
            u.online
                && !matches!(
                    u.status.as_ref().and_then(|st| st.presence.as_ref()),
                    Some(zrzur_core::models::Presence::Invisible)
                )
        });
        if !is_online {
            offline.push(uid.clone());
            continue;
        }
        let top = hoisted
            .iter()
            .position(|(rid, _)| member.roles.contains(rid));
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
            Item::Title(title, count) => super::kit::hrow()
                .h(px(sizes::MEMBER_ROW))
                .flex_none()
                .items_end()
                .pb(px(6.))
                .when(!rtl, |d| d.pl(px(16.)).pr(px(8.)))
                .when(rtl, |d| d.pr(px(16.)).pl(px(8.)))
                .gap(px(4.))
                .text_size(px(12.))
                .line_height(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .whitespace_nowrap()
                .child(super::dir_text::auto_line(&title))
                // (lane rtlfix) `<span>{" – "}{count}</span>` in a right-to-left
                // paragraph: the dash takes the paragraph's direction ("5 –" seen)
                .child(if rtl {
                    format!("{count} –")
                } else {
                    format!("– {count}")
                })
                .into_any_element(),
            Item::Member(uid, is_online) => member_row(
                state,
                cx,
                &uid,
                is_online,
                Some(server_id),
                owner == uid,
                s.current_channel(),
            ),
        });
    }
    Some(list)
}

/// (lane features) `GroupMemberSidebar`: "{n} members", then every
/// recipient sorted by name (`compareNames`), 44 px rows; the user menu
/// carries the group, so its owner gets "Remove member".
fn group_rows(state: &Entity<AppState>, cx: &App) -> Option<Vec<gpui::AnyElement>> {
    let p = colors(cx);
    let s = state.read(cx);
    let channel = s.current_channel()?;
    let Some(zrzur_core::models::Channel::Group { recipients, .. }) =
        s.store.channels.get(&channel)
    else {
        return None;
    };
    let rtl = super::is_rtl();
    let mut ids = recipients.clone();
    ids.sort_by_cached_key(|u| s.store.display_name(u, None).to_lowercase());
    let mut list: Vec<gpui::AnyElement> = Vec::with_capacity(ids.len() + 1);
    // MemberTitle
    list.push(
        super::kit::hrow()
            .h(px(sizes::MEMBER_ROW))
            .flex_none()
            .items_end()
            .pb(px(6.))
            .when(!rtl, |d| d.pl(px(16.)).pr(px(8.)))
            .when(rtl, |d| d.pr(px(16.)).pl(px(8.)))
            .text_size(px(12.))
            .line_height(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_muted)
            .whitespace_nowrap()
            // (lane features) the plural message: Arabic says "عضو واحد",
            // "عضوان", "# أعضاء"… instead of "1 عضو"
            .child(crate::ui::tf("{0, plural, one {# member} other {# members}}", &[(ids.len() as i64).into()]))
            .into_any_element(),
    );
    for uid in ids {
        let online = s.store.user(&uid).is_some_and(|u| {
            u.online
                && !matches!(
                    u.status.as_ref().and_then(|st| st.presence.as_ref()),
                    Some(zrzur_core::models::Presence::Invisible)
                )
        });
        list.push(member_row(
            state,
            cx,
            &uid,
            online,
            None,
            false,
            Some(channel.clone()),
        ));
    }
    Some(list)
}

/// One `Member` row (server or group).
fn member_row(
    state: &Entity<AppState>,
    cx: &App,
    uid: &str,
    is_online: bool,
    server: Option<&str>,
    is_owner: bool,
    channel: Option<String>,
) -> gpui::AnyElement {
    let p = colors(cx);
    let s = state.read(cx);
    let rtl = super::is_rtl();
    let uid = uid.to_owned();
    let user = s.store.user(&uid);
    let name = crate::ui::people::name_in(&s.store, &uid, server);
    let status = user
        .and_then(|u| u.status.as_ref())
        .and_then(|st| st.text.clone())
        .filter(|t| !t.is_empty());
    // (lane features) `userInformation().colour`: the member's top
    // coloured role (`ServerMember.roleColour`); muted when offline
    let role = server.and_then(|sv| crate::ui::panels::role_colour(s, sv, &uid));
    let colour = match role {
        Some(c) if is_online => c,
        Some(c) => c.opacity(0.6),
        None if is_online => p.fg_primary,
        None => p.fg_muted,
    };
    // a gradient role colour runs across the name (`ColouredText`); a name
    // with Arabic letters keeps its first colour, so its order stays right
    let inks: Vec<gpui::Hsla> = server
        .map(|sv| crate::ui::panels::role_inks(s, sv, &uid))
        .unwrap_or_default()
        .into_iter()
        .map(|c| if is_online { c } else { c.opacity(0.6) })
        .collect();
    let (st, open_uid, sid) = (state.clone(), uid.clone(), server.map(str::to_owned));
    // the row's place on screen, for the card beside it
    let row_bounds = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<gpui::Pixels>>));
    let (rb_set, rb_get) = (row_bounds.clone(), row_bounds);
    let (st2, menu_uid, menu_sid, menu_ch) = (
        state.clone(),
        uid.clone(),
        server.map(str::to_owned),
        channel,
    );
    crate::ui::kit::hrow()
        .id(gpui::SharedString::from(format!("member:{uid}")))
        .relative()
        .h(px(sizes::MEMBER_ROW))
        .flex_none()
        .mx(px(8.))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(p.hover))
        // `floatingUserMenus`: the card beside the row (`UserCard`,
        // `right-start`, 5 px off; the list is at the edge, so it flips
        // to the other side, top lined up with the row)
        .on_click(move |ev, window, cx| {
            let fallback = gpui::Bounds::new(ev.position(), gpui::size(gpui::px(0.), gpui::px(0.)));
            let row = rb_get.get().unwrap_or(fallback);
            super::profile::open_card_at(
                window,
                cx,
                &st,
                &open_uid,
                sid.clone(),
                gpui::point(
                    if rtl { row.right() + gpui::px(5.) } else { row.left() - gpui::px(5.) },
                    row.top(),
                ),
                if rtl {
                    gpui::Anchor::TopLeft
                } else {
                    gpui::Anchor::TopRight
                },
            )
        })
        .child(
            gpui::canvas(move |b, _, _| rb_set.set(Some(b)), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .on_mouse_down(
            gpui::MouseButton::Right,
            move |ev: &gpui::MouseDownEvent, window, cx| {
                crate::ui::menus::open_user_menu(
                    &st2,
                    crate::ui::menus::UserMenuTarget {
                        user: menu_uid.clone(),
                        server: menu_sid.clone(),
                        channel: menu_ch.clone(),
                        ..Default::default()
                    },
                    ev.position,
                    window,
                    cx,
                )
            },
        )
        .child(div().when(!is_online, |d| d.opacity(0.3)).child(avatar(
            user_avatar(s, &uid, server),
            32.,
            &p,
            Some(presence_of(&p, user)),
        )))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .justify_center()
                .child(
                    crate::ui::kit::hrow()
                        .min_w_0()
                        .gap(px(5.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colour)
                                .map(|d| {
                                    if inks.len() >= 2 && !crate::ui::dir_text::has_rtl(&name) {
                                        d.child(crate::ui::settings::profile_look::painted_name(&name, &inks, colour))
                                    } else {
                                        d.child(crate::ui::dir_text::auto_one(&name))
                                    }
                                }),
                        )
                        // (lane badges) MemberSidebar.tsx: `BotLabel`, then
                        // `BadgeMark id="server_owner" size="xs" mode="hover"`
                        .children(
                            user.and_then(|u| super::profile::server_tag(&state, &p, u, "members")),
                        )
                        .when_some(user.filter(|u| u.bot.is_some()), |d, u| {
                            d.child(super::profile::sections::bot_label_for(u))
                        })
                        .when(is_owner, |d| {
                            d.children(super::profile::badges::mark_hover(
                                "server_owner",
                                16.,
                                &uid,
                            ))
                        }),
                )
                // (lane gaps) rich presence: what they are doing, when no status says it (`ActivityLine`)
                .children(
                    status
                        .is_none()
                        .then(|| user.and_then(|u| super::profile::activity::line(s, u)))
                        .flatten(),
                )
                .children(status.map(|st| {
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .truncate()
                        .text_color(p.fg_muted)
                        .child(st)
                })),
        )
        .into_any_element()
}

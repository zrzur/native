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
use gpui_component::v_flex;
use zrzur_i18n::t;

use super::avatar::{Ring, avatar_on, presence_of, user_avatar};
use super::chat::tokens;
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
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    /// a group's title, its count, and the hoisted role it stands for
    Title(String, usize, Option<String>),
    Member(String, bool),
}

/// One member as the grouping sees it (MemberSidebar.tsx `Placed`).
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub uid: String,
    /// `member.nickname ?? member.user?.displayName ?? ""`
    pub name: String,
    pub online: bool,
    pub roles: Vec<String>,
    /// May see the channel: a restricted channel lists only those who can
    pub sees: bool,
}

/// MemberSidebar.tsx `elements`: online members under their highest hoisted
/// role (`hoisted`: (id, name), highest first), the other online ones under
/// "Online", everyone offline under "Offline"; each group sorted by name
/// (`compareNames` in the interface language `lang`), empty groups left out.
pub(crate) fn group(
    hoisted: &[(String, String)],
    members: Vec<Placed>,
    online_title: &str,
    offline_title: &str,
    lang: &str,
) -> Vec<Item> {
    use zrzur_logic::common::arabic_fold::compare_names_in;
    let n = hoisted.len();
    let mut by: Vec<Vec<(String, String)>> = vec![Vec::new(); n + 2];
    for m in members {
        if !m.sees {
            continue;
        }
        let slot = if !m.online {
            n + 1
        } else {
            hoisted
                .iter()
                .position(|(id, _)| m.roles.contains(id))
                .unwrap_or(n)
        };
        by[slot].push((m.name, m.uid));
    }
    let mut items = Vec::new();
    for (i, mut list) in by.into_iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        list.sort_by(|a, b| compare_names_in(lang, &a.0, &b.0).then_with(|| a.1.cmp(&b.1)));
        let (title, role) = match i {
            i if i < n => (hoisted[i].1.clone(), Some(hoisted[i].0.clone())),
            i if i == n => (online_title.to_owned(), None),
            _ => (offline_title.to_owned(), None),
        };
        items.push(Item::Title(title, list.len(), role));
        let online = i <= n;
        items.extend(list.into_iter().map(|(_, uid)| Item::Member(uid, online)));
    }
    items
}

/// Channel.ts `potentiallyRestrictedChannel`: some override or role may
/// hide the channel from someone, so each member is checked.
fn potentially_restricted(store: &zrzur_core::store::Store, channel: &str) -> bool {
    use zrzur_core::models::Channel;
    let view = zrzur_core::permissions::Permission::ViewChannel as u64 as i64;
    let mut ch = store.channels.get(channel);
    // a thread uses its parent's permissions
    if let Some(Channel::TextChannel {
        parent: Some(parent),
        ..
    }) = ch
    {
        ch = store.channels.get(parent).or(ch);
    }
    let Some(Channel::TextChannel {
        server,
        default_permissions,
        role_permissions,
        ..
    }) = ch
    else {
        return false;
    };
    let Some(server) = store.servers.get(server) else {
        return false;
    };
    default_permissions.is_some_and(|o| o.d & view == view)
        || server.default_permissions & view != view
        || server.roles.iter().any(|(id, role)| {
            role_permissions.get(id).is_some_and(|o| o.d & view == view)
                || role.permissions.d & view == view
        })
}

thread_local! {
    /// The last list worked out: (what it depends on, the list)
    static ITEMS: std::cell::RefCell<Option<(u64, std::rc::Rc<Vec<Item>>)>> = const { std::cell::RefCell::new(None) };
}

/// The member list of a server channel, worked out again only when a
/// member, a name, a presence, a role or the channel's overrides changed
/// (the web's memos): a large server is not sorted on every frame.
fn server_items(
    store: &zrzur_core::store::Store,
    server_id: &str,
    channel: &str,
) -> std::rc::Rc<Vec<Item>> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let Some(server) = store.servers.get(server_id) else {
        return Default::default();
    };
    let rtl = super::is_rtl();
    let lang = if rtl { "ar" } else { "en" };
    let restricted = potentially_restricted(store, channel);
    let name_of = |uid: &str, m: &zrzur_core::models::Member| {
        m.nickname.clone().unwrap_or_else(|| {
            store
                .users
                .get(uid)
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                .unwrap_or_default()
        })
    };
    let online_of = |uid: &str| store.users.get(uid).is_some_and(|u| u.online);

    // what the list depends on
    let mut h = DefaultHasher::new();
    (server_id, channel, lang, restricted).hash(&mut h);
    let mut roles: Vec<_> = server.roles.iter().collect();
    roles.sort_by(|a, b| a.0.cmp(b.0));
    for (id, r) in &roles {
        (
            id,
            &r.name,
            r.rank,
            r.hoist,
            r.permissions.a,
            r.permissions.d,
        )
            .hash(&mut h);
    }
    if restricted {
        format!(
            "{:?}{:?}",
            store.channels.get(channel),
            server.default_permissions
        )
        .hash(&mut h);
    }
    let (mut sum, mut count) = (0u64, 0u64);
    for ((sid, uid), m) in &store.members {
        if sid != server_id {
            continue;
        }
        let mut mh = DefaultHasher::new();
        (uid, name_of(uid, m), online_of(uid), &m.roles).hash(&mut mh);
        if restricted {
            format!("{:?}", m.timeout).hash(&mut mh);
        }
        sum = sum.wrapping_add(mh.finish());
        count += 1;
    }
    (sum, count, t("Online"), t("Offline")).hash(&mut h);
    let key = h.finish();
    if let Some(items) = ITEMS.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    }) {
        return items;
    }

    // `orderedRoles` (highest first: the lowest rank) that are hoisted
    let mut hoisted: Vec<(&String, &zrzur_core::models::Role)> =
        roles.into_iter().filter(|(_, r)| r.hoist).collect();
    hoisted.sort_by(|a, b| a.1.rank.cmp(&b.1.rank).then_with(|| a.0.cmp(b.0)));
    let hoisted: Vec<(String, String)> = hoisted
        .into_iter()
        .map(|(id, r)| (id.clone(), r.name.clone()))
        .collect();
    let perms = zrzur_core::permissions::Perms::new(store);
    let placed: Vec<Placed> = store
        .members
        .iter()
        .filter(|((sid, _), _)| sid == server_id)
        .map(|((_, uid), m)| Placed {
            uid: uid.clone(),
            name: name_of(uid, m),
            online: online_of(uid),
            roles: m.roles.clone(),
            sees: !restricted
                || perms
                    .clone()
                    .as_user(uid.clone())
                    .can(channel, zrzur_core::permissions::Permission::ViewChannel),
        })
        .collect();
    let items = std::rc::Rc::new(group(&hoisted, placed, &t("Online"), &t("Offline"), lang));
    ITEMS.with(|c| *c.borrow_mut() = Some((key, items.clone())));
    items
}

/// A `CategoryTitle`: bottom-aligned in its 44 px slot; a hoisted role's
/// icon first (`RoleIcon`: 16 px, cover, `--borderRadius-sm`).
fn title_row(title: &str, count: usize, icon: Option<String>, cx: &App) -> gpui::AnyElement {
    let p = colors(cx);
    let rtl = super::is_rtl();
    super::kit::hrow()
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
        .children(icon.map(|url| {
            use gpui::StyledImage as _;
            gpui::img(gpui::SharedString::from(crate::image_cache::fit_shown(
                &url, 16., 16.,
            )))
            .flex_none()
            .size(px(16.))
            .rounded(px(crate::ui::kit::shape::SM))
            .object_fit(gpui::ObjectFit::Cover)
        }))
        .child(super::dir_text::auto_line(title))
        // (lane rtlfix) `<span>{" – "}{count}</span>` in a right-to-left
        // paragraph: the dash takes the paragraph's direction ("5 –" seen)
        .child(if rtl {
            format!("{count} –")
        } else {
            format!("– {count}")
        })
        .into_any_element()
}

/// One entry drawn: a title or a member row.
fn item_row(
    state: &Entity<AppState>,
    item: &Item,
    server_id: &str,
    channel: &str,
    cx: &App,
) -> gpui::AnyElement {
    match item {
        Item::Title(title, count, role) => {
            let s = state.read(cx);
            let icon = role
                .as_ref()
                .and_then(|r| s.store.servers.get(server_id)?.roles.get(r)?.icon.as_ref())
                .and_then(|f| super::avatar::file_url(s, f));
            title_row(title, *count, icon, cx)
        }
        Item::Member(uid, online) => {
            let owner = state
                .read(cx)
                .store
                .servers
                .get(server_id)
                .is_some_and(|s| &s.owner == uid);
            member_row(
                state,
                cx,
                uid,
                *online,
                Some(server_id),
                owner,
                Some(channel.to_owned()),
            )
        }
    }
}

/// The member sidebar for `channel` (a server channel or a group): drawn
/// as the web's virtual list, only the rows in sight, so a server with
/// thousands of members costs what its visible rows cost.
pub fn panel(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<gpui::AnyElement> {
    // (lane tall) the tall layout: a slim column of pictures with status dots
    if crate::ui::screen_parts::slim_members() {
        return slim(state, channel, cx);
    }
    let p = colors(cx);
    let rtl = super::is_rtl();
    let s = state.read(cx);
    let container = v_flex()
        .id("members")
        .w(px(sizes::MEMBERS))
        .h_full()
        .flex_none()
        .bg(p.bg_chat)
        .when(!rtl, |d| d.border_l_1())
        .when(rtl, |d| d.border_r_1())
        .border_color(tokens::border_subtle());
    let server_id = match s.store.channels.get(channel)? {
        zrzur_core::models::Channel::TextChannel { server, .. } => server.clone(),
        zrzur_core::models::Channel::Group { .. } => {
            let mut list = container.overflow_y_scroll();
            for row in group_rows(state, channel, cx)? {
                list = list.child(row);
            }
            return Some(list.into_any_element());
        }
        _ => return None,
    };
    let items = server_items(&s.store, &server_id, channel);
    let (st, ch) = (state.clone(), channel.to_owned());
    // (scrolling) the member list's scrollbar (ui/scrolling.rs)
    let handle = crate::ui::scrolling::list_handle("members-rows");
    let list = gpui::uniform_list("members-rows", items.len(), move |range, _window, cx| {
        // each row as wide as the list (a long status is cut, not spilled)
        range
            .map(|i| {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .child(item_row(&st, &items[i], &server_id, &ch, cx))
            })
            .collect::<Vec<_>>()
    })
    .track_scroll(&handle)
    .size_full();
    Some(
        container
            .relative()
            .child(list)
            .child(crate::ui::scrolling::bar(&handle, "members-bar"))
            .into_any_element(),
    )
}

/// (lane screens) The Members part of the Screen layout in columns: a wide
/// part fills its width (`membersClass`: `columnWidth 220px`, gap 12), the
/// columns filled one after the other, as CSS columns are.
pub fn panel_columns(state: &Entity<AppState>, width: f32, cx: &App) -> Option<gpui::AnyElement> {
    let channel = state.read(cx).current_channel()?;
    let rows = rows(state, &channel, cx)?;
    let n = (((width - 16.) + 12.) / (220. + 12.)).floor().max(1.) as usize;
    let per = rows.len().div_ceil(n).max(1);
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

/// Every row of the member list of `channel`: group titles and members.
fn rows(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<Vec<gpui::AnyElement>> {
    let s = state.read(cx);
    let server_id = match s.store.channels.get(channel)? {
        zrzur_core::models::Channel::TextChannel { server, .. } => server.clone(),
        zrzur_core::models::Channel::Group { .. } => return group_rows(state, channel, cx),
        _ => return None,
    };
    let items = server_items(&s.store, &server_id, channel);
    Some(
        items
            .iter()
            .map(|item| item_row(state, item, &server_id, channel, cx))
            .collect(),
    )
}

/// (lane features) `GroupMemberSidebar`: "{n} members", then every
/// recipient sorted by name (`compareNames`), 44 px rows; the user menu
/// carries the group, so its owner gets "Remove member".
fn group_rows(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<Vec<gpui::AnyElement>> {
    let p = colors(cx);
    let s = state.read(cx);
    let channel = channel.to_owned();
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
            .child(crate::ui::tf(
                "{0, plural, one {# member} other {# members}}",
                &[(ids.len() as i64).into()],
            ))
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
    // offline: faded; less on a light page, where the names went missing
    let light = !crate::ui::frame::tok::current().dark;
    let faded = if light { 0.8 } else { 0.6 };
    let colour = match role {
        Some(c) if is_online => c,
        Some(c) => crate::ui::profile::tone::faded_on_page(c, faded),
        None if is_online => p.fg_primary,
        None => p.fg_muted,
    };
    // `Username` with the person's style: their font, colours and effect, or
    // their highest role's name style (proposal 0052, `member_look`); a
    // gradient role colour runs across the name
    let look = crate::ui::profile::name_style::member_look(s, server, &uid);
    // (lane worn) `nameplateBackground`: the person's nameplate behind the
    // row, the moving original while the row is hovered (`useDesignMotion`)
    let style = user.and_then(|u| u.style.as_ref());
    let hover_key = gpui::SharedString::from(format!("plate:{uid}"));
    let picture_fade = if is_online {
        1.
    } else if light {
        0.55
    } else {
        0.3
    };
    let row_hovered = crate::ui::profile::worn::hovered(&hover_key);
    let plate = crate::ui::profile::worn::nameplate(
        s,
        style,
        row_hovered && crate::ui::profile::looks::motion(cx),
        // what is under the row: the list, or the row's own hover fill
        if row_hovered { p.hover } else { p.bg_chat },
        crate::ui::kit::shape::chip(),
    );
    let plated = plate.is_some();
    // `plateInk.ts`: on a plate the words take the plate's ink; a name in
    // its own or a role colour keeps it
    let ink = crate::ui::frame::tok::current().plate_ink;
    let name_word =
        zrzur_logic::text::plate_ink::plate_word(plated, look.has_own_colour(), role.is_some());
    let name_fallback = if name_word == zrzur_logic::text::plate_ink::PlateWord::Ink {
        if is_online { ink } else { ink.opacity(faded) }
    } else {
        colour
    };
    let status_colour = if plated { ink } else { p.fg_muted };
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
        .group(gpui::SharedString::from(format!("member-row:{uid}")))
        .relative()
        .h(px(sizes::MEMBER_ROW))
        .flex_none()
        .mx(px(8.))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(p.hover))
        .on_hover({
            let (worn, warm) = (
                crate::ui::profile::worn::track_hover(hover_key),
                crate::ui::profile::warm::on_hover(&st, &open_uid),
            );
            move |on, window, cx| {
                worn(on, window, cx);
                warm(on, window, cx);
            }
        })
        // the plate first: the row's content sits over it
        .children(plate)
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
                    if rtl {
                        row.right() + gpui::px(5.)
                    } else {
                        row.left() - gpui::px(5.)
                    },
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
        // `AvatarDecoration size 32` round the picture, paler while offline
        .child(crate::ui::profile::worn::decorated_faded(
            s,
            style,
            32.,
            &format!("member:{uid}"),
            avatar_on(
                user_avatar(s, &uid, server),
                32.,
                &p,
                Some(presence_of(&p, user)),
                // the list's own surface, and the row's hover fill over it
                Ring::on(p.bg_chat)
                    .hover(
                        gpui::SharedString::from(format!("member-row:{uid}")),
                        p.hover,
                    )
                    .fade(picture_fade),
            ),
            picture_fade,
            cx,
        ))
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
                                .text_size(px(15.))
                                .line_height(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(name_fallback)
                                .overflow_hidden()
                                .when(!is_online && look.has_own_colour(), |d| d.opacity(faded))
                                .child(crate::ui::profile::name_style::styled_name(
                                    name.clone(),
                                    look,
                                    15.,
                                    20.,
                                    FontWeight::MEDIUM,
                                    name_fallback,
                                )),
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
                        .text_color(status_colour)
                        // (fixE) in its own direction (`dir="auto"`): an Arabic
                        // status read left to right put its "/help" first;
                        // a slash command keeps its `/` in front either way
                        .child(crate::ui::dir_text::name_one(&st))
                })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Item, Placed, group};

    fn m(uid: &str, name: &str, online: bool, roles: &[&str]) -> Placed {
        Placed {
            uid: uid.into(),
            name: name.into(),
            online,
            roles: roles.iter().map(|r| r.to_string()).collect(),
            sees: true,
        }
    }

    fn hoisted() -> Vec<(String, String)> {
        vec![
            ("BOT".into(), "Saqr".into()),
            ("MEM".into(), "Member".into()),
        ]
    }

    #[test]
    fn hoisted_roles_then_online_then_every_offline_member() {
        let items = group(
            &hoisted(),
            vec![
                m("1", "Saqr", true, &["BOT"]),
                m("2", "Wheen", true, &["MEM"]),
                m("3", "Maher", false, &["MEM"]),
                m("4", "Ziad", false, &[]),
                m("5", "Ayham", false, &["BOT"]),
                m("6", "Opero", true, &[]),
            ],
            "Online",
            "Offline",
            "en",
        );
        assert_eq!(
            items,
            vec![
                Item::Title("Saqr".into(), 1, Some("BOT".into())),
                Item::Member("1".into(), true),
                Item::Title("Member".into(), 1, Some("MEM".into())),
                Item::Member("2".into(), true),
                Item::Title("Online".into(), 1, None),
                Item::Member("6".into(), true),
                // offline members never go under their role
                Item::Title("Offline".into(), 3, None),
                Item::Member("5".into(), false),
                Item::Member("3".into(), false),
                Item::Member("4".into(), false),
            ]
        );
    }

    #[test]
    fn the_highest_hoisted_role_wins_and_empty_groups_are_left_out() {
        let items = group(
            &hoisted(),
            vec![m("1", "a", true, &["MEM", "BOT"])],
            "Online",
            "Offline",
            "en",
        );
        assert_eq!(
            items,
            vec![
                Item::Title("Saqr".into(), 1, Some("BOT".into())),
                Item::Member("1".into(), true)
            ]
        );
        assert!(group(&hoisted(), vec![], "Online", "Offline", "en").is_empty());
    }

    #[test]
    fn names_sort_case_blind_and_arabic_first_in_arabic() {
        let list = || {
            vec![
                m("1", "zed", false, &[]),
                m("2", "Adam", false, &[]),
                m("3", "يوسف", false, &[]),
            ]
        };
        let order = |items: Vec<Item>| -> Vec<String> {
            items
                .into_iter()
                .filter_map(|i| {
                    if let Item::Member(u, _) = i {
                        Some(u)
                    } else {
                        None
                    }
                })
                .collect()
        };
        assert_eq!(
            order(group(&[], list(), "Online", "Offline", "en")),
            ["2", "1", "3"]
        );
        assert_eq!(
            order(group(&[], list(), "متصل", "غير متصل", "ar")),
            ["3", "2", "1"]
        );
    }

    #[test]
    fn who_may_not_see_a_restricted_channel_is_not_listed() {
        let mut hidden = m("2", "b", true, &[]);
        hidden.sees = false;
        let items = group(
            &[],
            vec![m("1", "a", true, &[]), hidden],
            "Online",
            "Offline",
            "en",
        );
        assert_eq!(
            items,
            vec![
                Item::Title("Online".into(), 1, None),
                Item::Member("1".into(), true)
            ]
        );
    }
}

/// (lane tall) The tall layout's member column (design 1, "Chat tower"):
/// 64 px wide, each person a picture with the status dot, a group title as
/// its short name and count. A click opens the person's card, a hover
/// names them. Drawn as a virtual list, as the full list is.
pub fn slim(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<gpui::AnyElement> {
    let p = colors(cx);
    let rtl = super::is_rtl();
    let s = state.read(cx);
    let (items, server_id): (std::rc::Rc<Vec<Item>>, Option<String>) =
        match s.store.channels.get(channel)? {
            zrzur_core::models::Channel::TextChannel { server, .. } => (
                server_items(&s.store, server, channel),
                Some(server.clone()),
            ),
            zrzur_core::models::Channel::Group { recipients, .. } => {
                let mut ids = recipients.clone();
                ids.sort_by_cached_key(|u| s.store.display_name(u, None).to_lowercase());
                let online = |u: &String| s.store.users.get(u).is_some_and(|x| x.online);
                (
                    std::rc::Rc::new(
                        ids.iter()
                            .map(|u| Item::Member(u.clone(), online(u)))
                            .collect(),
                    ),
                    None,
                )
            }
            _ => return None,
        };
    let st = state.clone();
    let list = gpui::uniform_list(
        "members-slim-rows",
        items.len(),
        move |range, _window, cx| {
            let p = colors(cx);
            range
                .map(|i| match &items[i] {
                    Item::Title(title, count, _) => div()
                        .h(px(44.))
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .pb(px(4.))
                        .text_size(px(10.))
                        .line_height(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_muted)
                        .child(div().max_w(px(58.)).truncate().child(title.to_uppercase()))
                        .child(count.to_string())
                        .into_any_element(),
                    Item::Member(uid, online) => {
                        let s = st.read(cx);
                        let user = s.store.user(uid);
                        let name = crate::ui::people::name_in(&s.store, uid, server_id.as_deref());
                        let picture = user_avatar(s, uid, server_id.as_deref());
                        let presence = presence_of(&p, user);
                        let (st2, open_uid, sid) = (st.clone(), uid.clone(), server_id.clone());
                        div()
                            .id(gpui::SharedString::from(format!("member-slim:{uid}")))
                            .h(px(44.))
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip(crate::ui::kit::tooltip::tooltip(name))
                            .on_hover(crate::ui::profile::warm::on_hover(&st2, &open_uid))
                            .on_click(move |ev, window, cx| {
                                super::profile::open_card_at(
                                    window,
                                    cx,
                                    &st2,
                                    &open_uid,
                                    sid.clone(),
                                    ev.position(),
                                    if rtl {
                                        gpui::Anchor::TopLeft
                                    } else {
                                        gpui::Anchor::TopRight
                                    },
                                )
                            })
                            .child(avatar_on(
                                picture,
                                36.,
                                &p,
                                Some(presence),
                                Ring::on(p.bg_chat).fade(if *online { 1. } else { 0.55 }),
                            ))
                            .into_any_element()
                    }
                })
                .collect::<Vec<_>>()
        },
    )
    .size_full();
    Some(
        v_flex()
            .id("members-slim")
            .w(px(64.))
            .h_full()
            .flex_none()
            .pt(px(4.))
            .bg(p.bg_chat)
            .when(!rtl, |d| d.border_l_1())
            .when(rtl, |d| d.border_r_1())
            .border_color(tokens::border_subtle())
            .child(list)
            .into_any_element(),
    )
}

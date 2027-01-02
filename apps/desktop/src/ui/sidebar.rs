//! The second column (the web's `channels/HomeSidebar.tsx`,
//! `channels/ServerSidebar.tsx` and `channels/common.tsx` `sidebarBase`):
//! Home's navigation rows and conversations, or a server's header and its
//! channels by category. The rows are the web's `MenuButton`.

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, Perms};
use zrzur_i18n::t;

use super::avatar::{presence_of, user_avatar};
use super::frame::{icon, tok};
use super::rail::dock_space;
use crate::state::{AppState, Route};
use crate::theme::sizes;
use crate::ui::settings::server::channel::visibility;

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
        .pb(px(dock_space()))
        .child(body)
        // (lane detailA) the rounded top-start corner stays round over the
        // header (GPUI clips children square)
        .relative()
        .children(crate::ui::kit::shape::top_start_corner(
            10.,
            1.,
            super::frame::tok::bg_frame(),
            tok::border_subtle(),
            rtl,
        ))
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
/// The hover group of a `menu_button` (its avatar's status dot follows
/// the row's hover fill).
pub fn menu_button_group(id: &gpui::ElementId) -> SharedString {
    format!("mb:{id:?}").into()
}

/// A row of the side lists: 36 px with 2 px between rows, the icon 20 px and
/// 10 px in, the name 16 px (Maher 2026-12-22: Discord's spacing)
pub const ROW: f32 = 36.;

/// The rows above the channels (events, tournaments, lobby, rules, stats):
/// the same row as a channel's
pub fn top_row(
    id: impl Into<gpui::ElementId>,
    glyph: impl IntoElement,
    label: String,
    current: bool,
) -> gpui::Stateful<gpui::Div> {
    menu_button(
        id,
        if current {
            Attention::Selected
        } else {
            Attention::Normal
        },
        glyph,
        true,
    )
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(super::is_rtl(), |d| d.text_right())
            .child(super::dir_text::says_line(label)),
    )
}

pub fn menu_button(
    id: impl Into<gpui::ElementId>,
    attention: Attention,
    icon_el: impl IntoElement,
    icon_follows_text: bool,
) -> gpui::Stateful<gpui::Div> {
    menu_button_over(id, attention, icon_el, icon_follows_text, None)
}

/// [`menu_button`] with a layer under its content (a nameplate).
fn menu_button_over(
    id: impl Into<gpui::ElementId>,
    attention: Attention,
    icon_el: impl IntoElement,
    icon_follows_text: bool,
    under: Option<AnyElement>,
) -> gpui::Stateful<gpui::Div> {
    let id: gpui::ElementId = id.into();
    let group = menu_button_group(&id);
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
    crate::ui::kit::hrow()
        .id(id)
        .group(group)
        .relative()
        .flex_none()
        .h(px(ROW))
        .mx(px(8.))
        .px(px(10.))
        .gap(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(16.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .children(under)
        .when(attention == Attention::Selected, |d| {
            d.bg(tok::nav_selected()).child(
                div()
                    .absolute()
                    .top(px((ROW - 16.) / 2.))
                    .when(rtl, |d| d.right_0())
                    .when(!rtl, |d| d.left_0())
                    .w(px(3.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(tok::accent()),
            )
        })
        .when(attention == Attention::Normal, |d| {
            d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
        })
        .when(
            matches!(attention, Attention::Muted | Attention::Active),
            |d| d.hover(|d| d.bg(tok::nav_hover())),
        )
        .when(attention != Attention::Selected, |d| {
            d.active(|d| d.bg(tok::nav_selected()))
        })
        .child(match icon_color {
            Some(c) => div()
                .flex_none()
                .flex()
                .text_color(c)
                .child(icon_el)
                .into_any_element(),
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
            .text_size(px(if mentions < 10 {
                12.75
            } else if mentions < 100 {
                8.9
            } else {
                7.
            }))
            .line_height(px(12.75))
            .font_weight(FontWeight::SEMIBOLD)
            .child(if mentions > 99 {
                "99+".to_string()
            } else {
                mentions.to_string()
            })
            .into_any_element()
    } else {
        div()
            .flex_none()
            .size(px(6.))
            .rounded_full()
            .bg(tok::unread())
            .into_any_element()
    }
}

/// The header over a list (`HomeSidebar` `Header` / `layout/Header`
/// secondary): 56 px, 16 px in, a hairline under it.
/// (lane detailA) 55 here: the panel's 1 px top border is part of the 56,
/// so this hairline sits level with the page header's beside it.
fn header() -> gpui::Div {
    crate::ui::kit::hrow()
        .flex_none()
        .h(px(sizes::HEADER - 1.))
        .px(px(16.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_sidebar())
        .text_color(tok::fg_primary())
}

/// (lane features) `layout/Header.tsx` `image` variant (ServerSidebar with
/// a banner): the picture full-bleed at 16:9 over the sidebar colour, a
/// fade into the sidebar (15 % to 45 %, 70 % at 78 %, solid at the foot),
/// the name row 8 px in and 8 px above the bottom, no hairline.
/// Without a banner: the plain [`header`].
fn banner_or_header(banner: Option<String>, row: impl IntoElement) -> AnyElement {
    let Some(url) = banner else {
        return header().child(row).into_any_element();
    };
    use gpui::StyledImage as _;
    let base = tok::bg_sidebar();
    // on a light theme a light veil turned the picture muddy grey: there it
    // keeps its own colours to its edge, with a dark foot under white words
    let (light, mid, foot) = if tok::current().dark {
        (base.opacity(0.15), base.opacity(0.70), base)
    } else {
        (
            gpui::black().opacity(0.),
            gpui::black().opacity(0.45),
            gpui::black().opacity(0.62),
        )
    };
    div()
        .relative()
        .flex_none()
        .w_full()
        // (lane tall) in Screen layout's channel-list part the banner is as
        // wide as the whole window: kept 16:9 it filled the part and hid the
        // channels, so there it is a strip of at most `PART_BANNER_MAX`
        .map(|d| match BANNER_H.with(std::cell::Cell::get) {
            Some(h) => d.h(px(h)),
            None => d.aspect_ratio(16. / 9.),
        })
        .overflow_hidden()
        .bg(base)
        .flex()
        .flex_col()
        .justify_end()
        .px(px(8.))
        .pb(px(8.))
        .child(
            gpui::img(SharedString::from(url))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .object_fit(gpui::ObjectFit::Cover),
        )
        // the fade, in three steps (GPUI gradients take two stops)
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w_full()
                .h(gpui::relative(0.45))
                .bg(light),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top(gpui::relative(0.45))
                .w_full()
                .h(gpui::relative(0.33))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(light, 0.),
                    gpui::linear_color_stop(mid, 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top(gpui::relative(0.78))
                .w_full()
                .h(gpui::relative(0.22))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(mid, 0.),
                    gpui::linear_color_stop(foot, 1.),
                )),
        )
        .child(crate::ui::kit::hrow().relative().w_full().child(row))
        .into_any_element()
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
    // the place this list marks as open (split view's side: its own)
    let route = list_route(s);
    let attention = |selected: bool| {
        if selected {
            Attention::Selected
        } else {
            Attention::Normal
        }
    };
    let rtl = super::is_rtl();
    let title = move |text: String| {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(rtl, |d| d.text_right())
            .child(text)
    };

    // List: a column, 4 px apart
    // (scrolling) a handle for the list's scrollbar (ui/scrolling.rs)
    let scroll = super::scrolling::handle("home-list");
    let mut list = v_flex()
        .id("home-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .pt(px(4.))
        .gap(px(4.));

    // Home (the web's /app page)
    let st = state.clone();
    list = list.child(
        menu_button(
            "home-home",
            attention(matches!(route, Route::Home)),
            icon("house", 20.),
            false,
        )
        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
        .child(title(t("Home").into_owned())),
    );

    // Friends, with the pending requests
    let requests = s.store.incoming_requests().len();
    let st = state.clone();
    list = list.child(
        menu_button(
            "home-friends",
            attention(matches!(route, Route::Friends)),
            icon("users", 20.),
            false,
        )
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
    );

    // My events, when the node has server events
    if s.config
        .as_ref()
        .is_some_and(|c| c.feature("server_events"))
    {
        let st = state.clone();
        list = list.child(
            menu_button(
                "home-events",
                attention(matches!(route, Route::MyEvents)),
                icon("calendar", 20.),
                false,
            )
            .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::MyEvents, cx)))
            .child(title(t("My events").into_owned())),
        );
    }

    // Teams, when the server has them
    if s.config.as_ref().is_some_and(|c| c.feature("teams")) {
        list = list.child(
            menu_button(
                "home-teams",
                attention(matches!(route, Route::Teams)),
                icon("users-three", 20.),
                false,
            )
            .on_click({
                let st = state.clone();
                move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Teams, cx))
            })
            .child(title(t("Teams").into_owned())),
        );
    }

    list = list.child(
        menu_button(
            "home-designs",
            attention(matches!(route, Route::Designs { .. })),
            icon("palette", 20.),
            false,
        )
        .on_click({
            let st = state.clone();
            move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.navigate(Route::Designs { path: Vec::new() }, cx)
                })
            }
        })
        .child(title(t("Designs").into_owned())),
    );

    // Saved notes
    let saved = saved_notes(s);
    let saved_selected = matches!((&route, &saved), (Route::Conversation(c), Some(id)) if c == id);
    let st = state.clone();
    list = list.child(
        menu_button(
            "home-saved",
            attention(saved_selected),
            icon("notebook", 20.),
            false,
        )
        .on_click(move |_, _, cx| super::requests::open_saved_notes(&st, cx))
        .child(title(t("Saved notes").into_owned())),
    );

    // Category: Direct messages, with "Create a new group"
    let st = state.clone();
    list = list.child(
        crate::ui::kit::hrow()
            .flex_none()
            .items_center()
            .justify_between()
            .px(px(16.))
            .pt(px(12.))
            .pb(px(4.))
            .text_size(px(12.))
            .line_height(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_muted())
            .child(t("Direct messages").into_owned())
            .child(
                div()
                    .id("create-group")
                    .p(px(2.))
                    .flex()
                    .cursor_pointer()
                    .text_color(tok::icon_muted())
                    .tooltip(crate::ui::kit::tooltip::tooltip(
                        t("Create a new group").into_owned(),
                    ))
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
        .filter(|c| {
            matches!(
                c,
                v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. }
            )
        })
        .filter(|c| !super::requests::is_pending_request(s, c))
        .collect();
    // a conversation row by id (for Message requests and the Spam folder)
    let row = |id: &str| match s.store.channels.get(id) {
        Some(channel) => conversation(state, s, channel, &p, cx),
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
    // (lane rtlfix) team chats show their team: your teams are asked for once
    if conversations
        .iter()
        .any(|c| matches!(c, v0::Channel::Group { .. }))
    {
        super::avatar::ask_team_chats(state, cx);
    }
    for channel in conversations {
        list = list.child(conversation(state, s, channel, &p, cx));
    }
    list = list.children(super::requests::spam_folder(state, cx, row));

    v_flex()
        .size_full()
        .child(
            header()
                .text_size(px(16.))
                .line_height(px(sizes::HEADER - 1.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("Conversations").into_owned()),
        )
        .child(
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                // (fixI) no scrollbar on the conversation list (ui/scrolling.rs)
                .child(list),
        )
}

/// One conversation (`HomeSidebar` `Entry`): a 44 px row with the picture
/// (32), the name and the status line (12 px).
fn conversation(
    state: &Entity<AppState>,
    s: &AppState,
    channel: &v0::Channel,
    p: &crate::theme::Palette,
    cx: &App,
) -> AnyElement {
    let p = *p;
    let (id, name, url, presence, line, group) = match channel {
        v0::Channel::DirectMessage { id, .. } => {
            let partner = s.store.dm_partner(channel);
            let name = partner
                .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                .unwrap_or_default();
            let url = partner.and_then(|u| user_avatar(s, &u.id, None));
            let line = partner.map(status_text).unwrap_or_default();
            (
                id.clone(),
                name,
                url,
                Some(presence_of(&p, partner)),
                line,
                false,
            )
        }
        v0::Channel::Group {
            id,
            name,
            icon,
            recipients,
            ..
        } => {
            let url = icon.as_ref().and_then(|f| super::avatar::file_url(s, f));
            let line = super::tf(
                "{0, plural, one {# member} other {# members}}",
                &[zrzur_i18n::Arg::Int(recipients.len() as i64)],
            );
            // (lane features) HomeSidebar.tsx: "Team chat · 3 members"
            let line = if super::avatar::is_team_chat(id) {
                format!("{} · {line}", zrzur_i18n::t("Team chat"))
            } else {
                line
            };
            (id.clone(), name.clone(), url, None, line, true)
        }
        _ => return div().into_any_element(),
    };
    // (lane gaps) HomeSidebar.tsx: rich presence, when no status says it
    // (`statusMessage`: their own text, or Focus, while online)
    let activity = if group {
        None
    } else {
        s.store
            .dm_partner(channel)
            .filter(|u| {
                let text = u
                    .status
                    .as_ref()
                    .and_then(|st| st.text.as_ref())
                    .is_some_and(|t| !t.is_empty());
                let focus = u
                    .status
                    .as_ref()
                    .and_then(|st| st.presence.as_ref())
                    .is_some_and(|p| format!("{p:?}") == "Focus");
                !(u.online && (text || focus))
            })
            .and_then(|u| super::profile::activity::line(s, u))
    };
    let line = if activity.is_some() {
        String::new()
    } else {
        line
    };
    let active = matches!(&list_route(s), Route::Conversation(c) if *c == id);
    let unread = s.store.is_unread(&id);
    let mentions = s.store.mention_count(&id);
    let attention = if active {
        Attention::Selected
    } else if unread {
        Attention::Active
    } else {
        Attention::Normal
    };
    let st = state.clone();
    let open = id.clone();
    let (mst, mid) = (state.clone(), id.clone());
    let partner_id = if group {
        None
    } else {
        s.store.dm_partner(channel).map(|u| u.id.clone())
    };
    // `isOfficialChannel`: a DM with an official account says so
    let official = !group && s.store.dm_partner(channel).is_some_and(|u| u.official);
    // (lane rtlfix) a group: `GroupPicture` (icon, else initials on primary)
    let row_id = gpui::ElementId::Name(SharedString::from(format!("conv:{id}")));
    // the dot's hole: the channel list, with the row's own fill over it
    let ring = match attention {
        Attention::Selected => super::avatar::Ring::on(tok::bg_sidebar()).tint(tok::nav_selected()),
        _ => super::avatar::Ring::on(tok::bg_sidebar())
            .hover(menu_button_group(&row_id), tok::nav_hover()),
    };
    // (lane worn) a DM: the person's `AvatarDecoration size 32` round the
    // picture, and their name in its style (`nameStyle`: font, colours,
    // effect, still)
    let partner = if group {
        None
    } else {
        s.store.dm_partner(channel)
    };
    let partner_style = partner.and_then(|u| u.style.as_ref());
    // their nameplate behind the row, as in a member list
    let plate_key = SharedString::from(format!("plate-conv:{id}"));
    let pointed = crate::ui::profile::worn::hovered(&plate_key);
    let plate = crate::ui::profile::worn::nameplate(
        s,
        partner_style,
        pointed && crate::ui::profile::looks::motion(cx),
        if attention == Attention::Selected {
            tok::bg_sidebar().blend(tok::nav_selected())
        } else if pointed {
            tok::bg_sidebar().blend(tok::nav_hover())
        } else {
            tok::bg_sidebar()
        },
        8.,
    );
    let plated = plate.is_some();
    let plate_ink = tok::current().plate_ink;
    let picture = if group {
        super::avatar::chat_picture(s, &id, url, &name, 32.)
    } else {
        crate::ui::profile::worn::person(
            s,
            partner_style,
            32.,
            &format!("conv:{id}"),
            url,
            presence,
            ring,
            &p,
            cx,
        )
    };
    let name_look = crate::ui::profile::name_style::NameLook::of(partner_style, true);
    let styled =
        name_look.font.is_some() || name_look.has_own_colour() || name_look.effect.is_some();
    let name_ink = match attention {
        _ if plated => plate_ink,
        Attention::Muted => tok::fg_muted(),
        Attention::Normal => tok::fg_secondary(),
        Attention::Active | Attention::Selected => tok::fg_primary(),
    };
    let name_weight = if attention == Attention::Selected {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::MEDIUM
    };
    menu_button_over(row_id, attention, picture, true, plate)
        .h(px(44.))
        .when(plated, |d| {
            d.on_hover(crate::ui::profile::worn::track_hover(plate_key))
        })
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.navigate(Route::Conversation(open.clone()), cx)
            })
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .justify_center()
                .when(super::is_rtl(), |d| d.items_end())
                .child(
                    crate::ui::kit::hrow()
                        .min_w_0()
                        .gap(px(4.))
                        .child(div().min_w_0().truncate().map(|d| {
                            if styled {
                                d.overflow_hidden().map(crate::ui::profile::name_style::room).child(
                                    crate::ui::profile::name_style::styled_name(
                                        name.clone(),
                                        name_look,
                                        15.,
                                        20.,
                                        name_weight,
                                        name_ink,
                                    ),
                                )
                            } else {
                                d.child(crate::ui::dir_text::auto_one(&name))
                            }
                        }))
                        .when(official, |d| d.child(crate::ui::profile::official_label())),
                )
                .when(!line.is_empty(), |d| {
                    d.child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::NORMAL)
                            .when(plated, |d| d.text_color(plate_ink))
                            .child(status_words(s, partner, &line, 14.)),
                    )
                })
                .children(activity),
        )
        // (0072) somebody plays in this chat
        .children(super::activity::shown::in_row(&id))
        .when(!active && unread, |d| d.child(alert(mentions)))
        // DM: the person's menu for this row; group: the channel's menu
        .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
            if group {
                super::menus::open_channel_menu(&mst, &mid, ev.position, window, cx);
            } else if let Some(user) = partner_id.clone() {
                let target = super::menus::UserMenuTarget {
                    user,
                    channel: Some(mid.clone()),
                    ..Default::default()
                };
                super::menus::open_user_menu(&mst, target, ev.position, window, cx);
            }
        })
        .into_any_element()
}

/// The emoji of a person's status, a custom one as its picture.
pub fn status_emoji(s: &AppState, u: &v0::User, size: f32) -> Option<AnyElement> {
    let emoji = u
        .status
        .as_ref()?
        .emoji
        .as_deref()
        .filter(|e| !e.is_empty())?;
    let files = s.config.as_ref().and_then(|c| c.files_url());
    let files = files.as_deref().map(|f| f.trim_end_matches('/'));
    Some(super::menus::account::emoji_mark(emoji, files, size))
}

/// A status line (`statusLine`): the emoji, then `line` in its own direction.
pub fn status_words(s: &AppState, u: Option<&v0::User>, line: &str, size: f32) -> AnyElement {
    let words = crate::ui::dir_text::name_one(line);
    match u.and_then(|u| status_emoji(s, u, size)) {
        None => words.into_any_element(),
        Some(mark) => crate::ui::kit::hrow()
            .min_w_0()
            .gap(px(4.))
            .child(mark)
            .child(div().min_w_0().truncate().child(words))
            .into_any_element(),
    }
}

/// A person's status line: their own text, else their presence.
pub fn status_text(u: &v0::User) -> String {
    if let Some(text) = u
        .status
        .as_ref()
        .and_then(|s| s.text.clone())
        .filter(|t| !t.is_empty())
    {
        return text;
    }
    let presence = u
        .status
        .as_ref()
        .and_then(|s| s.presence.as_ref())
        .map(|p| format!("{p:?}"));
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
    let Some(server) = s.store.servers.get(server_id) else {
        return v_flex().into_any_element();
    };
    // the open channel as this list knows it (split view's side: its own)
    let current = match list_route(s) {
        Route::Conversation(c) | Route::Channel { channel: c, .. } => Some(c),
        _ => None,
    };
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
    // (lane dnd) drag to reorder (dnd/channels.rs): this frame's slot and look
    let dnd_handle = super::messages::unread_callout::handle(server_id);
    let dnd = super::dnd::channels::begin_list(
        server_id,
        columns == 1 && super::dnd::channels::can_reorder(s, server_id),
        &dnd_handle,
    );
    let mut sections: Vec<(usize, AnyElement)> = Vec::new();
    // the server's events, first row; the rows above the channels stand
    // together, over them without a line (Maher 2026-12-22). The rules are
    // the rules channel itself, with their own sign, not a second row here
    let mut top: Vec<AnyElement> = Vec::new();
    top.extend(super::pages::events::events_link(state, server_id, cx));
    // (lane pagesx) `TournamentsLink`, then the Lobby, then `ServerStats`
    top.extend(super::pages::server_rows::tournaments_link(
        state, server_id, cx,
    ));
    top.extend(super::pages::lobby::lobby_link(state, server_id, cx));
    top.extend(super::pages::server_rows::server_stats(
        state, server_id, cx,
    ));
    let has_top = !top.is_empty();
    if has_top {
        list = list.child(v_flex().flex_none().pt(px(12.)).gap(px(2.)).children(top));
    }

    for (category, channels) in
        super::dnd::channels::order(server_id, s.store.server_layout(server))
    {
        let channels: Vec<String> = channels
            .into_iter()
            .filter(|id| {
                matches!(
                    s.store.channels.get(id),
                    Some(v0::Channel::TextChannel { parent: None, .. })
                )
            })
            // viewing as a role: only the channels that role can see
            .filter(|id| !viewing || perms.can(id, Permission::ViewChannel))
            .collect();
        if viewing && category.is_some() && channels.is_empty() {
            continue;
        }
        // CategorySection: 16 px above a titled one, 12 px above the server's own
        let mut section = v_flex()
            .flex_none()
            .gap(px(2.))
            .pt(px(if category.is_some() { 16. } else { 12. }));
        if category.is_none() && channels.is_empty() && !dnd.show_empty_default {
            continue;
        }
        section = section
            .relative()
            .child(super::dnd::channels::section_probe(
                category
                    .as_ref()
                    .map(|(c, _)| c.as_str())
                    .unwrap_or("default"),
                &dnd_handle,
            ));
        // (lane voicex) its share of the columns' height
        let weight = channels.len() + 1;
        let mut pieces: Vec<AnyElement> = Vec::new();
        let top = if category.is_some() { 16. } else { 12. };
        // a titled category opens and closes (`layout` section state, open by
        // default); closed, it keeps the channels with news and the open one
        let open = match &category {
            Some((cat_id, _)) => crate::logic::stores()
                .lock()
                .layout
                .get_section_state(cat_id, true),
            None => true,
        };
        if let Some((cat_id, title)) = &category {
            let (st, sid, cid) = (state.clone(), server_id.to_owned(), cat_id.clone());
            let group: SharedString = format!("cat:{cat_id}").into();
            {
                let piece = (crate::ui::kit::hrow()
                    .group(group.clone())
                    .gap(px(4.))
                    // the plus stands over the channels' gears
                    .when(!rtl, |d| d.pr(px(12.)))
                    .when(rtl, |d| d.pl(px(12.)))
                    .child(
                        crate::ui::kit::hrow()
                            .id(SharedString::from(format!("cat-title:{cat_id}")))
                            .on_mouse_down(gpui::MouseButton::Right, {
                                let (st, sid, cid, list) = (
                                    state.clone(),
                                    server_id.to_owned(),
                                    cat_id.clone(),
                                    channels.clone(),
                                );
                                move |ev, window, cx| {
                                    cx.stop_propagation();
                                    super::menus::open_category_menu(
                                        &st,
                                        &sid,
                                        &cid,
                                        list.clone(),
                                        ev.position,
                                        window,
                                        cx,
                                    )
                                }
                            })
                            .flex_1()
                            .min_w_0()
                            .h(px(24.))
                            .when(!rtl, |d| d.pl(px(18.)).pr(px(8.)))
                            .when(rtl, |d| d.pr(px(18.)).pl(px(8.)))
                            .gap(px(4.))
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
                                            crate::logic::stores().lock().update("layout", |st| {
                                                st.layout.toggle_section_state(&c, true)
                                            });
                                        },
                                        cx,
                                    );
                                }
                            })
                            .text_size(px(14.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tok::fg_muted())
                            .hover(|d| d.text_color(tok::fg_primary()))
                            .when(private_category(s, server, cat_id), |d| {
                                d.child(icon("lock-simple", 13.))
                            })
                            .child(div().min_w_0().truncate().child(title.clone()))
                            // the chevron points down while open, along the line when closed
                            // (lane motion: turns 90 degrees, --transitions-fast)
                            .child(crate::ui::kit::presence::tweened(
                                SharedString::from(format!("cat-chevron:{cat_id}")),
                                if open { 1. } else { 0. },
                                120,
                                crate::ui::kit::presence::Curve::Standard,
                                move |v| {
                                    let turn = std::f32::consts::FRAC_PI_2
                                        * v
                                        * if rtl { -1. } else { 1. };
                                    icon(if rtl { "caret-left" } else { "caret-right" }, 12.)
                                        .transform(gpui::Transformation::rotate(gpui::radians(
                                            turn,
                                        )))
                                        .into_any_element()
                                },
                            )),
                    )
                    .when(manage, |d| {
                        // (lane motion) `opacity 120ms ease` while the pointer is on the row
                        let touch = SharedString::from(format!("cat-row:{cat_id}"));
                        let add_id = SharedString::from(format!("add-channel:{cat_id}"));
                        d.relative()
                            .child(crate::ui::kit::presence::touch_layer(
                                touch.clone(),
                                120,
                                crate::ui::kit::presence::Curve::Ease,
                                move |o| {
                                    tool_button(add_id, "plus", t("Create channel").into_owned())
                                        .opacity(o)
                                        // `&:focus-within > button`: a keyboard focus shows it too (Tab; Enter or Space creates)
                                        .tab_index(0)
                                        .on_mouse_down(gpui::MouseButton::Left, |_, w, _| {
                                            w.prevent_default()
                                        })
                                        .focus_visible(|st| {
                                            st.opacity(1.).shadow(
                                                crate::ui::kit::surface::focus_ring(
                                                    tok::current().focus,
                                                ),
                                            )
                                        })
                                        .on_click(move |_, window, cx| {
                                            cx.stop_propagation();
                                            super::modals::create_channel(
                                                window,
                                                cx,
                                                &st,
                                                &sid,
                                                Some(cid.clone()),
                                            );
                                        })
                                        .into_any_element()
                                },
                            ))
                            .child(crate::ui::kit::presence::touch_sensor(touch))
                    }))
                .into_any_element();
                let piece = super::dnd::channels::head(cat_id, piece, &dnd);
                if columns > 1 {
                    pieces.push(piece)
                } else {
                    section = section.child(piece)
                }
            };
        }
        let toggle_key = category.as_ref().map(|(cid, _)| format!("cat:{cid}"));
        let mut moving = 0;
        for id in channels {
            // the forum of an open post stays marked, like the channel of a thread
            let active = current.as_deref() == Some(id.as_str())
                || current
                    .as_deref()
                    .and_then(|c| super::channel_glyph::parent(s, c))
                    .as_deref()
                    == Some(id.as_str());
            let news = s.store.is_unread(&id) && !super::menus::prefs::is_muted(cx, &s.store, &id);
            let mentions = s.store.mentions_in(&id);
            let kept = active || news || mentions > 0;
            if (!open && !kept && !super::dnd::channels::is_slot(&id))
                || (dnd.folded && category.is_some())
            {
                continue;
            }
            let row = channel_entry(state, s, server_id, &id, active, cx);
            let row = super::messages::unread_callout::mark(
                &id,
                !active && (news || mentions > 0),
                mentions,
                row,
            );
            match &toggle_key {
                Some(key) => {
                    let ix = moving;
                    if !kept {
                        moving += 1;
                    }
                    {
                        let piece = (crate::ui::kit::presence::list_item(
                            div().child(row),
                            key,
                            crate::ui::kit::motion::MotionArea::ChannelList,
                            ix,
                            kept,
                            cx,
                        ))
                        .into_any_element();
                        let piece = super::dnd::channels::row(&id, piece, &dnd);
                        if columns > 1 {
                            pieces.push(piece)
                        } else {
                            section = section.child(piece)
                        }
                    };
                }
                None => {
                    let piece = super::dnd::channels::row(&id, (row).into_any_element(), &dnd);
                    if columns > 1 {
                        pieces.push(piece)
                    } else {
                        section = section.child(piece)
                    }
                }
            }
        }
        if columns > 1 {
            // row by row, so a long category runs on in the next column
            let _ = (weight, section);
            for (i, piece) in pieces.into_iter().enumerate() {
                let piece = div()
                    .pb(px(2.))
                    .when(i == 0, |d| d.pt(px(top)))
                    .child(piece);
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
        list = list.child(
            crate::ui::kit::hrow()
                .w_full()
                .items_start()
                .gap(px(12.))
                .children(cols),
        );
    }

    // ServerInfo: the name and the arrow; a click on the row opens the
    // server's menu under it
    let name = server.name.clone();
    let (hst, hid) = (state.clone(), server_id.to_owned());
    // (lane features) `Header image`: the server's banner, 16:9, the name on its fade
    let banner = server
        .banner
        .as_ref()
        .and_then(|f| super::avatar::file_url(s, f));
    let on_banner = banner.is_some();
    // the foot of the picture is dark on every theme
    let white_words = on_banner;
    let white = gpui::white();
    let header_bounds = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<gpui::Pixels>>));
    v_flex()
        .size_full()
        .child(banner_or_header(
            banner,
            crate::ui::kit::hrow()
                .id("server-header")
                .group("server-header")
                .on_mouse_down(gpui::MouseButton::Left, {
                    let (st, id, hb) = (hst.clone(), hid.clone(), header_bounds.clone());
                    move |ev, window, cx| {
                        // `contextMenuPlacement: "bottom"`: centred under the header, 5 px off
                        let at = hb
                            .get()
                            .map(|b: gpui::Bounds<gpui::Pixels>| {
                                gpui::point(b.center().x, b.bottom() + px(5.))
                            })
                            .unwrap_or(ev.position);
                        super::menus::server::open_server_menu_below(
                            &st,
                            &id,
                            Some(server_info(&st, &id)),
                            at,
                            window,
                            cx,
                        )
                    }
                })
                .relative()
                .child({
                    let hb = header_bounds.clone();
                    gpui::canvas(move |b, _, _| hb.set(Some(b)), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                })
                .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                    super::menus::open_server_menu(
                        &hst,
                        &hid,
                        Some(server_info(&hst, &hid)),
                        ev.position,
                        window,
                        cx,
                    )
                })
                .flex_1()
                .min_w_0()
                .h(px(36.))
                .py(px(3.))
                .when(!on_banner, |d| d.mx(px(-8.)))
                .px(px(8.))
                .gap(px(6.))
                .rounded(px(6.))
                .map(crate::ui::kit::justify_row_start)
                .cursor_pointer()
                // `ServerStatusBadges` before the name, xs (16 px)
                .children(crate::ui::profile::server_status_badges(
                    server.flags as u32,
                    16.,
                    "server-sidebar",
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(super::is_rtl(), |d| d.text_right())
                        .text_size(px(15.))
                        .line_height(px(22.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if white_words {
                            white
                        } else {
                            tok::fg_primary()
                        })
                        // (lane setx) dir="auto", "…" on the end side (dir_text::auto_one)
                        .when(crate::ui::dir_text::has_arabic(&name), |d| {
                            d.flex().when(super::is_rtl(), |d| d.justify_end())
                        })
                        .child(crate::ui::dir_text::auto_one(&name)),
                )
                .child(
                    div()
                        .size(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(if white_words {
                            white.opacity(0.9)
                        } else {
                            tok::icon_neutral()
                        })
                        .group_hover("server-header", move |d| {
                            d.text_color(if white_words {
                                white
                            } else {
                                tok::icon_hover()
                            })
                        })
                        .child(icon("caret-down", 18.)),
                ),
        ))
        .children(view_as_banner(s, server_id))
        .child(
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                // (fixI) no scrollbar on the channel list: bars are only on
                // the chat and the member list (ui/scrolling.rs)
                .children(super::dnd::channels::controller(state, s, server_id))
                .children(super::messages::unread_callout::callout(
                    server_id,
                    &super::colors(cx),
                    cx,
                )),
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
    let _rtl = super::is_rtl();
    let roles: Vec<(String, Option<gpui::Hsla>)> = view
        .role_ids
        .iter()
        .filter_map(|id| server.roles.get(id))
        .map(|r| {
            (
                r.name.clone(),
                r.colour.as_deref().and_then(super::chat::css_colour),
            )
        })
        .collect();
    let mut names = crate::ui::kit::hrow().flex_wrap();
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
        crate::ui::kit::hrow()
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
            .child(icon("eye", 18.))
            .child(
                crate::ui::kit::hrow()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .gap(px(4.))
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
    // (lane fixQ) the settings gear turns on hover, as every gear does
    let gear = crate::ui::kit::alive::is_gear(glyph);
    div()
        .id(id.clone())
        .relative()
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
        .map(|d| {
            if gear {
                d.child(crate::ui::kit::alive::layer(
                    id.clone(),
                    crate::ui::kit::alive::GEAR,
                    |pose| {
                        icon("gear-six", 16.)
                            .transform(pose.transformation())
                            .into_any_element()
                    },
                ))
                .child(crate::ui::kit::alive::sensor(id))
            } else {
                d.child(icon(glyph, 16.))
            }
        })
}

/// The channels of a server as the list shows them, top to bottom: a
/// closed category keeps only those with news and the open one (the web's
/// `visibleChannels`, for the channel and unread shortcuts).
pub fn visible_channels(s: &AppState, server_id: &str) -> Vec<String> {
    let Some(server) = s.store.servers.get(server_id) else {
        return Vec::new();
    };
    let current = s.current_channel();
    let perms = view_perms(s, server_id);
    let viewing = perms_view(server_id).is_some();
    let mut out = Vec::new();
    for (category, channels) in s.store.server_layout(server) {
        let open = match &category {
            Some((cat_id, _)) => crate::logic::stores()
                .lock()
                .layout
                .get_section_state(cat_id, true),
            None => true,
        };
        for id in channels {
            if !matches!(
                s.store.channels.get(&id),
                Some(v0::Channel::TextChannel { parent: None, .. })
            ) {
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
pub fn occupancy(count: usize, maximum: Option<usize>, rtl: bool) -> Option<AnyElement> {
    if maximum.is_none() && count == 0 {
        return None;
    }
    let full = maximum.is_some_and(|m| count >= m);
    let tip = if full {
        t("This voice channel is full.").into_owned()
    } else if let Some(m) = maximum {
        super::tf(
            "{0} of {1} participants",
            &[
                zrzur_i18n::Arg::Int(count as i64),
                zrzur_i18n::Arg::Int(m as i64),
            ],
        )
    } else {
        t("Participants").into_owned()
    };
    // (lane features, coordinator) "count | limit" keeps two digits; without
    // a limit the plain count ("1", not "01"). The web pads both (VoiceOccupancy.tsx `pad`).
    let padded = maximum.is_some();
    let cell = move |n: usize| {
        div().px(px(5.)).child(if padded {
            format!("{n:02}")
        } else {
            n.to_string()
        })
    };
    Some(
        crate::ui::kit::hrow()
            .id("voice-occupancy")
            .flex_none()
            .h(px(18.))
            .rounded(px(6.))
            .overflow_hidden()
            .text_size(px(11.))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .border_1()
            .border_color(if full {
                tok::status_warning().opacity(0.45)
            } else {
                tok::border_subtle()
            })
            .text_color(if full {
                tok::status_warning()
            } else {
                tok::fg_secondary()
            })
            .bg(super::frame::mix(tok::fg_primary(), tok::bg_raised(), 0.08))
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            .child(cell(count))
            .children(maximum.map(|m| {
                cell(m)
                    .h_full()
                    .flex()
                    .items_center()
                    .text_color(if full {
                        tok::status_warning()
                    } else {
                        tok::fg_muted()
                    })
                    .bg(super::frame::mix(tok::fg_primary(), tok::bg_frame(), 0.04))
                    .when(!rtl, |d| d.border_l_1())
                    .when(rtl, |d| d.border_r_1())
                    .border_color(tok::border_subtle())
            }))
            .into_any_element(),
    )
}

/// A category kept from people with no role (`isPrivateCategory`)
fn private_category(s: &AppState, server: &v0::Server, id: &str) -> bool {
    server
        .categories
        .iter()
        .flatten()
        .find(|c| c.id == id)
        .is_some_and(|c| visibility::is_private(s, &server.id, &visibility::category_overrides(c)))
}

/// `lockBadge`: a small lock on the bottom corner of a channel's icon, cut
/// out of the row behind it so it reads as part of the icon
fn lock_badge(active: bool, rtl: bool) -> gpui::Div {
    div()
        .absolute()
        .bottom(px(-3.))
        .when(!rtl, |d| d.right(px(-4.)))
        .when(rtl, |d| d.left(px(-4.)))
        .size(px(13.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(tok::bg_sidebar())
        .when(active, |d| d.bg(tok::nav_selected()))
        .text_color(tok::fg_muted())
        .child(icon("lock-simple", 10.))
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
    // a muted channel only shows mentions
    let muted = super::menus::prefs::is_muted(cx, &s.store, id);
    let mentions = s.store.mentions_in(id);
    let unread = mentions > 0 || (!muted && s.store.is_unread(id));
    let in_call = crate::voice::current_channel(cx).as_deref() == Some(id);
    // ServerSidebar.tsx `locked`: read-only for you, or a room you can't join;
    // `hidden`: kept from people with no role, so private rooms read as
    // private everywhere. Both wear a small lock on the icon's corner
    let locked = if is_voice && perms_view(server_id).is_some() {
        !perms.can(id, Permission::Connect)
    } else if is_voice {
        !super::modals::voice_dialogs::can_join(&s.store, id, s.store.me.as_deref())
    } else {
        !perms.can(id, Permission::SendMessage)
    };
    let private = visibility::is_private(s, server_id, &visibility::channel_overrides(s, id));
    let closed_voice = is_voice && locked;
    let attention = if active {
        Attention::Selected
    } else if in_call || (unread && !muted) {
        Attention::Active
    } else if locked || muted {
        Attention::Muted
    } else {
        Attention::Normal
    };
    // (lane features) channelGlyph.ts: a room maker shows "speaker-plus"
    let maker = is_voice && crate::voice::is_room_maker(state, id, cx);
    // (fixV) ServerSidebar.tsx: a locked room shows a lock instead of the speaker
    let locked_room = voice.as_ref().is_some_and(|v| v.locked);
    let glyph = if maker {
        "speaker-plus"
    } else if locked_room {
        "lock-simple"
    } else {
        super::channel_glyph::channel_glyph(s, id)
    };
    let rules = s
        .store
        .servers
        .get(server_id)
        .is_some_and(|sv| sv.rules_channel.as_deref() == Some(id));
    let group: SharedString = format!("ch:{id}").into();
    let st = state.clone();
    let route = Route::Channel {
        server: server_id.to_owned(),
        channel: id.to_owned(),
    };
    let join = id.to_owned();
    let (mst, mid) = (state.clone(), id.to_owned());

    let row = menu_button(
        SharedString::from(format!("ch-row:{id}")),
        attention,
        div()
            .relative()
            .flex_none()
            .when(in_call, |d| d.text_color(tok::presence_online()))
            .child(if rules {
                let colour = if attention == Attention::Selected {
                    tok::fg_primary()
                } else {
                    tok::fg_secondary()
                };
                crate::ui::kit::icon::rules_icon(20., colour).into_any_element()
            } else {
                icon(glyph, 20.).into_any_element()
            })
            .when(locked || private, |d| d.child(lock_badge(active, rtl))),
        true,
    )
    .mx_0()
    .when(closed_voice, |d| {
        d.tooltip(crate::ui::kit::tooltip::tooltip(
            t("You can't join this voice channel").into_owned(),
        ))
    })
    .on_click(move |_, _, cx| {
        if closed_voice {
            return;
        }
        // (lane features) ServerSidebar.tsx: a room maker's own page is not
        // opened; joining makes the room, opens and joins it
        if !maker {
            st.update(cx, |s, cx| s.navigate(route.clone(), cx));
        }
        if is_voice && crate::voice::current_channel(cx).as_deref() != Some(join.as_str()) {
            crate::voice::join(&st, &join, cx);
        }
    })
    // while the tools show, the name makes room for them
    .when(tools && active, |d| {
        d.when(!rtl, |d| d.pr(px(64.))).when(rtl, |d| d.pl(px(64.)))
    })
    .when(tools && !active, |d| {
        d.group_hover(group.clone(), |d| {
            if rtl { d.pl(px(64.)) } else { d.pr(px(64.)) }
        })
    })
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(rtl, |d| d.text_right())
            // (lane setx) dir="auto", "…" on the end side
            .when(crate::ui::dir_text::has_arabic(&name), |d| {
                d.flex().when(rtl, |d| d.justify_end())
            })
            .child(crate::ui::dir_text::auto_one(&name)),
    )
    // (fixK) Discord's call timer: how long the call has been going; the
    // tools take its place too, all of it: the name gets that room
    .children(
        (is_voice && !(tools && active))
            .then(|| super::voice::preview::call_timer(state, id, cx))
            .flatten()
            .map(|timer| {
                div()
                    .flex_none()
                    .group_hover(group.clone(), move |d| {
                        if tools { d.absolute().opacity(0.) } else { d }
                    })
                    .child(timer)
            }),
    )
    // VoiceOccupancy: the people in it, and the limit; the tools take its place
    .children(
        voice
            .as_ref()
            .filter(|_| !(tools && active))
            .and_then(|info| {
                let count = s.store.voice.get(id).map(|l| l.len()).unwrap_or(0);
                occupancy(
                    count,
                    info.max_users.map(|m| m as usize).filter(|m| *m > 0),
                    rtl,
                )
                .map(|pill| {
                    div()
                        .flex_none()
                        // `hover-hide`: gone while the row is hovered
                        .group_hover(group.clone(), move |d| {
                            if tools { d.absolute().opacity(0.) } else { d }
                        })
                        .child(pill)
                })
            }),
    )
    // (0072) somebody plays in this chat
    .children(
        (!is_voice && !(tools && active))
            .then(|| super::activity::shown::in_row(id))
            .flatten()
            .map(|sign| {
                div()
                    .flex_none()
                    .group_hover(group.clone(), move |d| {
                        if tools { d.absolute().opacity(0.) } else { d }
                    })
                    .child(sign)
            }),
    )
    .when(!active && unread && mentions > 0, |d| {
        d.child(
            div()
                .group_hover(group.clone(), |d| d.opacity(0.))
                .child(alert(mentions)),
        )
    })
    .when(!active && unread && mentions == 0, |d| {
        d.child(
            div()
                .group_hover(group.clone(), |d| d.opacity(0.))
                .child(alert(0)),
        )
    })
    .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
        cx.stop_propagation();
        super::menus::open_channel_menu(&mst, &mid, ev.position, window, cx)
    });

    let tools_el = tools.then(|| {
        let (ist, ich) = (state.clone(), id.to_owned());
        let (est, ech) = (state.clone(), id.to_owned());
        crate::ui::kit::hrow()
            .absolute()
            .top_0()
            .h_full()
            .when(!rtl, |d| d.right(px(4.)))
            .when(rtl, |d| d.left(px(4.)))
            .gap(px(2.))
            .when(!active, |d| {
                d.opacity(0.).group_hover(group.clone(), |d| d.opacity(1.))
            })
            .when(can_invite, |d| {
                d.child(
                    tool_button(
                        SharedString::from(format!("ch-invite:{id}")),
                        "user-plus",
                        t("Create invite").into_owned(),
                    )
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        super::modals::create_invite(window, cx, &ist, &ich);
                    }),
                )
            })
            .when(can_edit, |d| {
                d.child(
                    tool_button(
                        SharedString::from(format!("ch-settings:{id}")),
                        "gear-six",
                        t("Open channel settings").into_owned(),
                    )
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let target = crate::state::SettingsTarget::Channel {
                            channel: ech.clone(),
                            page: "overview".into(),
                        };
                        est.update(cx, |s, cx| s.open_settings(target, cx));
                    }),
                )
            })
    });

    v_flex()
        .flex_none()
        .gap(px(4.))
        .child(super::dnd::channels::face(
            id,
            div()
                .group(group.clone())
                .relative()
                .mx(px(8.))
                .child(row)
                .children(tools_el),
        ))
        // (0072) what runs in the room, under its name
        .children(
            is_voice
                .then(|| super::activity::shown::under_room(id))
                .flatten(),
        )
        .children(if is_voice {
            super::voice_channel::sidebar_participants(state, id, cx)
        } else {
            None
        })
        .into_any_element()
}

/// The header's "Server info" (`ServerInfo.tsx` `openServerInfo`).
fn server_info(
    state: &Entity<AppState>,
    server: &str,
) -> std::rc::Rc<dyn Fn(&mut gpui::Window, &mut App)> {
    let (st, id) = (state.clone(), server.to_owned());
    std::rc::Rc::new(move |window, cx| {
        crate::ui::modals::server_manage::open_server_info(window, cx, &st, &id);
    })
}

thread_local! {
    /// (lane voicex) how many columns `server_list` flows its categories into
    static LIST_COLUMNS: std::cell::Cell<usize> = const { std::cell::Cell::new(1) };
    /// (lane tall) the banner's height in Screen layout's channel-list part
    static BANNER_H: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    /// the place the list being drawn marks as open, when not the app's
    static LIST_ROUTE: std::cell::RefCell<Option<Route>> = const { std::cell::RefCell::new(None) };
}

/// The place the channel list being drawn marks as open (its selected row,
/// and the pinned Events, Tournaments, Lobby and Rules rows): split view's
/// side draws its list for the side's own place ([`channel_list_at`]);
/// every other list follows the app's route.
pub fn list_route(s: &AppState) -> Route {
    list_route_or(&s.route)
}

fn list_route_or(app: &Route) -> Route {
    LIST_ROUTE
        .with(|r| r.borrow().clone())
        .unwrap_or_else(|| app.clone())
}

/// `draw` with `route` as the open place of the lists it draws
fn with_list_route<T>(route: &Route, draw: impl FnOnce() -> T) -> T {
    let before = LIST_ROUTE.with(|r| r.borrow_mut().replace(route.clone()));
    let out = draw();
    LIST_ROUTE.with(|r| *r.borrow_mut() = before);
    out
}

/// [`channel_list`] marking `route` as the open place (split view's side,
/// whose place is not the app's route: the main view's #rules stayed
/// selected, and its Rules row lit, while the side showed #changelog)
pub fn channel_list_at(
    state: &Entity<AppState>,
    server: Option<&str>,
    route: &Route,
    cx: &App,
) -> AnyElement {
    with_list_route(route, || channel_list(state, server, cx))
}

#[cfg(test)]
mod list_route_tests {
    use super::*;

    #[test]
    fn the_side_list_marks_its_own_place() {
        let main = Route::Channel {
            server: "S".into(),
            channel: "rules".into(),
        };
        let side = Route::Channel {
            server: "S".into(),
            channel: "changelog".into(),
        };
        assert_eq!(list_route_or(&main), main);
        let seen = with_list_route(&side, || list_route_or(&main));
        assert_eq!(seen, side);
        // after the side's list, the main list follows the app again
        assert_eq!(list_route_or(&main), main);
    }
}

/// (lane tall) The tallest the server banner gets in Screen layout's
/// channel-list part (16:9 of a narrow part stays as it is)
pub const PART_BANNER_MAX: f32 = 120.;

/// (lane tall) The banner's height in a channel-list part `width` wide:
/// 16:9, at most [`PART_BANNER_MAX`]
pub fn part_banner_height(width: f32) -> f32 {
    if width <= 0. {
        PART_BANNER_MAX
    } else {
        (width * 9. / 16.).min(PART_BANNER_MAX)
    }
}

/// (lane voicex) The channel list in as many 230 px columns as `width`
/// holds (Screen layout's channel-list part, ScreenParts.tsx `ListColumns`)
pub fn channel_list_columns(
    state: &Entity<AppState>,
    server: Option<&str>,
    width: f32,
    cx: &App,
) -> AnyElement {
    let columns = (((width - 24.) + 12.) / (230. + 12.)).floor().max(1.) as usize;
    LIST_COLUMNS.with(|c| c.set(columns));
    BANNER_H.with(|c| c.set(Some(part_banner_height(width))));
    let list = channel_list(state, server, cx);
    LIST_COLUMNS.with(|c| c.set(1));
    BANNER_H.with(|c| c.set(None));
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

//! (lane pages) A server's lobby (`/server/:server/lobby`), ported from
//! `src/interface/lobby`:
//!
//! | web                         | here                                   |
//! |-----------------------------|----------------------------------------|
//! | `Lobby.tsx` `LobbyPage`     | [`Page`] (`Render`)                    |
//! | `Lobby.tsx` `SECTIONS`      | [`Page::section`]                      |
//! | `Lobby.tsx` `ChannelTile`   | [`channel_tile`]                       |
//! | `Lobby.tsx` `ServerAbout`   | [`Page::server_about`]                 |
//! | `LobbyLink.tsx` `LobbyLink` | [`lobby_link`], [`lobby_row_shown`]    |
//! | `LobbyLink.tsx` `RulesLink` | [`rules_link`]                         |
//!
//! Data: the newest message of the news channel
//! (`GET /channels/:id/messages?limit=1`), the newest members
//! (`GET /servers/:id/members?limit=100&newest=true`) and, for the team,
//! every member (`GET /servers/:id/members`); the rest comes from the store.

use crate::ui::side::Side as _;
use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission as P, can, has, server_permissions};
use zrzur_i18n::t;

use super::super::home_kit::{self as kit, hrow, tok};
use super::applications::s as js;
use super::relative::{self, Unit};
use crate::state::{AppState, Route, SettingsTarget};

/// `AUTO_CHANNELS`: main channels when the managers chose none
const AUTO_CHANNELS: usize = 6;
/// `FACES`: faces shown per voice room
const FACES: usize = 4;
const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;
/// `SIDE`: the sections of the side column
const SIDE: [v0::LobbySection; 3] = [
    v0::LobbySection::Live,
    v0::LobbySection::Newcomers,
    v0::LobbySection::Team,
];
/// `DEFAULT_SECTIONS` (`settings/server/lobbySections.ts`)
const DEFAULT_SECTIONS: [v0::LobbySection; 8] = [
    v0::LobbySection::Start,
    v0::LobbySection::News,
    v0::LobbySection::About,
    v0::LobbySection::Live,
    v0::LobbySection::Channels,
    v0::LobbySection::Questions,
    v0::LobbySection::Newcomers,
    v0::LobbySection::Team,
];
/// The server's description folds past this many characters
const ABOUT_FOLD: usize = 280;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `decodeTime` of a ULID
fn ulid_ms(id: &str) -> Option<i64> {
    super::applications::ulid_time(id)
}

fn ts_ms(ts: &impl serde::Serialize) -> i64 {
    // `unix` gives seconds
    crate::ui::settings::server::members::unix(ts) * 1000
}

/// `relative(time)`: minutes, hours or days ago, in the reader's language.
fn relative_ago(time: i64) -> String {
    let minutes = ((now_ms() - time) as f64 / 60_000.).round() as i64;
    if minutes < 60 {
        relative::format(-minutes.max(0), Unit::Minute)
    } else if minutes < 60 * 24 {
        relative::format(-((minutes as f64 / 60.).round() as i64), Unit::Hour)
    } else {
        relative::format(-((minutes as f64 / 60. / 24.).round() as i64), Unit::Day)
    }
}

/// `live(id)`: a message in the last five minutes.
fn live(id: Option<&str>) -> bool {
    id.and_then(ulid_ms).is_some_and(|t| now_ms() - t < 300_000)
}

/// `ago(id)`
fn ago(id: Option<&str>) -> String {
    match id {
        None => t("No messages yet").into_owned(),
        Some(_) if live(id) => t("Active now").into_owned(),
        Some(id) => match ulid_ms(id) {
            Some(when) => zrzur_i18n::t_args(
                "Active {when}",
                &[("when", crate::ui::arg(relative_ago(when)))],
            ),
            None => t("No messages yet").into_owned(),
        },
    }
}

fn readable(s: &AppState, channel: &str) -> bool {
    s.store.channels.contains_key(channel) && can(&s.store, channel, P::ViewChannel)
}

fn name_of(s: &AppState, channel: &str) -> String {
    s.store
        .channels
        .get(channel)
        .and_then(|c| c.name())
        .unwrap_or_default()
        .to_owned()
}

fn is_voice(s: &AppState, channel: &str) -> bool {
    crate::ui::voice_channel::is_voice(s, channel)
}

fn last_id(s: &AppState, channel: &str) -> Option<String> {
    s.store
        .channels
        .get(channel)
        .and_then(|c| zrzur_core::store::last_message_id(c))
        .map(str::to_owned)
}

fn announcement(s: &AppState, channel: &str) -> bool {
    matches!(
        s.store.channels.get(channel),
        Some(v0::Channel::TextChannel {
            announcement: true,
            ..
        })
    )
}

fn open_channel(state: &Entity<AppState>, server: &str, channel: &str, cx: &mut App) {
    let route = Route::Channel {
        server: server.to_owned(),
        channel: channel.to_owned(),
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// `lobbyRowShown`: the lobby row shows once a manager turned it on.
pub fn lobby_row_shown(s: &AppState, server: &str) -> bool {
    s.store
        .servers
        .get(server)
        .and_then(|sv| sv.lobby.as_ref())
        .is_some_and(|l| l.enabled)
}

/// A pinned row at the top of the channel list (`Row`).
fn pinned_row(
    id: impl Into<gpui::ElementId>,
    glyph: AnyElement,
    label: String,
    current: bool,
) -> gpui::Stateful<gpui::Div> {
    crate::ui::sidebar::top_row(id, glyph, label, current)
}

/// `LobbyLink`: the "Lobby" row at the top of the channel list, for
/// everyone, once a manager turned the lobby on.
pub fn lobby_link(state: &Entity<AppState>, server: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    if !lobby_row_shown(s, server) {
        return None;
    }
    let current =
        matches!(&crate::ui::sidebar::list_route(s), Route::Lobby { server: sv } if sv == server);
    let colour = if current {
        tok::fg_primary()
    } else {
        tok::fg_secondary()
    };
    let (st, sv) = (state.clone(), server.to_owned());
    Some(
        pinned_row(
            SharedString::from(format!("lobby-link-{server}")),
            kit::icon("hand-waving", 20., colour).into_any_element(),
            t("Lobby").into_owned(),
            current,
        )
        .on_click(move |_, _, cx| {
            let route = Route::Lobby { server: sv.clone() };
            st.update(cx, |s, cx| s.navigate(route, cx));
        })
        .into_any_element(),
    )
}

// ------------------------------------------------------------- parts

/// `Card`
fn card() -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
}

/// `CardTitle`
fn card_title(text: impl Into<SharedString>) -> gpui::Div {
    hrow()
        .items_center()
        .gap(px(8.))
        .text_size(px(15.))
        .line_height(px(22.))
        .font_weight(FontWeight(650.))
        .text_color(tok::fg_primary())
        .child(text.into())
}

/// `Small`
fn small(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(13.))
        .text_color(tok::fg_muted())
        .child(crate::ui::dir_text::says(text.into()))
}

/// `Dot`: the live mark.
fn dot() -> gpui::Div {
    div()
        .flex_none()
        .size(px(8.))
        .rounded_full()
        .bg(tok::success())
}

/// `TextLink`: a quiet link with its caret.
fn text_link(id: impl Into<gpui::ElementId>, label: String) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .items_center()
        .gap(px(4.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::accent_text())
        .cursor_pointer()
        .child(crate::ui::dir_text::says_line(&label))
        .child(kit::icon("caret-right", 14., tok::accent_text()))
}

/// `Tile`: a channel or room row.
fn tile(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .w_full()
        .items_center()
        .gap(px(10.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(tok::rgba(240, 241, 248, 0.03))
        .border_1()
        .border_color(tok::card_border())
        .cursor_pointer()
        .hover(|d| d.bg(tok::card_bg_hover()))
}

/// `TileIcon`: 24 px, no fill (web Lobby.tsx; Maher 2026-12-15: no icon
/// tiles), the glyph in `--z-accent-text`.
fn tile_icon(glyph: AnyElement) -> gpui::Div {
    div()
        .flex_none()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph)
}

/// `ChannelTile`
fn channel_tile(state: &Entity<AppState>, server: &str, channel: &str, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let rules = s
        .store
        .servers
        .get(server)
        .and_then(|sv| sv.rules_channel.as_deref())
        == Some(channel);
    let glyph: AnyElement = if rules {
        crate::ui::kit::icon::rules_icon(18., tok::accent_text()).into_any_element()
    } else {
        Icon::new(if announcement(s, channel) {
            L::Megaphone
        } else {
            L::Hash
        })
        .size(px(18.))
        .text_color(tok::accent_text())
        .into_any_element()
    };
    let last = last_id(s, channel);
    let is_live = live(last.as_deref());
    let mentions = s.store.mention_count(channel);
    let unread = s.store.is_unread(channel);
    let name = name_of(s, channel);
    let (st, sv, ch) = (state.clone(), server.to_owned(), channel.to_owned());
    tile(SharedString::from(format!("lobby-channel-{channel}")))
        .on_click(move |_, _, cx| open_channel(&st, &sv, &ch, cx))
        .child(tile_icon(glyph))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    kit::auto_dir(&name)
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .truncate(),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if is_live {
                            tok::success()
                        } else {
                            tok::fg_muted()
                        })
                        .truncate()
                        .child(ago(last.as_deref())),
                ),
        )
        .map(|d| {
            if mentions > 0 {
                d.child(
                    div()
                        .flex_none()
                        .min_w(px(20.))
                        .h(px(20.))
                        .px(px(6.))
                        .rounded_full()
                        .bg(tok::danger())
                        .text_color(gpui::white())
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mentions.to_string()),
                )
            } else {
                d.when(unread, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .size(px(8.))
                            .rounded_full()
                            .bg(tok::unread()),
                    )
                })
                .child(kit::icon("caret-right", 16., tok::fg_muted()))
            }
        })
        .into_any_element()
}

/// A tile grid (`Tiles`): two per line.
fn tiles(items: Vec<AnyElement>) -> gpui::Div {
    let mut grid = v_flex().w_full().gap(px(8.));
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let a = items.next();
        let b = items.next();
        grid = grid.child(
            hrow()
                .w_full()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().children(a))
                .child(div().flex_1().min_w_0().children(b)),
        );
    }
    grid
}

// --------------------------------------------------------------- the page

/// One member as the lobby lists them (from `/servers/:id/members`).
#[derive(Clone)]
struct Person {
    id: String,
    name: String,
    roles: Vec<String>,
    joined: i64,
    bot: bool,
}

/// `LobbyPage`
pub struct Page {
    state: Entity<AppState>,
    /// the server the loaded data belongs to
    server: Option<String>,
    /// the news message, keyed by the channel's newest message id
    news: Option<(String, Option<Value>)>,
    newest: Option<Vec<Person>>,
    members: Option<Vec<Person>>,
    faq_query: Entity<InputState>,
    faq_open: HashSet<usize>,
    about_open: bool,
}

impl Page {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let faq_query = cx
            .new(|cx| InputState::new(window, cx).placeholder(t("Search questions").into_owned()));
        cx.subscribe(&faq_query, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            state,
            server: None,
            news: None,
            newest: None,
            members: None,
            faq_query,
            faq_open: HashSet::new(),
            about_open: false,
        }
    }

    /// Development commands: `lobby <server|.>`, `lobby-faq <n>` (opens or
    /// closes a question), `lobby-about` (folds the description).
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        match name {
            "lobby" => {
                let server = match arg.trim() {
                    "." | "" => self.state.read(cx).current_server().map(str::to_owned),
                    id => Some(id.to_owned()),
                };
                if let Some(server) = server {
                    self.state
                        .update(cx, |s, cx| s.navigate(Route::Lobby { server }, cx));
                }
                true
            }
            "lobby-faq" => {
                if let Ok(n) = arg.trim().parse::<usize>()
                    && !self.faq_open.remove(&n)
                {
                    self.faq_open.insert(n);
                }
                cx.notify();
                true
            }
            "lobby-about" => {
                self.about_open = !self.about_open;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    fn people_of(answer: &Value) -> Vec<Person> {
        let users: HashMap<String, &Value> = answer
            .get("users")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|u| (js(u, "_id").to_owned(), u))
            .collect();
        answer
            .get("members")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let id = m.get("_id")?.get("user")?.as_str()?.to_owned();
                let user = users.get(&id);
                let nick = js(m, "nickname");
                let name = if !nick.is_empty() {
                    nick.to_owned()
                } else {
                    user.map(|u| {
                        if js(u, "display_name").is_empty() {
                            js(u, "username").to_owned()
                        } else {
                            js(u, "display_name").to_owned()
                        }
                    })
                    .unwrap_or_default()
                };
                Some(Person {
                    name,
                    roles: m
                        .get("roles")
                        .and_then(Value::as_array)
                        .map(|l| {
                            l.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                    joined: super::applications::stamp_ms(m.get("joined_at")).unwrap_or(0),
                    bot: user.is_some_and(|u| u.get("bot").is_some_and(|b| !b.is_null())),
                    id,
                })
            })
            .collect()
    }

    /// The people of an answer whom the store does not know yet: without them
    /// a name has no style and a picture no frame until their chat was opened.
    fn keep_looks<'a>(
        &self,
        server: &str,
        answer: &Value,
        people: impl Iterator<Item = &'a str>,
        cx: &mut Context<Self>,
    ) {
        let s = self.state.read(cx);
        let new: std::collections::HashSet<&str> = people
            .filter(|id| s.store.user(id).is_none() || s.store.member(server, id).is_none())
            .take(200)
            .collect();
        let list = |key: &str| {
            answer
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        let users = list("users")
            .filter(|u| new.contains(js(u, "_id")))
            .filter_map(|u| serde_json::from_value::<v0::User>(u.clone()).ok())
            .filter(|u| s.store.user(&u.id).is_none())
            .collect();
        let members = list("members")
            .filter(|m| m.get("_id").is_some_and(|id| new.contains(js(id, "user"))))
            .filter_map(|m| serde_json::from_value::<v0::Member>(m.clone()).ok())
            .filter(|m| s.store.member(server, &m.id.user).is_none())
            .collect();
        crate::ui::panels::absorb(&self.state, users, members, cx);
    }

    /// Loads what the store does not hold, once per server (the news again
    /// when its channel has a newer message).
    fn ensure(
        &mut self,
        server: &str,
        sections: &[v0::LobbySection],
        news: Option<(String, String)>,
        team: bool,
        cx: &mut Context<Self>,
    ) {
        if self.server.as_deref() != Some(server) {
            self.server = Some(server.to_owned());
            self.news = None;
            self.newest = None;
            self.members = None;
            self.faq_open.clear();
            self.about_open = false;
        }
        if let Some((channel, last)) = news
            && self.news.as_ref().map(|n| n.0.as_str()) != Some(last.as_str())
        {
            self.news = Some((last.clone(), None));
            let sv = server.to_owned();
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.latest_message_json(&channel).await },
                move |this: &mut Self, r, cx| {
                    if this.server.as_deref() != Some(sv.as_str()) {
                        return;
                    }
                    let message = r.ok().and_then(|v| {
                        let list = if v.is_array() {
                            v
                        } else {
                            v.get("messages").cloned().unwrap_or(Value::Null)
                        };
                        list.as_array().and_then(|l| l.first().cloned())
                    });
                    this.news = Some((last, message));
                    cx.notify();
                },
            );
        }
        if sections.contains(&v0::LobbySection::Newcomers) && self.newest.is_none() {
            self.newest = Some(vec![]);
            let sv = server.to_owned();
            let id = server.to_owned();
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.newest_members_json(&id, 100).await },
                move |this: &mut Self, r, cx| {
                    if this.server.as_deref() == Some(sv.as_str()) {
                        let answer = r.unwrap_or(Value::Null);
                        let people = Self::people_of(&answer);
                        this.keep_looks(&sv, &answer, people.iter().map(|p| p.id.as_str()), cx);
                        this.newest = Some(people);
                        cx.notify();
                    }
                },
            );
        }
        if team && self.members.is_none() {
            self.members = Some(vec![]);
            let sv = server.to_owned();
            let id = server.to_owned();
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.members_json(&id).await },
                move |this: &mut Self, r, cx| {
                    if this.server.as_deref() == Some(sv.as_str()) {
                        let answer = r.unwrap_or(Value::Null);
                        let people = Self::people_of(&answer);
                        // only those with a role: a large server has many others
                        let some = people.iter().filter(|p| !p.roles.is_empty());
                        this.keep_looks(&sv, &answer, some.map(|p| p.id.as_str()), cx);
                        this.members = Some(people);
                        cx.notify();
                    }
                },
            );
        }
    }

    /// `ServerAbout`: the server's own description, folded when long.
    fn server_about(&self, server: &str, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let long = text.chars().count() > ABOUT_FOLD;
        let shown: String = if long && !self.about_open {
            text.chars().take(ABOUT_FOLD).collect::<String>() + "…"
        } else {
            text.to_owned()
        };
        let s = self.state.read(cx);
        let ctx = crate::ui::markdown::Ctx {
            store: &s.store,
            server: Some(server),
            p: &p,
            key: "lobby-server-about",
        };
        let body = crate::ui::markdown::render(&ctx, &zrzur_markdown::parse(&shown));
        let w = cx.entity().downgrade();
        card()
            .child(card_title(t("About this server").into_owned()))
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .text_color(tok::fg_secondary())
                    .child(body),
            )
            .when(long, |d| {
                d.child(
                    text_link(
                        "lobby-about-fold",
                        if self.about_open {
                            t("Show less")
                        } else {
                            t("Show more")
                        }
                        .into_owned(),
                    )
                    .on_click(move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| {
                            v.about_open = !v.about_open;
                            cx.notify();
                        });
                    }),
                )
            })
            .into_any_element()
    }
}

/// What the page works out from the store before it draws.
struct Facts {
    lobby: v0::ServerLobby,
    appearance: v0::LobbyAppearance,
    sections: Vec<v0::LobbySection>,
    main_channels: Vec<String>,
    jump_back: Vec<String>,
    voice_rooms: Vec<(String, Vec<String>)>,
    rules: Option<String>,
    intro: Option<String>,
    first_voice: Option<String>,
    news_channel: Option<String>,
    invite_channel: Option<String>,
    can_manage: bool,
}

fn facts(s: &AppState, server: &v0::Server) -> Facts {
    let lobby = server.lobby.clone().unwrap_or_default();
    let appearance = lobby.appearance.clone().unwrap_or_default();
    let sections: Vec<v0::LobbySection> = if lobby.hide_sections {
        vec![]
    } else if !lobby.sections.is_empty() {
        lobby.sections.clone()
    } else {
        DEFAULT_SECTIONS.to_vec()
    };
    let channels: Vec<String> = server
        .channels
        .iter()
        .filter(|c| readable(s, c))
        .cloned()
        .collect();
    let chosen: Vec<String> = lobby
        .channels
        .iter()
        .filter(|c| readable(s, c))
        .cloned()
        .collect();
    let main_channels: Vec<String> = if !chosen.is_empty() {
        chosen
            .into_iter()
            .take(appearance.channel_limit.map(|n| n as usize).unwrap_or(9))
            .collect()
    } else {
        let mut list: Vec<String> = channels
            .iter()
            .filter(|c| !is_voice(s, c))
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            last_id(s, b)
                .unwrap_or_default()
                .cmp(&last_id(s, a).unwrap_or_default())
        });
        list.into_iter()
            .take(
                appearance
                    .channel_limit
                    .map(|n| n as usize)
                    .unwrap_or(AUTO_CHANNELS),
            )
            .collect()
    };
    let shows_channels = sections.contains(&v0::LobbySection::Channels);
    let mut jump_back: Vec<String> = channels
        .iter()
        .filter(|c| !is_voice(s, c))
        .filter(|c| s.store.is_unread(c) || s.store.mention_count(c) > 0)
        .filter(|c| !shows_channels || !main_channels.contains(c))
        .cloned()
        .collect();
    jump_back.sort_by(|a, b| {
        s.store
            .mention_count(b)
            .cmp(&s.store.mention_count(a))
            .then_with(|| {
                last_id(s, b)
                    .unwrap_or_default()
                    .cmp(&last_id(s, a).unwrap_or_default())
            })
    });
    jump_back.truncate(4);
    let voice_rooms: Vec<(String, Vec<String>)> = channels
        .iter()
        .filter(|c| is_voice(s, c))
        .filter_map(|c| {
            let people: Vec<String> = s
                .store
                .voice
                .get(c.as_str())
                .map(|l| l.iter().map(|v| v.id.clone()).collect())
                .unwrap_or_default();
            (!people.is_empty()).then(|| (c.clone(), people))
        })
        .collect();
    let rules = server.rules_channel.clone().filter(|c| readable(s, c));
    let pick = |id: Option<&String>| id.filter(|c| readable(s, c)).cloned();
    let intro = pick(lobby.intro_channel.as_ref())
        .or_else(|| pick(lobby.actions.first().map(|a| &a.channel)))
        // where the server greets new members, before the busiest channel
        // (for the team that was a staff log)
        .or_else(|| {
            pick(
                server
                    .system_messages
                    .as_ref()
                    .and_then(|m| m.user_joined.as_ref()),
            )
        })
        .or_else(|| main_channels.first().cloned())
        .filter(|c| readable(s, c) && can(&s.store, c, P::SendMessage));
    let first_voice = voice_rooms
        .first()
        .map(|r| r.0.clone())
        .or_else(|| channels.iter().find(|c| is_voice(s, c)).cloned());
    let news_channel = pick(lobby.news_channel.as_ref())
        .or_else(|| channels.iter().find(|c| announcement(s, c)).cloned());
    let perms = server_permissions(&s.store, &server.id);
    let invite_channel = has(perms, P::InviteOthers)
        .then(|| intro.clone().or_else(|| main_channels.first().cloned()))
        .flatten();
    Facts {
        lobby,
        appearance,
        sections,
        main_channels,
        jump_back,
        voice_rooms,
        rules,
        intro,
        first_voice,
        news_channel,
        invite_channel,
        can_manage: has(perms, P::ManageServer),
    }
}

/// One start step (`startSteps`).
struct Step {
    id: &'static str,
    label: String,
    done: bool,
    channel: Option<String>,
}

fn start_steps(s: &AppState, server: &str, f: &Facts) -> Vec<Step> {
    let done: Vec<String> = crate::logic::stores()
        .lock()
        .lobby_steps
        .done(server)
        .to_vec();
    let has_done = |id: &str| done.iter().any(|d| d == id);
    let mut list = vec![];
    if let Some(r) = &f.rules {
        list.push(Step {
            id: "rules",
            label: t("Read the rules").into_owned(),
            done: has_done("rules") || !s.store.is_unread(r),
            channel: Some(r.clone()),
        });
    }
    if let Some(hello) = &f.intro {
        list.push(Step {
            id: "hello",
            label: crate::ui::tf("Say hello in #{0}", &[crate::ui::arg(name_of(s, hello))]),
            done: has_done("hello"),
            channel: Some(hello.clone()),
        });
    }
    if let Some(voice) = &f.first_voice {
        list.push(Step {
            id: "voice",
            label: t("Drop into a voice room").into_owned(),
            done: has_done("voice"),
            channel: Some(voice.clone()),
        });
    }
    list.push(Step {
        id: "profile",
        label: t("Add a profile picture").into_owned(),
        done: s.store.me().is_some_and(|u| u.avatar.is_some()),
        channel: None,
    });
    list
}

impl Page {
    /// `SECTIONS[section]`
    fn section(
        &mut self,
        section: v0::LobbySection,
        server: &str,
        f: &Facts,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.state.clone();
        let p = crate::ui::colors(cx);
        match section {
            v0::LobbySection::Start => {
                let steps = start_steps(state.read(cx), server, f);
                let done = steps.iter().filter(|s| s.done).count();
                if steps.len() <= 1 || done >= steps.len() {
                    return None;
                }
                let total = steps.len();
                let progress = hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .from_start()
                            .w(px(80.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(tok::rgba(240, 241, 248, 0.09))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(tok::accent())
                                    .w(px(80. * done as f32 / total as f32)),
                            ),
                    )
                    .child(small(format!("{done}/{total}")));
                let mut list = v_flex().gap(px(4.));
                for step in steps {
                    let (st, sv, id, channel) = (
                        state.clone(),
                        server.to_owned(),
                        step.id,
                        step.channel.clone(),
                    );
                    list = list.child(
                        hrow()
                            .id(SharedString::from(format!("lobby-step-{}", step.id)))
                            .items_center()
                            .gap(px(10.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(10.))
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .on_click(move |_, _, cx| {
                                if id != "profile" {
                                    crate::logic::stores()
                                        .lock()
                                        .update("lobby-steps", |s| s.lobby_steps.mark(&sv, id));
                                }
                                match &channel {
                                    Some(c) => open_channel(&st, &sv, c, cx),
                                    None => st.update(cx, |s, cx| {
                                        s.open_settings(SettingsTarget::User("profile".into()), cx)
                                    }),
                                }
                            })
                            .child(
                                // a finished step is a green dot
                                div().flex_none().w(px(20.)).flex().justify_center().child(
                                    div().size(px(8.)).rounded_full().bg(if step.done {
                                        tok::success()
                                    } else {
                                        tok::border_strong()
                                    }),
                                ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(14.))
                                    .text_color(if step.done {
                                        tok::fg_muted()
                                    } else {
                                        tok::fg_primary()
                                    })
                                    .when(step.done, |d| d.line_through())
                                    .child(crate::ui::dir_text::says_line(&step.label)),
                            )
                            .when(!step.done, |d| {
                                d.child(kit::icon("caret-right", 16., tok::fg_muted()))
                            }),
                    );
                }
                Some(
                    card()
                        .child(
                            hrow()
                                .items_center()
                                .justify_between()
                                .child(card_title(t("Start here").into_owned()))
                                .child(progress),
                        )
                        .child(list)
                        .into_any_element(),
                )
            }
            v0::LobbySection::News => {
                let channel = f.news_channel.clone()?;
                let message = self.news.as_ref()?.1.clone()?;
                let s = state.read(cx);
                let author = js(&message, "author").to_owned();
                // a webhook (or masquerade) carries its own name and picture;
                // its id is no person ("Unknown user" before)
                let whole = serde_json::from_value::<v0::Message>(message.clone()).ok();
                let name = match &whole {
                    Some(m) => crate::ui::people::message_name(&s.store, m, Some(server)),
                    None => crate::ui::people::name_in(&s.store, &author, Some(server)),
                };
                let face = match &whole {
                    Some(m) => crate::ui::avatar::message_avatar(s, m, Some(server)),
                    None => crate::ui::avatar::user_avatar(s, &author, Some(server)),
                };
                let when = ulid_ms(js(&message, "_id"))
                    .map(relative_ago)
                    .unwrap_or_default();
                let content = js(&message, "content").to_owned();
                let ctx = crate::ui::markdown::Ctx {
                    store: &s.store,
                    server: Some(server),
                    p: &p,
                    key: "lobby-news",
                };
                let body = crate::ui::markdown::render(&ctx, &zrzur_markdown::parse(&content));
                let avatar = crate::ui::avatar::avatar(face, 36., &p, None).into_any_element();
                let avatar = match &whole {
                    Some(m) => crate::ui::profile::worn::around_author(
                        s,
                        m,
                        36.,
                        "lobby-news",
                        avatar,
                        cx,
                    ),
                    None => avatar,
                };
                let label = crate::ui::tf("Read in #{0}", &[crate::ui::arg(name_of(s, &channel))]);
                let (st, sv) = (state.clone(), server.to_owned());
                Some(
                    card()
                        .child(
                            hrow()
                                .items_center()
                                .justify_between()
                                .child(
                                    hrow()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(kit::icon("megaphone", 16., tok::fg_secondary()))
                                        .child(card_title(t("Latest news").into_owned())),
                                )
                                .child(small(when)),
                        )
                        .child(
                            hrow().items_start().gap(px(10.)).child(avatar).child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .child(
                                        kit::auto_dir(&name)
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        div()
                                            // six whole lines: the last one was cut through
                                            .max_h(px(126.))
                                            .overflow_hidden()
                                            .text_size(px(14.))
                                            .line_height(px(21.))
                                            .child(body),
                                    ),
                            ),
                        )
                        .child(
                            text_link("lobby-news-read", label)
                                .on_click(move |_, _, cx| open_channel(&st, &sv, &channel, cx)),
                        )
                        .into_any_element(),
                )
            }
            v0::LobbySection::About => {
                let about = f.lobby.about.clone().filter(|a| !a.trim().is_empty())?;
                let s = state.read(cx);
                let ctx = crate::ui::markdown::Ctx {
                    store: &s.store,
                    server: Some(server),
                    p: &p,
                    key: "lobby-about",
                };
                let body = crate::ui::markdown::render(&ctx, &zrzur_markdown::parse(&about));
                Some(
                    card()
                        .child(card_title(t("About").into_owned()))
                        .child(div().text_size(px(14.)).line_height(px(21.)).child(body))
                        .into_any_element(),
                )
            }
            v0::LobbySection::Live => {
                if f.voice_rooms.is_empty() {
                    return None;
                }
                let mut list = v_flex().gap(px(8.));
                for (room, people) in &f.voice_rooms {
                    let s = state.read(cx);
                    let name = name_of(s, room);
                    let faces =
                        hrow().children(people.iter().take(FACES).enumerate().map(|(i, u)| {
                            div().when(i > 0, |d| d.space_start(px(-6.))).child(
                                crate::ui::avatar::avatar(
                                    crate::ui::avatar::user_avatar(s, u, Some(server)),
                                    26.,
                                    &p,
                                    None,
                                ),
                            )
                        }));
                    let more =
                        (people.len() > FACES).then(|| small(format!("+{}", people.len() - FACES)));
                    let (st, sv, rid) = (state.clone(), server.to_owned(), room.clone());
                    list = list.child(
                        tile(SharedString::from(format!("lobby-live-{room}")))
                            .on_click(move |_, _, cx| open_channel(&st, &sv, &rid, cx))
                            .child(tile_icon(
                                Icon::new(L::Volume2)
                                    .size(px(18.))
                                    .text_color(tok::accent_text())
                                    .into_any_element(),
                            ))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        kit::auto_dir(&name)
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate(),
                                    )
                                    .child(
                                        div().text_size(px(12.)).text_color(tok::success()).child(
                                            crate::ui::tf(
                                                "{0} in voice",
                                                &[(people.len() as i64).into()],
                                            ),
                                        ),
                                    ),
                            )
                            .child(faces)
                            .children(more),
                    );
                }
                Some(
                    card()
                        .child(
                            hrow()
                                .items_center()
                                .gap(px(8.))
                                .child(dot())
                                .child(card_title(t("Live now").into_owned())),
                        )
                        .child(list)
                        .into_any_element(),
                )
            }
            v0::LobbySection::Channels => {
                if f.main_channels.is_empty() {
                    return None;
                }
                let items = f
                    .main_channels
                    .iter()
                    .map(|c| channel_tile(&state, server, c, cx))
                    .collect();
                Some(
                    card()
                        .child(card_title(t("Main channels").into_owned()))
                        .child(tiles(items))
                        .into_any_element(),
                )
            }
            v0::LobbySection::Questions => {
                if f.lobby.faq.is_empty() {
                    return None;
                }
                let q = self.faq_query.read(cx).value().trim().to_lowercase();
                let s = state.read(cx);
                let mut list = v_flex().gap(px(4.));
                let mut any = false;
                for (i, entry) in f.lobby.faq.iter().enumerate() {
                    if !q.is_empty()
                        && !entry.question.to_lowercase().contains(&q)
                        && !entry.answer.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    any = true;
                    let open = self.faq_open.contains(&i);
                    let w = cx.entity().downgrade();
                    let key = format!("lobby-faq-{i}");
                    let answer = open.then(|| {
                        let ctx = crate::ui::markdown::Ctx {
                            store: &s.store,
                            server: Some(server),
                            p: &p,
                            key: &key,
                        };
                        div()
                            .px(px(10.))
                            .pb(px(8.))
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .text_color(tok::fg_secondary())
                            .child(crate::ui::markdown::render(
                                &ctx,
                                &zrzur_markdown::parse(&entry.answer),
                            ))
                    });
                    list = list.child(
                        v_flex()
                            .rounded(px(10.))
                            .when(open, |d| d.bg(tok::rgba(240, 241, 248, 0.03)))
                            .child(
                                hrow()
                                    .id(SharedString::from(key.clone()))
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(10.))
                                    .py(px(8.))
                                    .rounded(px(10.))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(tok::nav_hover()))
                                    .on_click(move |_, _, cx| {
                                        let _ = w.update(cx, |v, cx| {
                                            if !v.faq_open.remove(&i) {
                                                v.faq_open.insert(i);
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        kit::auto_dir(&entry.question)
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(kit::icon(
                                        if open { "caret-up" } else { "caret-down" },
                                        16.,
                                        tok::fg_muted(),
                                    )),
                            )
                            .children(answer),
                    );
                }
                let search =
                    (f.lobby.faq.len() > 6).then(|| Input::new(&self.faq_query).cleanable(true));
                Some(
                    card()
                        .child(card_title(t("Questions and answers").into_owned()))
                        .children(search)
                        .child(if any {
                            list.into_any_element()
                        } else {
                            small(t("No question matches.").into_owned()).into_any_element()
                        })
                        .into_any_element(),
                )
            }
            v0::LobbySection::Newcomers => {
                let now = now_ms();
                let mut list: Vec<Person> = self
                    .newest
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|m| now - m.joined < WEEK && !m.bot)
                    .collect();
                if list.is_empty() {
                    return None;
                }
                list.sort_by_key(|m| -m.joined);
                let count = list.len();
                let limit = f.appearance.newcomer_limit.map(|n| n as usize).unwrap_or(6);
                let s = state.read(cx);
                // three in a row in the side column, as on the web
                let mut grid = hrow().flex_wrap().gap_x(px(4.)).gap_y(px(8.));
                for m in list.into_iter().take(limit) {
                    let av = crate::ui::avatar::user_avatar(s, &m.id, Some(server));
                    let (st, sv, uid) = (state.clone(), server.to_owned(), m.id.clone());
                    let tip = format!("{} · {}", m.name, relative_ago(m.joined));
                    grid = grid.child(
                        v_flex()
                            .id(SharedString::from(format!("lobby-newcomer-{}", m.id)))
                            .w(px(84.))
                            .items_center()
                            .gap(px(4.))
                            .p(px(6.))
                            .rounded(px(10.))
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .tooltip(move |window, cx| {
                                crate::ui::kit::tooltip::tooltip(tip.clone())(window, cx)
                            })
                            .on_click(move |_, window, cx| {
                                crate::ui::profile::open(window, cx, &st, &uid, Some(sv.clone()))
                            })
                            .child(crate::ui::profile::worn::around(
                                s,
                                &m.id,
                                44.,
                                "lobby-new",
                                crate::ui::avatar::avatar(av, 44., &p, None).into_any_element(),
                                cx,
                            ))
                            .child(crate::ui::profile::name_style::name_in_look(
                                m.name.clone(),
                                crate::ui::profile::name_style::member_look(
                                    s,
                                    Some(server),
                                    &m.id,
                                ),
                                12.,
                                16.,
                                FontWeight::NORMAL,
                                tok::fg_primary(),
                            )),
                    );
                }
                let welcome = f.intro.clone().map(|hello| {
                    let label = crate::ui::tf(
                        "Welcome them in #{0}",
                        &[crate::ui::arg(name_of(s, &hello))],
                    );
                    let (st, sv) = (state.clone(), server.to_owned());
                    text_link("lobby-welcome", label)
                        .on_click(move |_, _, cx| open_channel(&st, &sv, &hello, cx))
                });
                Some(
                    card()
                        .child(
                            hrow()
                                .items_center()
                                .justify_between()
                                .child(card_title(t("New this week").into_owned()))
                                .child(small(crate::ui::tf(
                                    "{0, plural, one {# new member} other {# new members}}",
                                    &[(count as i64).into()],
                                ))),
                        )
                        .child(grid)
                        .children(welcome)
                        .into_any_element(),
                )
            }
            v0::LobbySection::Team => {
                let s = state.read(cx);
                let srv = s.store.servers.get(server)?;
                let mut roles: Vec<(String, &v0::Role)> = f
                    .lobby
                    .staff_roles
                    .iter()
                    .filter_map(|id| srv.roles.get(id).map(|r| (id.clone(), r)))
                    .collect();
                roles.sort_by_key(|(_, r)| r.rank);
                // (label, colour, owner, people)
                let mut groups: Vec<(String, Option<String>, bool, Vec<(String, String)>)> = vec![];
                let mut listed = HashSet::new();
                let owner = srv.owner.clone();
                listed.insert(owner.clone());
                groups.push((
                    t("Owner").into_owned(),
                    None,
                    true,
                    vec![(
                        owner.clone(),
                        crate::ui::people::name_in(&s.store, &owner, None),
                    )],
                ));
                let members = self.members.clone().unwrap_or_default();
                for (id, role) in &roles {
                    let people: Vec<(String, String)> = members
                        .iter()
                        .filter(|m| m.roles.contains(id) && !listed.contains(&m.id))
                        .map(|m| {
                            (
                                m.id.clone(),
                                if m.name.is_empty() {
                                    crate::ui::people::name_in(&s.store, &m.id, Some(server))
                                } else {
                                    m.name.clone()
                                },
                            )
                        })
                        .collect();
                    for (u, _) in &people {
                        listed.insert(u.clone());
                    }
                    if !people.is_empty() {
                        groups.push((role.name.clone(), role.colour.clone(), false, people));
                    }
                }
                let mut list = v_flex().gap(px(4.));
                for (label, colour, is_owner, people) in groups {
                    let tint = colour
                        .as_deref()
                        .and_then(crate::ui::chat::css_colour)
                        .unwrap_or_else(|| {
                            if is_owner {
                                tok::warning()
                            } else {
                                tok::fg_secondary()
                            }
                        });
                    for (uid, name) in people {
                        let (st, sv, u2) = (state.clone(), server.to_owned(), uid.clone());
                        list = list.child(
                            hrow()
                                .id(SharedString::from(format!("lobby-team-{uid}")))
                                .items_center()
                                .gap(px(10.))
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(10.))
                                .cursor_pointer()
                                .hover(|d| d.bg(tok::nav_hover()))
                                .on_click(move |_, window, cx| {
                                    crate::ui::profile::open(window, cx, &st, &u2, Some(sv.clone()))
                                })
                                .child(crate::ui::profile::worn::around(
                                    s,
                                    &uid,
                                    36.,
                                    "lobby-team",
                                    crate::ui::avatar::avatar(
                                        crate::ui::avatar::user_avatar(s, &uid, Some(server)),
                                        36.,
                                        &p,
                                        None,
                                    )
                                    .into_any_element(),
                                    cx,
                                ))
                                .child(div().flex_1().min_w_0().child(
                                    crate::ui::profile::name_style::name_in_look(
                                        name,
                                        crate::ui::profile::name_style::member_look(
                                            s,
                                            Some(server),
                                            &uid,
                                        ),
                                        14.,
                                        20.,
                                        FontWeight::SEMIBOLD,
                                        tok::fg_primary(),
                                    ),
                                ))
                                .child(
                                    hrow()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(4.))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tint)
                                        .child(
                                            Icon::new(if is_owner { L::Crown } else { L::Shield })
                                                .size(px(14.)),
                                        )
                                        .child(label.clone()),
                                ),
                        );
                    }
                }
                Some(
                    card()
                        .child(card_title(t("Who runs it").into_owned()))
                        .child(list)
                        .into_any_element(),
                )
            }
        }
    }
}

/// The banner's corners (`--lobby-radius`)
const BANNER_RADIUS: f32 = 14.;

/// The hero's buttons (`ActionButton`).
fn action_button(id: impl Into<gpui::ElementId>, main: bool) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .flex_none()
        .items_center()
        .gap(px(8.))
        .h(px(40.))
        .px(px(16.))
        .rounded(px(10.))
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .map(|d| {
            if main {
                crate::ui::kit::button::filled_look(d)
            } else {
                d.bg(tok::rgba(240, 241, 248, 0.08))
                    .text_color(tok::fg_primary())
                    .hover(|d| d.bg(tok::rgba(240, 241, 248, 0.13)))
            }
        })
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Route::Lobby { server } =
            crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx))
        else {
            return div().into_any_element();
        };
        let Some(srv) = self.state.read(cx).store.servers.get(&server).cloned() else {
            let st = self.state.clone();
            cx.defer(move |cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)));
            return div().into_any_element();
        };
        let f = facts(self.state.read(cx), &srv);
        let team = f.sections.contains(&v0::LobbySection::Team) && !f.lobby.staff_roles.is_empty();
        let news = if f.sections.contains(&v0::LobbySection::News) {
            f.news_channel
                .as_ref()
                .and_then(|c| last_id(self.state.read(cx), c).map(|l| (c.clone(), l)))
        } else {
            None
        };
        self.ensure(&server, &f.sections, news, team, cx);

        // the columns first (they need `self` mutably)
        let jump: Vec<String> = f.jump_back.clone();
        let description = srv.description.clone().filter(|d| !d.trim().is_empty());
        let mut main = v_flex().flex_1().min_w_0().gap(px(16.));
        if !jump.is_empty() {
            let items = jump
                .iter()
                .map(|c| channel_tile(&self.state, &server, c, cx))
                .collect();
            main = main.child(
                card()
                    .child(card_title(t("Jump back in").into_owned()))
                    .child(tiles(items)),
            );
        }
        let mut side = v_flex().gap(px(16.));
        if let Some(text) = description {
            side = side.child(self.server_about(&server, text.trim(), cx));
        }
        for section in f.sections.clone() {
            let el = self.section(section, &server, &f, cx);
            if SIDE.contains(&section) {
                side = side.children(el);
            } else {
                main = main.children(el);
            }
        }
        // no room for two columns: one under the other (the main one was
        // squeezed to a strip in a narrow window)
        let single = matches!(f.appearance.layout, Some(v0::LobbyLayout::Single))
            || crate::ui::screens::width() < 1000.;
        let columns = if single {
            v_flex().w_full().gap(px(16.)).child(main).child(side)
        } else {
            hrow()
                .w_full()
                .items_start()
                .gap(px(16.))
                .child(main)
                .child(side.w(px(300.)).flex_none())
        };

        let state = self.state.clone();
        let s = state.read(cx);
        let ap = &f.appearance;
        let accent = f
            .lobby
            .accent
            .as_deref()
            .and_then(crate::ui::chat::css_colour)
            .unwrap_or_else(tok::accent);
        let in_voice: usize = f.voice_rooms.iter().map(|r| r.1.len()).sum();
        let member_count = srv
            .approximate_member_count
            .max(self.members.as_ref().map(Vec::len).unwrap_or(0));

        // the banner
        let mode = ap.banner_mode.clone();
        let hidden = matches!(mode, Some(v0::LobbyBannerMode::Hidden));
        let banner_url = (!matches!(mode, Some(v0::LobbyBannerMode::Gradient)))
            .then(|| {
                srv.banner
                    .as_ref()
                    .and_then(|b| crate::ui::avatar::file_url(s, b))
            })
            .flatten();
        let banner_h = ap.banner_height.map(|h| h as f32);
        let banner = (!hidden).then(|| {
            // the picture in its own shape, 3 to 1, up to 320 high: a strip of
            // 200 showed only its middle. A height the managers chose wins
            let frame = div()
                .w_full()
                .overflow_hidden()
                .relative()
                .rounded(px(BANNER_RADIUS))
                .map(|d| match banner_h {
                    Some(h) => d.h(px(h)),
                    None if banner_url.is_some() => {
                        d.max_h(px(320.)).child(div().w_full().aspect_ratio(3.))
                    }
                    None => d.h(px(200.)),
                });
            match banner_url {
                Some(url) => frame
                    .child(
                        img(SharedString::from(url))
                            .absolute()
                            .inset_0()
                            .size_full()
                            // the picture is cut by its own corners
                            .rounded(px(BANNER_RADIUS))
                            .object_fit(ObjectFit::Cover),
                    )
                    // a little shade at its foot (`BannerVeil`)
                    .child(div().absolute().inset_0().rounded(px(BANNER_RADIUS)).bg(
                        gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(tok::rgba(0, 0, 0, 0.), 0.45),
                            gpui::linear_color_stop(tok::rgba(0, 0, 0, 0.28), 1.),
                        ),
                    )),
                None => frame.bg(gpui::linear_gradient(
                    ap.angle.map(|a| a as f32).unwrap_or(135.),
                    gpui::linear_color_stop(accent.opacity(0.55), 0.),
                    gpui::linear_color_stop(
                        ap.secondary
                            .as_deref()
                            .and_then(crate::ui::chat::css_colour)
                            .unwrap_or(tok::bg_page()),
                        1.,
                    ),
                )),
            }
        });

        // identity and facts
        let icon_url = srv
            .icon
            .as_ref()
            .and_then(|i| crate::ui::avatar::file_url(s, i));
        let icon = div()
            .flex_none()
            .size(px(88.))
            .rounded(px(26.))
            .overflow_hidden()
            .bg(if icon_url.is_some() {
                tok::bg_page()
            } else {
                tok::bg_raised()
            })
            .border(px(6.))
            .border_color(tok::bg_page())
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match icon_url {
                Some(url) => d.child(
                    img(SharedString::from(url))
                        .size_full()
                        .rounded(px(20.))
                        .object_fit(ObjectFit::Cover),
                ),
                None => d.text_size(px(26.)).font_weight(FontWeight::BOLD).child(
                    crate::ui::dir_text::auto_line(crate::ui::avatar::initials(&srv.name)),
                ),
            });
        let mut fact_row = hrow()
            .flex_wrap()
            .items_center()
            .gap(px(14.))
            .text_size(px(13.))
            .text_color(tok::fg_secondary());
        if ap.show_member_count != Some(false) {
            fact_row = fact_row.child(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .child(kit::icon("users", 16., tok::fg_secondary()))
                    .child(crate::ui::dir_text::says(crate::ui::tf(
                        "{0, plural, one {# member} other {# members}}",
                        &[(member_count as i64).into()],
                    ))),
            );
        }
        if in_voice > 0 {
            fact_row = fact_row.child(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .text_color(tok::success())
                    .child(dot())
                    .child(crate::ui::dir_text::says_line(crate::ui::tf(
                        "{0} in voice",
                        &[(in_voice as i64).into()],
                    ))),
            );
        }
        if let Some(level) = srv
            .supercharge
            .as_ref()
            .map(|sc| sc.level)
            .filter(|l| *l > 0)
        {
            fact_row = fact_row.child(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .text_color(tok::warning())
                    .child(kit::icon("sparkle", 16., tok::warning()))
                    .child(crate::ui::dir_text::says_line(crate::ui::tf(
                        "Wings level {0}",
                        &[(level as i64).into()],
                    ))),
            );
        }
        let identity = hrow()
            .flex_1()
            .flex_basis(px(320.))
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .child(icon)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    // beside the icon's lower half, under the banner's edge
                    .when(!hidden, |d| d.pt(px(40.)))
                    .child(
                        kit::auto_dir(&srv.name)
                            .text_size(px(24.))
                            .line_height(px(32.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary())
                            .truncate(),
                    )
                    .children(
                        f.lobby
                            .tagline
                            .clone()
                            .filter(|l| !l.trim().is_empty())
                            .map(|l| {
                                kit::auto_dir(&l)
                                    .text_size(px(15.))
                                    .text_color(tok::fg_secondary())
                            }),
                    )
                    .child(fact_row),
            );

        // the buttons
        let mut actions = hrow().flex_wrap().gap(px(8.));
        if ap.show_chat != Some(false)
            && let Some(c) = f.intro.clone()
        {
            let (st, sv) = (state.clone(), server.clone());
            actions = actions.child(
                action_button("lobby-open-chat", true)
                    .on_click(move |_, _, cx| open_channel(&st, &sv, &c, cx))
                    .child(Icon::new(L::Hash).size(px(18.)))
                    .child(t("Open chat").into_owned())
                    .child(kit::icon("caret-right", 16., gpui::white())),
            );
        }
        if let Some(c) = f.rules.clone() {
            let (st, sv) = (state.clone(), server.clone());
            actions = actions.child(
                action_button("lobby-read-rules", false)
                    .on_click(move |_, _, cx| open_channel(&st, &sv, &c, cx))
                    .child(crate::ui::kit::icon::rules_icon(18., tok::fg_primary()))
                    .child(t("Read the rules").into_owned()),
            );
        }
        if crate::ui::gates::must_accept_rules(s, &server) {
            let (st, sv) = (state.clone(), server.clone());
            actions = actions.child(
                action_button("lobby-accept-rules", true)
                    .on_click(move |_, _, cx| crate::ui::gates::accept_rules(&st, &sv, cx))
                    .child(kit::icon("check", 18., gpui::white()))
                    .child(t("Accept the rules").into_owned()),
            );
        }
        let custom: Vec<v0::LobbyAction> = f
            .lobby
            .actions
            .iter()
            .filter(|a| readable(s, &a.channel))
            .cloned()
            .collect();
        for (i, action) in custom.into_iter().enumerate() {
            let main = f.intro.is_none() && f.rules.is_none() && i == 0;
            let (st, sv, c) = (state.clone(), server.clone(), action.channel.clone());
            actions = actions.child(
                action_button(SharedString::from(format!("lobby-action-{i}")), main)
                    .on_click(move |_, _, cx| open_channel(&st, &sv, &c, cx))
                    .children(action.emoji.clone().filter(|e| !e.is_empty()))
                    .child(kit::auto_dir(&action.label)),
            );
        }
        if ap.show_invite != Some(false)
            && let Some(c) = f.invite_channel.clone()
        {
            let st = state.clone();
            actions = actions.child(
                action_button("lobby-invite", false)
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::server::create_invite(window, cx, &st, &c);
                    })
                    .child(kit::icon("user-plus", 18., tok::fg_primary()))
                    .child(t("Invite people").into_owned()),
            );
        }
        if f.can_manage {
            let (st, sv) = (state.clone(), server.clone());
            actions = actions.child(
                action_button("lobby-edit", false)
                    .tooltip(|window, cx| {
                        crate::ui::kit::tooltip::tooltip(t("Edit lobby").into_owned())(window, cx)
                    })
                    .on_click(move |_, _, cx| {
                        let target = SettingsTarget::Server {
                            server: sv.clone(),
                            page: "lobby".into(),
                        };
                        st.update(cx, |s, cx| s.open_settings(target, cx));
                    })
                    .child(kit::icon("pencil-simple", 18., tok::fg_primary())),
            );
        }

        // the name over the banner's edge, the buttons at the end of the same
        // row, a line under both (`Glass`)
        let hero = v_flex().w_full().pt(px(28.)).children(banner).child(
            hrow()
                .w_full()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap_x(px(24.))
                .gap_y(px(16.))
                .when(!hidden, |d| d.mt(px(-32.)))
                .pb(px(24.))
                .border_b_1()
                .border_color(tok::border_subtle())
                .child(identity)
                .child(actions),
        );

        // the greeting
        let me = s.store.me.clone().unwrap_or_default();
        let greeting = (ap.show_greeting != Some(false))
            .then(|| s.store.member(&server, &me).map(|m| ts_ms(&m.joined_at)))
            .flatten()
            // an unreadable date: no greeting rather than 1970
            .filter(|joined| *joined > 0)
            .map(|joined| {
                let name = s
                    .store
                    .me()
                    .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                    .unwrap_or_default();
                let text = if now_ms() - joined < WEEK {
                    crate::ui::tf("Welcome, {0}! Glad you are here.", &[crate::ui::arg(name)])
                } else {
                    crate::ui::tf(
                        "Welcome back, {0}. Member since {1}.",
                        &[
                            crate::ui::arg(name),
                            crate::ui::arg(super::events::fmt(joined, "%B %Y")),
                        ],
                    )
                };
                kit::start(div())
                    // a quiet line under the hero, not a heading of its own
                    .px(px(2.))
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tok::fg_secondary())
                    // (lane sweep) a name in an Arabic sentence: right to left
                    .child(crate::ui::dir_text::says(text))
            });

        let hint = f.can_manage.then(|| {
            kit::start(div())
                .text_size(px(13.))
                .text_color(tok::fg_muted())
                .child(crate::ui::dir_text::says(t("Make this page yours in Server settings, Lobby: a welcome text, buttons, questions and your team.")))
        });

        // no bar above it (Maher 2026-12-31): the page begins with the picture
        super::page()
            .child(
                div()
                    .id("lobby-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .px(px(32.))
                            .pb(px(48.))
                            .child(
                                v_flex()
                                    .w_full()
                                    .max_w(px(1120.))
                                    .gap(px(18.))
                                    .child(hero)
                                    .children(greeting)
                                    .child(columns)
                                    .children(hint),
                            ),
                    ),
            )
            .into_any_element()
    }
}

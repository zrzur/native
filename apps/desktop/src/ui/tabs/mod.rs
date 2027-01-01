//! (lane voicex) In-app tabs (P7-19), ported from the web's
//! `components/app/interface/desktop/tabs/TabsContext.tsx` (`TabsWorker`,
//! the tabs controller, `sideHasFocus`, `SideViewContext`) and
//! `desktop/placeLabel.ts`. The tab rules are `zrzur_logic::state::tabs_logic`
//! (saved on this device in the `tabs` store, never synced).
//!
//! Off unless Settings › Advanced › "Tabs" (`advanced:tabs`) is on. While
//! on, the tab in front follows where the app goes, and a tab picked goes
//! there. Split view draws a second tab beside the page (`side.rs`); on a
//! tall window in Screen layout it shows in a part instead
//! (`ui/screen_parts`). The bar in the title bar is `strip.rs`.
//!
//! Wiring: `start` once from the shell, `divert` first thing in
//! `AppState::navigate`, `on_key` in the shell's key handler,
//! `strip::render` in the title bar.

// lane motion: the tab strip's glide and zTabIn
pub mod glide;
pub mod side;
pub mod strip;

use std::cell::RefCell;

use gpui::{App, Entity, KeyDownEvent, Window};
use gpui_component::WindowExt as _;
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_logic::state::tabs_keys::{KeyLike, TabKey, tab_key_for};
use zrzur_logic::state::tabs_logic::{
    self as logic, MAX_TABS, OpenOptions, Tab, TabsState, active_tab, focused_tab, split_tab,
    tab_path,
};

use crate::state::{AppState, Route};

/// `MAX_CLOSED`: closed tabs kept for "Reopen closed tab"
const MAX_CLOSED: usize = 10;

/// The window is wide enough for two views (`(min-width: 1000px)`)
pub const WIDE: f32 = 1000.;

#[derive(Default)]
struct Ctl {
    state: Option<gpui::WeakEntity<AppState>>,
    tabs: Option<TabsState>,
    /// the saved tabs were read once (a later turn-on starts fresh)
    restored: bool,
    closed: Vec<(Tab, usize)>,
    /// the address the app was at when last seen
    last: String,
    /// our own navigation: never sent to the side view
    own: bool,
    /// the window is wide enough for split view
    wide: bool,
}

thread_local! {
    static CTL: RefCell<Ctl> = RefCell::new(Ctl { wide: true, ..Default::default() });
}

fn with<R>(f: impl FnOnce(&mut Ctl) -> R) -> R {
    CTL.with(|c| f(&mut c.borrow_mut()))
}

/// (lane accounts) Switching or signing out: the tabs, closed tabs and
/// places of the account left are its own; the next one starts fresh.
pub fn forget_account() {
    with(|c| {
        c.tabs = None;
        c.closed.clear();
        c.last.clear();
        c.restored = true;
    });
    PLACE_ROUTES.with(|m| m.borrow_mut().clear());
    glide::forget_except(&[]);
    save(None);
}

// ---------------------------------------------------------------- addresses

/// The web address of a route (the paths the tabs keep)
pub fn route_path(route: &Route) -> String {
    let join = |base: &str, rest: &[String]| {
        if rest.is_empty() {
            base.to_owned()
        } else {
            format!("{base}/{}", rest.join("/"))
        }
    };
    match route {
        Route::Friends => "/friends".into(),
        Route::Conversation(c) => format!("/channel/{c}"),
        Route::Channel { server, channel } => format!("/server/{server}/channel/{channel}"),
        Route::Server(s) => format!("/server/{s}"),
        Route::Home => "/app".into(),
        Route::Discover => "/discover".into(),
        Route::Teams => "/teams".into(),
        Route::ServerEvents { server, event } => match event {
            Some(e) => format!("/server/{server}/events/{e}"),
            None => format!("/server/{server}/events"),
        },
        Route::MyEvents => "/events".into(),
        Route::Badges => "/badges".into(),
        Route::ServerTournaments { server, path } => {
            join(&format!("/server/{server}/tournaments"), path)
        }
        Route::Leagues { season } => match season {
            Some(s) => format!("/leagues/{s}"),
            None => "/leagues".into(),
        },
        Route::Designs { path } => join("/designs", path),
        Route::ServerApplications {
            server,
            application,
        } => match application {
            Some(a) => format!("/server/{server}/applications/{a}"),
            None => format!("/server/{server}/applications"),
        },
        Route::Lobby { server } => format!("/server/{server}/lobby"),
        Route::Developers { path } => join("/developers", path),
        Route::Browse { page } => match page {
            Some(p) => format!("/browse/{p}"),
            None => "/browse".into(),
        },
        Route::Video { site, id } => match (site, id) {
            (Some(s), Some(i)) => format!("/video/{s}/{i}"),
            (Some(s), None) => format!("/video/{s}"),
            _ => "/video".into(),
        },
        Route::EventLink { path } => format!("/e/{path}"),
        Route::EventInvitation { code } => format!("/e/join/{code}"),
        Route::ConnectionReturn { service } => format!("/connections/{service}/return"),
        Route::PublicTournament { id } => format!("/t/{id}"),
        Route::DiscordMove => "/discord-move".into(),
        // a page added later keeps the build green (it opens Home in a tab)
        #[allow(unreachable_patterns)]
        _ => "/app".into(),
    }
}

thread_local! {
    /// pages drawn in a side or a part, and the place each shows
    static PLACE_ROUTES: std::cell::RefCell<std::collections::HashMap<gpui::EntityId, Route>> = Default::default();
}

/// The place the page `id` shows: its own (split view's side, a Screen
/// layout part) or the app's
pub fn route_for(id: gpui::EntityId, s: &AppState) -> Route {
    PLACE_ROUTES
        .with(|m| m.borrow().get(&id).cloned())
        .unwrap_or_else(|| s.route.clone())
}

/// Pages `ids` show `route` (a copy in a side or a part)
pub fn set_place_route(ids: &[gpui::EntityId], route: &Route) {
    PLACE_ROUTES.with(|m| {
        let mut m = m.borrow_mut();
        for id in ids {
            m.insert(*id, route.clone());
        }
    });
}

/// A page made inside `parent` (made when it is first shown) shows the
/// parent's own place, if the parent has one
pub fn inherit_place_route(parent: gpui::EntityId, child: gpui::EntityId) {
    PLACE_ROUTES.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(r) = m.get(&parent).cloned() {
            m.insert(child, r);
        }
    });
}

/// A page let go: its place goes with it
pub fn forget_place_route(id: gpui::EntityId) {
    PLACE_ROUTES.with(|m| {
        m.borrow_mut().remove(&id);
    });
}

/// The route of a web address (Home for one the app does not know)
pub fn path_route(path: &str) -> Route {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let seg: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let s = |i: usize| seg.get(i).cloned();
    let rest = |i: usize| seg.get(i..).map(|r| r.to_vec()).unwrap_or_default();
    match seg.first().map(String::as_str) {
        Some("friends") => Route::Friends,
        Some("channel") if seg.len() >= 2 => Route::Conversation(seg[1].clone()),
        Some("server") if seg.len() >= 2 => {
            let server = seg[1].clone();
            match s(2).as_deref() {
                Some("channel") if seg.len() >= 4 => Route::Channel {
                    server,
                    channel: seg[3].clone(),
                },
                Some("events") => Route::ServerEvents {
                    server,
                    event: s(3),
                },
                Some("tournaments") => Route::ServerTournaments {
                    server,
                    path: rest(3),
                },
                Some("applications") => Route::ServerApplications {
                    server,
                    application: s(3),
                },
                Some("lobby") => Route::Lobby { server },
                _ => Route::Server(server),
            }
        }
        Some("discover") => Route::Discover,
        Some("teams") | Some("team") => Route::Teams,
        Some("events") => Route::MyEvents,
        Some("badges") => Route::Badges,
        Some("leagues") => Route::Leagues { season: s(1) },
        Some("designs") => Route::Designs { path: rest(1) },
        Some("developers") => Route::Developers { path: rest(1) },
        Some("browse") => Route::Browse {
            page: (seg.len() > 1).then(|| rest(1).join("/")),
        },
        Some("video") => Route::Video {
            site: s(1),
            id: s(2),
        },
        Some("e") if s(1).as_deref() == Some("join") && seg.len() >= 3 => Route::EventInvitation {
            code: seg[2].clone(),
        },
        Some("t") if seg.len() >= 2 => Route::PublicTournament { id: seg[1].clone() },
        Some("e") if seg.len() >= 2 => Route::EventLink {
            path: rest(1).join("/"),
        },
        Some("connections") if seg.len() >= 2 => Route::ConnectionReturn {
            service: seg[1].clone(),
        },
        Some("discord-move") => Route::DiscordMove,
        _ => Route::Home,
    }
}

fn is_video(path: &str) -> bool {
    path == "/video" || path.starts_with("/video/")
}

// ---------------------------------------------------------------- labels

/// `PlaceLabel`: what a tab (or a part) shows for an address
pub struct Label {
    pub name: String,
    /// a picture: `Some(url)` (`None` inside: the initials)
    pub image: Option<Option<String>>,
    pub icon: Option<&'static str>,
    /// a server's channel: the server's name
    pub server_name: Option<String>,
    pub voice: bool,
}

/// `usePlaceLabel`: `tab` names a server's channel by the channel
pub fn label(s: &AppState, path: &str, tab: bool) -> Label {
    let icon = |icon: &'static str, name: String| Label {
        name,
        image: None,
        icon: Some(icon),
        server_name: None,
        voice: false,
    };
    let route = path_route(path);
    let (server_id, channel_id) = match &route {
        Route::Channel { server, channel } => (Some(server.clone()), Some(channel.clone())),
        Route::Conversation(c) => (None, Some(c.clone())),
        Route::Server(sv) | Route::Lobby { server: sv } => (Some(sv.clone()), None),
        Route::ServerEvents { server, .. }
        | Route::ServerTournaments { server, .. }
        | Route::ServerApplications { server, .. } => (Some(server.clone()), None),
        _ => (None, None),
    };
    let server = server_id.as_deref().and_then(|id| s.store.servers.get(id));
    let in_server = channel_id
        .as_deref()
        .and_then(|id| s.store.channels.get(id));
    if let Some(server) = server {
        let image = Some(
            server
                .icon
                .as_ref()
                .and_then(|f| crate::ui::avatar::file_url(s, f)),
        );
        if tab && let Some(v0::Channel::TextChannel { name, .. }) = in_server {
            let voice =
                crate::ui::voice_channel::is_voice(s, channel_id.as_deref().unwrap_or_default());
            return Label {
                name: name.clone(),
                image,
                icon: None,
                server_name: Some(server.name.clone()),
                voice,
            };
        }
        return Label {
            name: server.name.clone(),
            image,
            icon: None,
            server_name: None,
            voice: false,
        };
    }
    // streamer mode where windows cannot be hidden: not whose conversation it is
    if server_id.is_none() && channel_id.is_some() && crate::ui::stream_privacy::masked() {
        return icon("eye-slash", t("Private conversation").into_owned());
    }
    if let Some(channel) = in_server {
        return match channel {
            v0::Channel::SavedMessages { .. } => icon("notebook", t("Saved notes").into_owned()),
            ch @ v0::Channel::DirectMessage { .. } => {
                let partner = s.store.dm_partner(ch);
                let name = partner
                    .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                    .unwrap_or_default();
                let url = partner.and_then(|u| crate::ui::avatar::user_avatar(s, &u.id, None));
                Label {
                    name,
                    image: Some(url),
                    icon: None,
                    server_name: None,
                    voice: false,
                }
            }
            v0::Channel::Group {
                name, icon: pic, ..
            } => {
                let url = pic.as_ref().and_then(|f| crate::ui::avatar::file_url(s, f));
                Label {
                    name: name.clone(),
                    image: Some(url),
                    icon: None,
                    server_name: None,
                    voice: false,
                }
            }
            other => icon(
                "hash",
                match other {
                    v0::Channel::TextChannel { name, .. } => name.clone(),
                    _ => t("A channel").into_owned(),
                },
            ),
        };
    }
    match route {
        Route::Friends => icon("users", t("Friends").into_owned()),
        // the site as it writes itself ("YouTube", not "youtube")
        Route::Video {
            site: Some(site), ..
        } => icon(
            "play",
            super::pages::video::SITES
                .iter()
                .find(|s| s.key == site)
                .map_or(site, |s| s.name.to_owned()),
        ),
        Route::Video { .. } => icon("play", t("Video").into_owned()),
        Route::Browse { page: Some(p) } => {
            let host = p
                .split("://")
                .nth(1)
                .unwrap_or(&p)
                .split('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            icon("globe", host)
        }
        Route::Browse { page: None } => icon("globe", t("Web page").into_owned()),
        Route::Discover => icon("compass", t("Discover").into_owned()),
        Route::MyEvents => icon("calendar", t("My events").into_owned()),
        Route::Designs { path } if path.first().is_some_and(|p| p == "studio") => {
            icon("upload-simple", t("Creator Studio").into_owned())
        }
        Route::Designs { .. } => icon("palette", t("Designs").into_owned()),
        Route::Teams => icon("users-three", t("Teams").into_owned()),
        Route::Leagues { .. } => icon("trophy", t("Leagues").into_owned()),
        Route::Badges => icon("medal", t("Zrzur badges").into_owned()),
        Route::Developers { .. } => icon("code", t("Developer Portal").into_owned()),
        _ => icon("house", t("Home").into_owned()),
    }
}

// ---------------------------------------------------------------- the worker

/// `advanced:tabs`
pub fn enabled() -> bool {
    crate::logic::stores()
        .lock()
        .settings
        .get_bool("advanced:tabs")
        == Some(true)
}

/// The tabs, while they are on
pub fn tabs() -> Option<TabsState> {
    with(|c| c.tabs.clone())
}

/// `barVisible`
pub fn bar_visible() -> bool {
    with(|c| c.tabs.is_some())
}

/// `full`: nine tabs open
pub fn full() -> bool {
    with(|c| c.tabs.as_ref().is_some_and(|t| t.tabs.len() >= MAX_TABS))
}

/// `sideHasFocus`: split view, the side view has the keys and the sidebar
pub fn side_has_focus() -> bool {
    with(|c| {
        c.wide
            && c.tabs
                .as_ref()
                .is_some_and(|t| t.split.is_some() && t.side_focus == Some(true))
    })
}

/// Split view is on and the window is wide enough to show it
pub fn split_shown() -> bool {
    with(|c| c.wide && c.tabs.as_ref().is_some_and(|t| split_tab(t).is_some()))
}

/// The side tab's address (split view)
pub fn side_path() -> Option<String> {
    with(|c| {
        c.tabs
            .as_ref()
            .and_then(|t| split_tab(t).map(|tab| tab_path(tab).to_owned()))
    })
}

/// Start following the app (once, from the shell)
pub fn start(state: &Entity<AppState>, cx: &mut App) {
    with(|c| c.state = Some(state.downgrade()));
    cx.observe(state, |st, cx| sync(&st, cx)).detach();
    sync(state, cx);
    // (0058 A5) a tab behind the others in a call shows the call's time: the
    // time itself asks for its next redraw while it is drawn
    // (`strip::render`); this used to wake every second for the app's life,
    // tabs on or off, in a call or not
}

/// The window's width changed: split view needs 1000 px
pub fn set_wide(wide: bool) {
    with(|c| c.wide = wide);
}

fn save(value: Option<&TabsState>) {
    let mut stores = crate::logic::stores().lock();
    if value.is_none() && stores.tabs.saved().is_none() {
        return;
    }
    stores.update("tabs", |s| s.tabs.save(value));
}

/// `TabsWorker`'s effects: turning on and off, and the page moving
fn sync(state: &Entity<AppState>, cx: &mut App) {
    let here = route_path(&state.read(cx).route);
    let on = enabled();
    let current = with(|c| c.tabs.clone());
    if !on {
        if current.is_some() {
            // (0058) turned off: nothing of the tabs stays (closed tabs, the
            // strip's motion records, the side view)
            with(|c| {
                c.tabs = None;
                c.closed.clear();
            });
            glide::forget_except(&[]);
            save(None);
        }
        with(|c| c.last = here);
        return;
    }
    match current {
        None => {
            let restored = with(|c| std::mem::replace(&mut c.restored, true));
            let saved = if restored {
                None
            } else {
                crate::logic::stores().lock().tabs.saved().cloned()
            };
            with(|c| c.last = here.clone());
            match saved {
                None => put(
                    state,
                    logic::create_tabs(&here, &logic::new_tab_id()),
                    false,
                    cx,
                ),
                Some(saved) => match saved.tabs.iter().find(|tab| tab_path(tab) == here) {
                    Some(same) => {
                        let id = same.id.clone();
                        put(state, logic::activate_tab(&saved, &id), false, cx)
                    }
                    None if here == "/" || here == "/app" => put(state, saved, true, cx),
                    None => put(state, logic::navigated(&saved, &here, None), false, cx),
                },
            }
        }
        Some(cur) => {
            let moved = with(|c| c.last != here);
            with(|c| c.last = here.clone());
            if !moved {
                return;
            }
            let next = logic::navigated(&cur, &here, None);
            if next == cur {
                return;
            }
            let next = if next.split.is_some() && next.side_focus == Some(true) {
                logic::focus_side(&next, false)
            } else {
                next
            };
            put(state, next, false, cx);
        }
    }
}

/// `put`: keep the tabs (one video tab at most) and, when asked or when the
/// rule changed them, take the page to the tab in front
fn put(state: &Entity<AppState>, wanted: TabsState, follow: bool, cx: &mut App) {
    let before = with(|c| c.tabs.clone());
    let next = logic::one_video_tab(before.as_ref(), &wanted, is_video);
    // (0058) a closed tab frees what it held: its motion records go with it
    if before
        .as_ref()
        .is_some_and(|b| b.tabs.len() > next.tabs.len())
    {
        let open: Vec<&str> = next.tabs.iter().map(|t| t.id.as_str()).collect();
        glide::forget_except(&open);
    }
    with(|c| c.tabs = Some(next.clone()));
    save(Some(&next));
    if follow || next != wanted {
        let path = active_tab(&next)
            .map(|t| tab_path(t).to_owned())
            .unwrap_or_else(|| "/app".into());
        if path != route_path(&state.read(cx).route) {
            with(|c| {
                c.own = true;
                c.last = path.clone();
            });
            let route = path_route(&path);
            state.update(cx, |s, cx| s.navigate(route, cx));
            with(|c| c.own = false);
        }
    }
    crate::ui::menus::refresh(cx);
    cx.refresh_windows();
}

/// (lane screens) The tabs themselves move the page now (a tab switched)
pub fn driving() -> bool {
    with(|c| c.own)
}

/// Split view with the side focused: a place picked in the sidebar opens
/// in the side view, not the page (the web's click on a link). Called
/// first thing in `AppState::navigate`; `true` means it was taken.
pub fn divert(route: &Route) -> bool {
    let path = route_path(route);
    with(|c| {
        if c.own || !c.wide {
            return false;
        }
        let Some(cur) = c.tabs.as_ref() else {
            return false;
        };
        if cur.split.is_none() || cur.side_focus != Some(true) {
            return false;
        }
        let next = logic::navigated_side(cur, &path, None);
        c.tabs = Some(next.clone());
        save(Some(&next));
        true
    })
}

fn state() -> Option<Entity<AppState>> {
    with(|c| c.state.as_ref().and_then(|w| w.upgrade()))
}

/// `update`: a change of the tabs, remembering the ones it closed
fn update(cx: &mut App, change: impl FnOnce(&TabsState) -> TabsState) {
    let Some(cur) = tabs() else { return };
    let Some(state) = state() else { return };
    let next = change(&cur);
    let kept: Vec<&str> = next.tabs.iter().map(|t| t.id.as_str()).collect();
    let gone: Vec<(Tab, usize)> = cur
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, t)| !kept.contains(&t.id.as_str()))
        .map(|(at, t)| (t.clone(), at))
        .collect();
    if !gone.is_empty() {
        with(|c| {
            c.closed.extend(gone);
            let over = c.closed.len().saturating_sub(MAX_CLOSED);
            c.closed.drain(..over);
        });
    }
    put(&state, next, true, cx);
}

pub fn activate(id: &str, cx: &mut App) {
    update(cx, |s| logic::activate_tab(s, id));
}
pub fn close(id: &str, cx: &mut App) {
    update(cx, |s| logic::close_tab(s, id));
}
pub fn close_others(id: &str, cx: &mut App) {
    update(cx, |s| logic::close_other_tabs(s, id));
}
pub fn close_right(id: &str, cx: &mut App) {
    update(cx, |s| logic::close_tabs_to_right(s, id));
}
pub fn pin(id: &str, cx: &mut App) {
    update(cx, |s| logic::toggle_pin(s, id));
}
pub fn move_to(id: &str, to: i64, cx: &mut App) {
    update(cx, |s| logic::move_tab(s, id, to));
}
pub fn open_home(cx: &mut App) {
    update(cx, |s| logic::open_tab(s, "/app", OpenOptions::default()));
}
pub fn duplicate(id: &str, cx: &mut App) {
    update(cx, |s| logic::duplicate_tab(s, id, None));
}
pub fn can_go(step: i8) -> bool {
    tabs().is_some_and(|t| logic::can_go(&t, step))
}
pub fn go(step: i8, cx: &mut App) {
    update(cx, |s| logic::go(s, step));
}
pub fn split(id: Option<&str>, cx: &mut App) {
    update(cx, |s| logic::open_split(s, id, None));
}
pub fn close_split(cx: &mut App) {
    update(cx, logic::close_split);
}
pub fn swap(cx: &mut App) {
    update(cx, logic::swap_split);
}
pub fn focus(side: bool, cx: &mut App) {
    let unchanged =
        tabs().is_none_or(|t| t.split.is_none() || (t.side_focus == Some(true)) == side);
    if !unchanged {
        update(cx, |s| logic::focus_side(s, side));
    }
}

/// `canReopen`
pub fn can_reopen() -> bool {
    with(|c| !c.closed.is_empty()) && !full()
}

/// `reopen`: the last closed tab back where it was
pub fn reopen(cx: &mut App) {
    let Some(cur) = tabs() else { return };
    if cur.tabs.len() >= MAX_TABS {
        return;
    }
    let Some((tab, at)) = with(|c| c.closed.pop()) else {
        return;
    };
    let Some(state) = state() else { return };
    put(&state, logic::reopen_tab(&cur, &tab, at as i64), true, cx);
}

/// `openPath`: a place in a new tab (the video page reuses its tab)
pub fn open_path(path: &str, cx: &mut App) -> bool {
    let Some(cur) = tabs() else { return false };
    if is_video(path)
        && let Some(video) = cur.tabs.iter().find(|t| is_video(tab_path(t)))
    {
        let id = video.id.clone();
        update(cx, |s| logic::show_in_tab(s, &id, path));
        return true;
    }
    if cur.tabs.len() >= MAX_TABS {
        return false;
    }
    update(cx, |s| logic::open_tab(s, path, OpenOptions::default()));
    true
}

/// `sideNavigated`: the side view moved by itself
pub fn side_navigated(path: &str, cx: &mut App) {
    let Some(cur) = tabs() else { return };
    if split_tab(&cur).is_none() {
        return;
    }
    let next = logic::navigated_side(&cur, path, None);
    if next != cur {
        with(|c| c.tabs = Some(next.clone()));
        save(Some(&next));
        cx.refresh_windows();
    }
}

/// The page's own key code for a gpui key ("t" → "KeyT", "1" → "Digit1")
fn code_of(key: &str) -> String {
    match key {
        "tab" => "Tab".into(),
        "pagedown" => "PageDown".into(),
        "pageup" => "PageUp".into(),
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic() => {
            format!("Key{}", k.to_ascii_uppercase())
        }
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => format!("Digit{k}"),
        k => k.to_owned(),
    }
}

/// The tab keys (Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+1…9, Ctrl+Shift+T/P), from
/// the shell's key handler; `true` when the key was a tab command
pub fn on_key(ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    if !bar_visible() || ev.is_held {
        return false;
    }
    let m = &ev.keystroke.modifiers;
    let like = KeyLike {
        code: code_of(&ev.keystroke.key),
        ctrl: m.control,
        meta: m.platform,
        shift: m.shift,
        alt: m.alt,
        is_composing: false,
    };
    let Some(key) = tab_key_for(&like, cfg!(target_os = "macos"), true) else {
        return false;
    };
    run(key, window, cx)
}

/// (0058 tabs) The shortcuts screen's tab shortcuts (`tab_new` … Alt+Shift
/// on Windows and Linux, changeable): they were listed there but did
/// nothing. `true` when tabs are on and it was taken.
pub fn shortcut(
    id: zrzur_logic::keybinds::keymap::ShortcutId,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    match zrzur_logic::state::tabs_keys::tab_shortcut(id.as_str()) {
        Some(key) if bar_visible() => run(key, window, cx),
        _ => false,
    }
}

/// One tab command, from a key or a shortcut
fn run(key: TabKey, window: &mut Window, cx: &mut App) -> bool {
    let Some(cur) = tabs() else { return false };
    if window.has_active_dialog(cx) {
        return false;
    }
    match key {
        TabKey::New => {
            if cur.tabs.len() >= MAX_TABS {
                return true;
            }
            let from = focused_tab(&cur).cloned();
            if let Some(from) = from {
                let path = tab_path(&from).to_owned();
                update(cx, |s| {
                    logic::open_tab(
                        s,
                        &path,
                        OpenOptions {
                            from: Some(from.id.clone()),
                            ..Default::default()
                        },
                    )
                });
            }
            if let Some(state) = state() {
                crate::ui::modals::switcher::open_quick_switcher(window, cx, &state);
            }
        }
        TabKey::Close => update(cx, |s| match focused_tab(s).map(|t| t.id.clone()) {
            Some(id) => logic::close_tab(s, &id),
            None => s.clone(),
        }),
        TabKey::Pin => update(cx, |s| match focused_tab(s).map(|t| t.id.clone()) {
            Some(id) => logic::toggle_pin(s, &id),
            None => s.clone(),
        }),
        TabKey::Reopen => reopen(cx),
        TabKey::Duplicate => update(cx, |s| match focused_tab(s).map(|t| t.id.clone()) {
            Some(id) => logic::duplicate_tab(s, &id, None),
            None => s.clone(),
        }),
        TabKey::Cycle(step) => update(cx, |s| logic::cycle_tab(s, step)),
        TabKey::Position(i) => update(cx, |s| logic::activate_tab_at(s, i)),
        TabKey::Last => update(cx, |s| {
            logic::activate_tab_at(s, s.tabs.len().saturating_sub(1))
        }),
        TabKey::Split if cur.split.is_some() => close_split(cx),
        TabKey::Split => split(None, cx),
        TabKey::SplitFocus if cur.split.is_some() => {
            let side = cur.side_focus != Some(true);
            update(cx, |s| logic::focus_side(s, side));
        }
        TabKey::Swap if cur.split.is_some() => swap(cx),
        TabKey::SplitFocus | TabKey::Swap => {}
    }
    true
}

/// Development commands (`tabs <cmd> [arg]`): on, off, open <path>,
/// activate <n>, close <n>, split [n], unsplit, swap, focus side|main,
/// back, forward, reopen.
pub fn dev(arg: &str, cx: &mut App) {
    let mut it = arg.split_whitespace();
    let cmd = it.next().unwrap_or_default();
    let rest = it.next().unwrap_or_default();
    let nth = |n: &str| {
        tabs().and_then(|t| {
            t.tabs
                .get(n.parse::<usize>().unwrap_or(0))
                .map(|t| t.id.clone())
        })
    };
    match cmd {
        "on" | "off" => {
            crate::logic::stores().lock().update("settings", |s| {
                s.settings.set_bool("advanced:tabs", cmd == "on");
            });
            if let Some(state) = state() {
                sync(&state, cx);
            }
            cx.refresh_windows();
        }
        "open" => {
            open_path(rest, cx);
        }
        "activate" => {
            if let Some(id) = nth(rest) {
                activate(&id, cx)
            }
        }
        "close" => {
            if let Some(id) = nth(rest) {
                close(&id, cx)
            }
        }
        "pin" => {
            if let Some(id) = nth(rest) {
                pin(&id, cx)
            }
        }
        "split" => {
            let id = if rest.is_empty() { None } else { nth(rest) };
            split(id.as_deref(), cx)
        }
        "unsplit" => close_split(cx),
        "swap" => swap(cx),
        "focus" => focus(rest == "side", cx),
        "back" => go(-1, cx),
        "forward" => go(1, cx),
        "reopen" => reopen(cx),
        // the tabs as they are, on stdout (picture scripts check them)
        "dump" => match tabs() {
            Some(t) => {
                let row: Vec<String> = t
                    .tabs
                    .iter()
                    .map(|tab| {
                        format!(
                            "{}{}{}",
                            if tab.id == t.active { "*" } else { "" },
                            if tab.pinned { "^" } else { "" },
                            tab_path(tab)
                        )
                    })
                    .collect();
                println!(
                    "tabs: {} split {:?} closed {}",
                    row.join(" | "),
                    t.split,
                    with(|c| c.closed.len())
                );
            }
            None => println!("tabs: off"),
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        for path in [
            "/friends",
            "/channel/A",
            "/server/S/channel/C",
            "/server/S",
            "/app",
            "/discover",
            "/server/S/events/E",
            "/server/S/lobby",
            "/leagues/2",
            "/designs/studio",
            "/video/youtube/x",
            "/developers/bots",
        ] {
            assert_eq!(route_path(&path_route(path)), path);
        }
        assert_eq!(path_route("/nowhere"), Route::Home);
    }

    #[test]
    fn key_codes() {
        assert_eq!(code_of("t"), "KeyT");
        assert_eq!(code_of("3"), "Digit3");
        assert_eq!(code_of("tab"), "Tab");
    }
}

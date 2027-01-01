//! (lane voicex) Split view's side, ported from the web's
//! `src/interface/SplitSide.tsx`: a second tab drawn beside the one in
//! front, with its own channel list (240 px) and its own page. The line
//! between the views drags (double click: back to the default width), the
//! width is kept while the app runs. Too narrow a window (under 1000 px)
//! shows the main view only; the tabs stay split.
//!
//! [`PlaceView`] is the page of one address on its own, without moving the
//! app: the side view and Screen layout's "a place of its own" parts
//! (`PlacePane`) draw it.

use std::cell::Cell;

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Render, StatefulInteractiveElement, Styled, Window,
    anchored, canvas, deferred, div, point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use super::{Label, path_route};
use crate::state::{AppState, Route};
use crate::ui::chat::ChatView;
use crate::ui::frame::tok;

/// `MIN_SIDE`: narrowest either view's page may become
const MIN_SIDE: f32 = 340.;
/// `LIST_WIDTH`: the side view's own channel list
const LIST_WIDTH: f32 = 240.;

thread_local! {
    /// `dragged`: the side's share of the page once dragged
    static SHARE: Cell<Option<f32>> = const { Cell::new(None) };
    /// `listOpen`
    static LIST_OPEN: Cell<bool> = const { Cell::new(true) };
    /// the page both views share, on screen
    static AREA: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
    static VIEW: std::cell::RefCell<Option<Entity<PlaceView>>> = const { std::cell::RefCell::new(None) };
}

/// `SideViewContext.listOpen`
pub fn list_open() -> bool {
    LIST_OPEN.with(Cell::get)
}

/// `SideViewContext.toggleList`
pub fn toggle_list(cx: &mut App) {
    LIST_OPEN.with(|l| l.set(!l.get()));
    cx.refresh_windows();
}

fn share_of(width: f32, list_open: bool) -> f32 {
    if let Some(own) = SHARE.with(Cell::get) {
        return own;
    }
    if width <= 0. {
        return 0.5;
    }
    let list = if list_open { LIST_WIDTH } else { 0. };
    ((width + list) / (2. * width)).min(0.7)
}

/// The page of one address, drawn on its own
pub struct PlaceView {
    state: Entity<AppState>,
    path: String,
    chat: Option<(String, Entity<ChatView>)>,
    friends: Option<Entity<crate::ui::friends::FriendsView>>,
    home: Option<Entity<crate::ui::home::HomeView>>,
    /// its own copy of the pages (events, lobby, video…), showing this place
    pages: Option<Entity<crate::ui::pages::Pages>>,
    discover: Option<Entity<crate::ui::discover::DiscoverView>>,
    teams: Option<Entity<crate::ui::teams::TeamsView>>,
    /// the width it was drawn at (the room chat shows beside a call only
    /// when the call keeps room)
    width: std::rc::Rc<std::cell::Cell<f32>>,
}

impl PlaceView {
    pub fn new(state: Entity<AppState>, path: String, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            path,
            chat: None,
            friends: None,
            home: None,
            pages: None,
            discover: None,
            teams: None,
            width: Default::default(),
        }
    }

    pub fn state(&self) -> &Entity<AppState> {
        &self.state
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// A new place for this view (the same view follows the address)
    pub fn set_path(&mut self, path: &str, cx: &mut Context<Self>) {
        // (lane screens) a server's address already shown as its channel or
        // lobby (see render) stays as it is
        if let Route::Server(server) = path_route(path)
            && matches!(path_route(&self.path), Route::Channel { server: s, .. } | Route::Lobby { server: s } if s == server)
        {
            return;
        }
        if self.path != path {
            self.path = path.to_owned();
            // (lane screens, low RAM) the views of the place left go: only
            // the one the new place draws stays (a chat is made again)
            let keep = path_route(path);
            if !matches!(keep, Route::Friends) {
                self.friends = None;
            }
            if !matches!(keep, Route::Home) {
                self.home = None;
            }
            if !matches!(keep, Route::Discover) {
                self.discover = None;
            }
            if !matches!(keep, Route::Teams) {
                self.teams = None;
            }
            if !matches!(keep, Route::Channel { .. } | Route::Conversation(_)) {
                self.chat = None;
            }
            // its pages too, with their timers and reloads
            if !crate::ui::pages::owns(&keep)
                && let Some(p) = self.pages.take()
            {
                for id in p.read(cx).place_ids(p.entity_id()) {
                    super::forget_place_route(id);
                }
            }
            cx.notify();
        }
    }

    /// (0058) Let go of what it drew, before it goes
    pub fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.pages.take() {
            for id in p.read(cx).place_ids(p.entity_id()) {
                super::forget_place_route(id);
            }
        }
        self.chat = None;
        self.friends = None;
        self.home = None;
        self.discover = None;
        self.teams = None;
    }

    /// `room`: the room chat beside a call (drawn bare)
    /// A copy of the pages that shows `route`
    fn pages_at(
        &mut self,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let st = self.state.clone();
        let pages = self
            .pages
            .get_or_insert_with(|| cx.new(|cx| crate::ui::pages::Pages::new(st, window, cx)))
            .clone();
        let ids = pages.read(cx).place_ids(pages.entity_id());
        super::set_place_route(&ids, &route);
        pages.into_any_element()
    }

    fn chat(
        &mut self,
        channel: &str,
        room: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = if room {
            format!("room:{channel}")
        } else {
            channel.to_owned()
        };
        if self.chat.as_ref().is_none_or(|(c, _)| *c != key) {
            let (st, ch) = (self.state.clone(), channel.to_owned());
            let view = if room {
                cx.new(|cx| ChatView::room_chat(st, ch, window, cx))
            } else {
                cx.new(|cx| ChatView::for_channel(st, ch, window, cx))
            };
            self.chat = Some((key, view));
        }
        self.chat
            .as_ref()
            .map(|(_, v)| v.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element())
    }
}

/// A place the app draws only as its main page: its name, and a button
/// that goes there
fn elsewhere(state: &Entity<AppState>, path: &str, cx: &App) -> AnyElement {
    let l: Label = super::label(state.read(cx), path, false);
    let (st, route) = (state.clone(), path_route(path));
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(16.))
        .text_color(tok::fg_muted())
        .text_size(px(13.))
        .child(crate::ui::menus::icons::icon(
            l.icon.unwrap_or("compass"),
            28.,
            tok::fg_muted(),
        ))
        .child(
            div()
                .text_color(tok::fg_primary())
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(l.name),
        )
        .child(
            div()
                .id("place-open")
                .cursor_pointer()
                .text_color(crate::ui::colors(cx).accent_text)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .hover(|d| d.underline())
                .child(zrzur_i18n::t_ctx("link", "Open").into_owned())
                .on_click(move |_, _, cx| {
                    let route = route.clone();
                    st.update(cx, |s, cx| s.navigate(route, cx));
                }),
        )
        .into_any_element()
}

impl Render for PlaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.clone();
        // (lane screens) a server's address is a step, not a page (the web's
        // `ServerHome` navigates on): a pane shows the server's lobby or its
        // first text channel, as the main page would
        if let Route::Server(server) = path_route(&self.path) {
            let s = state.read(cx);
            let next = if crate::ui::pages::lobby::lobby_row_shown(s, &server) {
                Some(Route::Lobby {
                    server: server.clone(),
                })
            } else {
                s.first_text_channel(&server).map(|channel| Route::Channel {
                    server: server.clone(),
                    channel,
                })
            };
            if let Some(next) = next {
                self.path = super::route_path(&next);
            }
        }
        if let Some(what) = crate::ui::stream_privacy::place(&self.path) {
            crate::ui::stream_privacy::private(what, window);
        }
        let body = match path_route(&self.path) {
            Route::Channel { channel, .. }
                if crate::ui::voice_channel::is_voice(state.read(cx), &channel) =>
            {
                let linked = crate::ui::voice_channel::room_chat_of(state.read(cx), &channel).0;
                let roomy = self.width.get() >= 820.;
                let chat = (roomy && crate::ui::voice_channel::chat_open())
                    .then(|| self.chat(&linked, true, window, cx));
                crate::ui::voice_channel::render(&state, &channel, chat, window, cx)
            }
            Route::Channel { channel, .. } | Route::Conversation(channel) => {
                self.chat(&channel, false, window, cx)
            }
            Route::Server(server) => {
                crate::ui::pages::server_home::render(&state, &server, window, cx)
                    .into_any_element()
            }
            Route::Friends => {
                let st = state.clone();
                self.friends
                    .get_or_insert_with(|| {
                        cx.new(|cx| crate::ui::friends::FriendsView::new(st, window, cx))
                    })
                    .clone()
                    .into_any_element()
            }
            Route::Home => {
                let st = state.clone();
                self.home
                    .get_or_insert_with(|| {
                        cx.new(|cx| crate::ui::home::HomeView::new(st, window, cx))
                    })
                    .clone()
                    .into_any_element()
            }
            Route::Discover => {
                let st = state.clone();
                self.discover
                    .get_or_insert_with(|| {
                        cx.new(|cx| crate::ui::discover::DiscoverView::new(st, window, cx))
                    })
                    .clone()
                    .into_any_element()
            }
            Route::Teams => {
                let st = state.clone();
                self.teams
                    .get_or_insert_with(|| {
                        cx.new(|cx| crate::ui::teams::TeamsView::new(st, window, cx))
                    })
                    .clone()
                    .into_any_element()
            }
            // the pages the web's side view routes (SplitSide `sideRoutes`),
            // drawn by a copy of the pages that shows this place
            route @ (Route::ServerEvents { .. }
            | Route::MyEvents
            | Route::ServerTournaments { .. }
            | Route::Leagues { .. }
            | Route::ServerApplications { .. }
            | Route::Lobby { .. }
            | Route::Browse { .. }
            | Route::Badges
            | Route::Video { .. }) => self.pages_at(route, window, cx),
            // (0058) the gallery too; the studio keeps the whole window, and
            // two galleries at once would share one measure (`VIEW`)
            route @ Route::Designs { .. }
                if !matches!(state.read(cx).route, Route::Designs { .. })
                    && !matches!(&route, Route::Designs { path } if path.first().is_some_and(|p| p == "studio")) =>
            {
                self.pages_at(route, window, cx)
            }
            _ => elsewhere(&state, &self.path, cx),
        };
        let width = self.width.clone();
        let probe = gpui::canvas(
            move |b, window, cx| {
                let w = f32::from(b.size.width);
                if (width.get() - w).abs() > 0.5 {
                    width.set(w);
                    crate::ui::kit::remeasure::redraw(window, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .child(probe)
            .child(body)
    }
}

/// The side view of split view, beside `main` (the shell's page). Without
/// split view (or too narrow a window) the page alone.
pub fn beside(
    state: &Entity<AppState>,
    main: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let wide = window.viewport_size().width >= px(super::WIDE);
    super::set_wide(wide);
    let Some(path) = super::side_path().filter(|_| wide) else {
        // (0058) the side closed: its page goes, and the places its pages
        // showed with it (they stayed in the map for the app's life)
        if let Some(view) = VIEW.with(|v| v.borrow_mut().take()) {
            view.update(cx, |p, cx| p.release(cx));
        }
        return main;
    };
    let view = VIEW.with(|v| {
        let mut v = v.borrow_mut();
        match v.as_ref() {
            Some(view) => {
                view.update(cx, |p, cx| p.set_path(&path, cx));
                view.clone()
            }
            None => {
                let st = state.clone();
                let p = path.clone();
                let view = cx.new(|cx| PlaceView::new(st, p, cx));
                *v = Some(view.clone());
                view
            }
        }
    });
    let rtl = crate::ui::is_rtl();
    let width = AREA
        .with(Cell::get)
        .map(|b| f32::from(b.size.width))
        .unwrap_or(0.);
    // (lane screens) the side's own channel list only where both views keep
    // their least width beside it; the page never goes under MIN_SIDE (it
    // was squeezed to under 100 px in a 1000 px window)
    let route = path_route(&path);
    // (Maher 2026-12-18) a video tab is the video alone: no list beside it
    // (0058) nor room kept for one: the two halves are equal then
    let full_page = matches!(
        route,
        Route::Discover
            | Route::Designs { .. }
            | Route::Developers { .. }
            | Route::Badges
            | Route::Video { .. }
    );
    let list_open = !full_page
        && LIST_OPEN.with(Cell::get)
        && (width <= 0. || width >= 2. * MIN_SIDE + LIST_WIDTH);
    let least = MIN_SIDE + if list_open { LIST_WIDTH } else { 0. };
    let side_w = if width > 0. {
        (share_of(width, list_open) * width)
            .max(least)
            .min(width - MIN_SIDE)
            .max(160.)
    } else {
        least
    };
    let server_id = match &route {
        Route::Channel { server, .. }
        | Route::Server(server)
        | Route::Lobby { server }
        | Route::ServerEvents { server, .. } => Some(server.clone()),
        Route::ServerTournaments { server, .. } | Route::ServerApplications { server, .. } => {
            Some(server.clone())
        }
        _ => None,
    };
    let list = list_open.then(|| {
        div()
            .flex_none()
            .w(px(LIST_WIDTH))
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .bg(tok::bg_sidebar())
            .when(!rtl, |d| d.border_r_1())
            .when(rtl, |d| d.border_l_1())
            .border_color(tok::border_subtle())
            .child(crate::ui::sidebar::channel_list_at(
                state,
                server_id.as_deref(),
                &route,
                cx,
            ))
    });
    // the line between the views: 2 px in the accent, an 8 px grip; it
    // brightens over 120 ms ease when pointed at (lane motion)
    let (line_t, line_sensor) = crate::ui::kit::presence::hover(
        "split-handle-hover",
        120,
        crate::ui::kit::presence::Curve::Ease,
        window,
        cx,
    );
    let line_alpha = if DRAGGING.with(Cell::get) {
        1.
    } else {
        0.55 + 0.45 * line_t
    };
    let handle = div()
        .id("split-handle")
        .absolute()
        .top_0()
        .bottom_0()
        .when(!rtl, |d| d.left_0())
        .when(rtl, |d| d.right_0())
        .w(px(8.))
        .cursor_col_resize()
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .when(!rtl, |d| d.left_0())
                .when(rtl, |d| d.right_0())
                .w(px(2.))
                .bg(tok::accent().opacity(line_alpha)),
        )
        .child(line_sensor)
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            DRAGGING.with(|d| d.set(true));
            cx.stop_propagation();
            cx.refresh_windows();
        })
        .on_click(|ev, _, cx| {
            if ev.click_count() >= 2 {
                SHARE.with(|s| s.set(None));
                cx.refresh_windows();
            }
        });
    let split_round = view.entity_id().as_u64() as usize;
    let side = div()
        .id("split-side")
        .relative()
        .flex_none()
        .w(px(side_w))
        .h_full()
        .min_h_0()
        .overflow_hidden()
        .bg(tok::bg_sidebar())
        .on_mouse_down(MouseButton::Left, |_, _, cx| super::focus(true, cx))
        .child(
            crate::ui::kit::hrow()
                .size_full()
                .children(list)
                .child(div().flex_1().min_w_0().h_full().child(view)),
        )
        // (lane screens) asked for a channel it already shows: it flashes
        .children(crate::ui::screens::unique::overlay(
            &crate::ui::screens::unique::Pane::Side,
            window,
            cx,
        ))
        .child(handle);
    // `zSplitIn 0.22s` (0.2, 0.8, 0.2, 1): the view opens out of the page's
    // edge, from no width and faded (lane motion)
    let side = crate::ui::kit::presence::css_once(
        side,
        ("split-in", split_round),
        220,
        crate::ui::kit::presence::Curve::Micro,
        move |d, t| d.w(px(side_w * t)).opacity(t),
    );
    // while dragging: the whole window follows the pointer
    let drag = DRAGGING.with(Cell::get).then(|| {
        let size = window.viewport_size();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("split-drag")
                    .w(size.width)
                    .h(size.height)
                    .cursor_col_resize()
                    .on_mouse_move(move |ev, _, cx| {
                        let Some(area) = AREA.with(Cell::get) else {
                            return;
                        };
                        let x = f32::from(ev.position.x);
                        let (l, r) = (
                            f32::from(area.origin.x),
                            f32::from(area.origin.x + area.size.width),
                        );
                        let w = if rtl { x - l } else { r - x };
                        let total = r - l;
                        let clamped = w.max(least).min(total - MIN_SIDE);
                        SHARE.with(|s| s.set(Some(clamped / total.max(1.))));
                        cx.refresh_windows();
                    })
                    .on_mouse_up(MouseButton::Left, |_, _, cx| {
                        DRAGGING.with(|d| d.set(false));
                        cx.refresh_windows();
                    }),
            ),
        )
        .with_priority(3)
    });
    let main = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .on_mouse_down(MouseButton::Left, |_, _, cx| super::focus(false, cx))
        .child(main)
        .children(crate::ui::screens::unique::overlay(
            &crate::ui::screens::unique::Pane::Main,
            window,
            cx,
        ));
    crate::ui::kit::hrow()
        .relative()
        .size_full()
        .child(
            canvas(
                |bounds, _, _| AREA.with(|a| a.set(Some(bounds))),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(main)
        .child(side)
        .children(drag)
        .into_any_element()
}

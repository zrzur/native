//! Zrzur Voice inside Zrzur: one switch (Settings › Desktop) turns this
//! window into a small one with your voice rooms, your call and its chat;
//! one press brings the whole app back. The same account, connection and
//! call: switching never leaves a call.
//!
//! The call card, the people under a room, the call view and the room's
//! chat are the app's own ([`super::dock`], [`super::voice_channel`],
//! [`super::voice::room`], [`ChatView::room_chat`]). While it is on the
//! [`super::shell::Shell`] and its pages do not exist, so they hold no
//! memory.
//!
//! Only for talking (Maher 2026-12-23): rooms, the call and its chat. No
//! mentions and no soundboard here, and three settings pages; people turn it
//! on so that a game has the memory.
//!
//! Off by default. A link, a notification or a menu that opens a page which
//! is not a voice room brings the whole app back on that page.

use std::cell::Cell;
use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, FontWeight, SharedString, Window, div, px, size};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission;
use zrzur_i18n::t;

use super::chat::ChatView;
use super::voice::{icon, tok};
use super::{avatar, colors, is_rtl};
use crate::parity::window_place::{self, WindowPlace};
use crate::state::{AppState, Route};
use crate::voice::{self, Phase};

/// The small window, as Zrzur Voice's
pub const SIZE: (f32, f32) = (380., 660.);
/// The window that comes back when no earlier place is known
const FULL: (f32, f32) = (1280., 800.);

thread_local! {
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
    /// just switched: the way of drawing stays as it is for a moment
    static SETTLING: Cell<bool> = const { Cell::new(false) };
}

/// Turned on in Settings, or in use now
pub fn wanted() -> bool {
    on() || crate::desktop::current().voice_tools
}

/// The small window is on
pub fn on() -> bool {
    ON.with(|o| match o.get() {
        Some(on) => on,
        None => {
            let on = crate::desktop::current().voice_mode;
            o.set(Some(on));
            on
        }
    })
}

/// The settings a voice window needs; any other page opens in the whole app
pub fn has_settings(target: &crate::state::SettingsTarget) -> bool {
    use crate::state::SettingsTarget as T;
    matches!(target, T::User(page) if SETTINGS.iter().any(|(id, pages)| id == page || pages.contains(&page.as_str())))
}

/// Their entries in the settings list, with the pages under each
pub const SETTINGS: [(&str, &[&str]); 3] = [
    ("voice", &["camera", "screen", "game-keys"]),
    ("keybinds", &[]),
    ("native", &[]),
];

/// The small window on or off; what was open before comes back with "off".
pub fn set(want: bool, state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    if on() == want {
        return;
    }
    state.update(cx, |s, cx| s.close_settings(cx));
    switch(want, window, cx);
    if want {
        crate::platform::trim::let_go(window.window_handle(), state.clone(), cx);
    }
}

/// The whole app, on the settings page that was asked for
pub fn whole_for_settings(window: &mut Window, cx: &mut App) {
    if on() {
        switch(false, window, cx);
    }
}

/// A call or the window over the whole screen would keep it all
pub fn leave_full_screen(window: &mut Window, cx: &mut App) {
    if voice::get(cx).is_some_and(|v| v.read(cx).fullscreen || v.read(cx).screen_full.is_some()) {
        voice::update(cx, |v, _| {
            v.fullscreen = false;
            v.screen_full = None;
        });
    }
    if window.is_fullscreen() {
        window.toggle_fullscreen();
    }
    if window.is_maximized() && on() {
        window.zoom_window();
    }
}

/// Zrzur Voice draws with the processor: the card's driver keeps some 50 MB
/// for every program that draws with it, and the card is the game's. A
/// camera or a shared screen on show needs the card.
pub fn draw_way(videos: bool) {
    if SETTLING.with(Cell::get) {
        return;
    }
    let processor = match std::env::var("ZRZUR_DRAWING").as_deref() {
        Ok("card") => false,
        Ok("processor") => true,
        _ => on() && !videos,
    };
    if gpui::processor_drawing() != processor {
        log::info!("drawing: {}", if processor { "processor" } else { "card" });
        gpui::set_processor_drawing(processor);
    }
}

fn switch(want: bool, window: &mut Window, cx: &mut App) {
    leave_full_screen(window, cx);
    super::voice_edge::leave(window, cx);
    ON.with(|o| o.set(Some(want)));
    // the new window first, at once; the way of drawing after it, unseen
    SETTLING.with(|s| s.set(true));
    let main = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(500))
            .await;
        let _ = cx.update(|cx| {
            SETTLING.with(|s| s.set(false));
            draw_way(false);
            let _ = main.update(cx, |_, window, _| window.refresh());
        });
        // what the old way of drawing held is free by now
        cx.background_executor()
            .timer(std::time::Duration::from_millis(1500))
            .await;
        cx.background_executor()
            .spawn(async { crate::platform::trim::compact() })
            .await;
    })
    .detach();
    let mut config = crate::desktop::load();
    config.voice_mode = want;
    window.close_all_dialogs(cx);
    if want {
        let place = window_place::now(window);
        config.voice_mode_back = place;
        BACK.with(|b| b.set(place));
        if window.is_maximized() {
            window.zoom_window();
        }
        window.resize(size(px(SIZE.0), px(SIZE.1)));
    } else {
        let back = config
            .voice_mode_back
            .take()
            .or_else(|| BACK.with(|b| b.take()));
        let (w, h) = back.map_or(FULL, |b| (b.width, b.height));
        window.resize(size(px(w), px(h)));
        if let Some(b) = back {
            window_place::go_to(&b, window);
            if b.maximised {
                window.zoom_window();
            }
        }
    }
    if !crate::state::keep_place() {
        crate::desktop::save(&config);
    }
    cx.refresh_windows();
}

thread_local! {
    /// Where the whole app was, for this run
    static BACK: Cell<Option<WindowPlace>> = const { Cell::new(None) };
}

use gpui_component::WindowExt as _;

/// A named button in the window's header
fn head_button(
    id: &'static str,
    name: impl Into<SharedString>,
    picture: impl IntoElement,
    tip: String,
) -> gpui::Stateful<gpui::Div> {
    super::kit::hrow()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(10.))
        .bg(tok::bg_input())
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .active(|d| d.opacity(0.85))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_primary())
        .child(picture)
        .child(name.into())
        .tooltip(super::kit::tooltip::tooltip(tip))
}

/// What the small window shows
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    /// your servers' voice rooms, your call on top
    Rooms,
    /// the call's chat
    Chat,
    /// the call: people, cameras, shared screens
    Call,
}

/// Does going to this page need the whole app?
fn needs_whole_app(s: &AppState, route: &Route) -> bool {
    match route {
        Route::Friends | Route::Home | Route::Server(_) => false,
        Route::Channel { channel, .. } => !super::voice_channel::is_voice(s, channel),
        _ => true,
    }
}

/// A server is open in the list when you opened it, or, until you choose,
/// when someone is in one of its rooms or it is the only one.
fn shown_open(chosen: Option<bool>, people: usize, servers: usize) -> bool {
    chosen.unwrap_or(people > 0 || servers == 1)
}

pub struct VoiceModeView {
    state: Entity<AppState>,
    page: Page,
    /// servers opened or closed by hand
    opened: HashMap<String, bool>,
    /// the call's chat, kept only while it is shown
    chat: Option<(String, Entity<ChatView>)>,
    route: Route,
    focus: gpui::FocusHandle,
}

impl VoiceModeView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&state, window, |this: &mut Self, state, window, cx| {
            let route = state.read(cx).route.clone();
            if route != this.route {
                this.route = route.clone();
                if on() && needs_whole_app(state.read(cx), &route) {
                    let st = this.state.clone();
                    window.defer(cx, move |window, cx| set(false, &st, window, cx));
                }
            }
            cx.notify();
        })
        .detach();
        let v = voice::entity(cx);
        cx.observe(&v, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |_, window, cx| {
            window.defer(cx, super::voice_edge::activated);
        })
        .detach();
        #[cfg(debug_assertions)]
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(d) = ev {
                    this.dev(&d.name, &d.arg, window, cx);
                }
            },
        )
        .detach();
        let route = state.read(cx).route.clone();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            state,
            page: Page::Rooms,
            opened: HashMap::new(),
            chat: None,
            route,
            focus,
        }
    }

    /// `small off|rooms|chat|call|hide|out|right|left|top|bottom`
    #[cfg(debug_assertions)]
    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match (name, arg.trim()) {
            ("small", "off") => {
                let st = self.state.clone();
                window.defer(cx, move |window, cx| set(false, &st, window, cx));
            }
            ("small", "hide") => {
                let st = self.state.clone();
                window.defer(cx, move |window, cx| {
                    super::voice_edge::tuck(&st, window, cx)
                });
            }
            ("small", "out") => window.defer(cx, super::voice_edge::pull),
            ("small", side @ ("right" | "left" | "top" | "bottom")) => {
                use super::voice_edge::Side;
                let side = match side {
                    "left" => Side::Left,
                    "top" => Side::Top,
                    "bottom" => Side::Bottom,
                    _ => Side::Right,
                };
                window.defer(cx, move |window, cx| {
                    super::voice_edge::choose(side, window, cx)
                });
            }
            ("small", "chat") => self.go(Page::Chat, cx),
            ("small", "call") => self.go(Page::Call, cx),
            ("small", _) => self.go(Page::Rooms, cx),
            _ => {}
        }
    }

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        // the window is small: a shared screen takes its width at once
        if page == Page::Call {
            let screen = voice::get(cx).and_then(|v| {
                let vs = v.read(cx);
                if vs.focus.is_some() {
                    None
                } else {
                    vs.first_screen()
                }
            });
            if screen.is_some() {
                voice::set_focus(screen, cx);
            }
        }
        cx.notify();
    }

    fn shortcut(
        &mut self,
        a: &crate::logic::keys::Shortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use zrzur_logic::keybinds::keymap::ShortcutId as K;
        let in_call = voice::current_channel(cx).is_some();
        match a.id() {
            Some(K::LeaveCall) if in_call => voice::leave(cx),
            Some(K::ToggleMute) if in_call => voice::toggle_mute(&self.state, cx),
            Some(K::ToggleDeafen) if in_call => voice::toggle_deafen(&self.state, cx),
            _ => cx.propagate(),
        }
    }

    /// The top of the window: where you are, the arrow that hides the window
    /// at the side of the screen, and the button to the whole app
    fn header(&self, title: String, back: bool, cx: &mut Context<Self>) -> AnyElement {
        let rtl = is_rtl();
        let (state, st) = (self.state.clone(), self.state.clone());
        super::kit::hrow()
            .flex_none()
            .h(px(48.))
            .px(px(8.))
            .gap(px(6.))
            .child(if back {
                square(
                    "voice-mode-back",
                    if rtl { "arrow-right" } else { "arrow-left" },
                    t("Back").into_owned(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.go(Page::Rooms, cx)))
                .into_any_element()
            } else {
                div().w(px(4.)).into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(rtl, |d| d.text_right())
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(crate::ui::dir_text::auto_one(&title)),
            )
            .when(
                super::voice_edge::SUPPORTED
                    && super::voice_edge::shown() == super::voice_edge::Shown::Free,
                |d| {
                    let arrow = icon(super::voice_edge::hide_arrow(), 16., tok::fg_primary());
                    d.child(
                        head_button(
                            "voice-mode-hide",
                            t("Hide"),
                            arrow,
                            super::voice_switch::hint(
                                t("Hide to the side of the screen").into_owned(),
                                super::voice_switch::Action::Show,
                            ),
                        )
                        .on_click(move |_, window, cx| super::voice_edge::tuck(&st, window, cx)),
                    )
                },
            )
            .child(
                head_button(
                    "voice-mode-whole",
                    t("Whole app"),
                    icon("arrows-out", 16., tok::fg_primary()),
                    super::voice_switch::hint(
                        t("Open the whole Zrzur").into_owned(),
                        super::voice_switch::Action::Switch,
                    ),
                )
                .on_click(move |_, window, cx| set(false, &state, window, cx)),
            )
            .into_any_element()
    }

    /// Your call: the room, who is in it, its chat and the call view
    fn call_card(&self, channel: &str, cx: &mut Context<Self>) -> AnyElement {
        let rtl = is_rtl();
        let s = self.state.read(cx);
        let (name, place) = names(s, channel);
        let people = super::voice_channel::sidebar_participants(&self.state, channel, cx);
        let timer = super::voice::preview::call_timer(&self.state, channel, cx);
        v_flex()
            .flex_none()
            .mx(px(8.))
            .mb(px(8.))
            .pb(px(6.))
            .rounded(px(14.))
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::border_subtle())
            .child(
                super::kit::hrow()
                    .px(px(12.))
                    .pt(px(12.))
                    .pb(px(4.))
                    .gap(px(10.))
                    .child(icon("speaker-high", 20., tok::presence_online()))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .when(rtl, |d| d.items_end())
                            .child(line(&name, 15., FontWeight::SEMIBOLD, tok::fg_primary()))
                            .children(
                                place.map(|p| line(&p, 12., FontWeight::NORMAL, tok::fg_muted())),
                            ),
                    )
                    .children(timer),
            )
            .children(people)
            .child(
                entry(
                    "voice-mode-chat",
                    "chat-circle",
                    t("Room chat").into_owned(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.go(Page::Chat, cx))),
            )
            .child(
                entry(
                    "voice-mode-call",
                    "video-camera",
                    t("Cameras and shared screens").into_owned(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.go(Page::Call, cx))),
            )
            .into_any_element()
    }

    /// One server and its voice rooms
    fn server(
        &self,
        server: &v0::Server,
        rooms: &[String],
        servers: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rtl = is_rtl();
        let s = self.state.read(cx);
        let people: usize = rooms
            .iter()
            .map(|r| s.store.voice.get(r).map_or(0, |l| l.len()))
            .sum();
        let open = shown_open(self.opened.get(&server.id).copied(), people, servers);
        let picture = server.icon.as_ref().and_then(|f| avatar::file_url(s, f));
        let id = server.id.clone();
        let mut list = v_flex().flex_none().child(
            super::kit::hrow()
                .id(SharedString::from(format!("vm-server:{}", server.id)))
                .mx(px(8.))
                .h(px(44.))
                .px(px(8.))
                .gap(px(10.))
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .active(|d| d.opacity(0.85))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.opened.insert(id.clone(), !open);
                    cx.notify();
                }))
                .child(super::frame::server_icon(picture, &server.name, 28.))
                .child(div().flex_1().min_w_0().child(line(
                    &server.name,
                    14.,
                    FontWeight::SEMIBOLD,
                    tok::fg_primary(),
                )))
                .when(!open && people > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(tok::fg_muted())
                            .child(people.to_string()),
                    )
                })
                .child(icon(
                    if open {
                        "caret-down"
                    } else if rtl {
                        "caret-left"
                    } else {
                        "caret-right"
                    },
                    14.,
                    tok::fg_muted(),
                )),
        );
        if open {
            for room in rooms {
                list = list.child(self.room(room, cx));
            }
            list = list.child(div().h(px(6.)));
        }
        list.into_any_element()
    }

    fn room(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let rtl = is_rtl();
        let s = self.state.read(cx);
        let Some(v0::Channel::TextChannel {
            name,
            voice: Some(info),
            ..
        }) = s.store.channels.get(id)
        else {
            return div().into_any_element();
        };
        let closed = !super::menus::perm::channel(s, id, Permission::Connect);
        let maker = voice::is_room_maker(&self.state, id, cx);
        let count = s.store.voice.get(id).map_or(0, |l| l.len());
        let limit = info.max_users.map(|m| m as usize).filter(|m| *m > 0);
        let glyph = if closed {
            "lock-simple"
        } else if maker {
            "speaker-plus"
        } else {
            "speaker-high"
        };
        let (state, room) = (self.state.clone(), id.to_owned());
        let (mst, mid) = (self.state.clone(), id.to_owned());
        v_flex()
            .flex_none()
            .child(
                super::kit::hrow()
                    .id(SharedString::from(format!("vm-room:{id}")))
                    .when(!rtl, |d| d.ml(px(34.)).mr(px(8.)))
                    .when(rtl, |d| d.mr(px(34.)).ml(px(8.)))
                    .h(px(36.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(10.))
                    .when(!closed, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .active(|d| d.opacity(0.85))
                            .on_click(move |_, _, cx| voice::join(&state, &room, cx))
                    })
                    .when(closed, |d| {
                        d.tooltip(super::kit::tooltip::tooltip(
                            t("You can't join this voice channel").into_owned(),
                        ))
                    })
                    .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                        cx.stop_propagation();
                        super::menus::open_channel_menu(&mst, &mid, ev.position, window, cx)
                    })
                    .child(icon(glyph, 18., tok::icon_muted()))
                    .child(div().flex_1().min_w_0().child(line(
                        name,
                        14.,
                        FontWeight::MEDIUM,
                        if closed {
                            tok::fg_muted()
                        } else {
                            tok::fg_secondary()
                        },
                    )))
                    .children(super::voice::preview::call_timer(&self.state, id, cx))
                    .children(super::sidebar::occupancy(count, limit, rtl)),
            )
            .children(
                super::voice_channel::sidebar_participants(&self.state, id, cx).map(|people| {
                    div()
                        .when(!rtl, |d| d.ml(px(26.)))
                        .when(rtl, |d| d.mr(px(26.)))
                        .child(people)
                }),
            )
            .into_any_element()
    }

    fn rooms(&self, call: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let lists: Vec<(v0::Server, Vec<String>)> = {
            let s = self.state.read(cx);
            s.store
                .ordered_servers()
                .into_iter()
                .filter_map(|server| {
                    let rooms: Vec<String> = s
                        .store
                        .server_layout(server)
                        .into_iter()
                        .flat_map(|(_, list)| list)
                        .filter(|id| {
                            call != Some(id.as_str()) && super::voice_channel::is_voice(s, id)
                        })
                        .collect();
                    (!rooms.is_empty()).then(|| (server.clone(), rooms))
                })
                .collect()
        };
        let mut body = v_flex()
            .id("voice-mode-rooms")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll();
        if let Some(channel) = call {
            body = body.child(self.call_card(channel, cx));
        }
        if lists.is_empty() && call.is_none() {
            return body
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px(px(24.))
                        .text_center()
                        .text_size(px(14.))
                        .text_color(tok::fg_muted())
                        .child(crate::ui::dir_text::says(&t(
                            "Your servers have no voice channels you can see.",
                        ))),
                )
                .into_any_element();
        }
        let servers = lists.len();
        for (server, rooms) in &lists {
            body = body.child(self.server(server, rooms, servers, cx));
        }
        body.child(div().h(px(8.))).into_any_element()
    }
}

/// The call's room and the server it is in (a person or a group: only the name)
fn names(s: &AppState, channel: &str) -> (String, Option<String>) {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, server, .. }) => (
            name.clone(),
            s.store.servers.get(server).map(|sv| sv.name.clone()),
        ),
        Some(v0::Channel::Group { name, .. }) => (name.clone(), None),
        Some(ch @ v0::Channel::DirectMessage { .. }) => (
            s.store
                .dm_partner(ch)
                .map(|u| super::people::name_in(&s.store, &u.id, None))
                .unwrap_or_default(),
            None,
        ),
        _ => (String::new(), None),
    }
}

/// One line of a name, "…" on its end side, on the page's start side
fn line(text: &str, points: f32, weight: FontWeight, color: gpui::Hsla) -> AnyElement {
    let rtl = is_rtl();
    div()
        .w_full()
        .truncate()
        .when(rtl, |d| d.text_right())
        .when(crate::ui::dir_text::has_arabic(text), |d| {
            d.flex().when(rtl, |d| d.justify_end())
        })
        .text_size(px(points))
        .line_height(px(points + 6.))
        .font_weight(weight)
        .text_color(color)
        .child(crate::ui::dir_text::auto_one(text))
        .into_any_element()
}

/// A bare icon button of the header
fn square(id: &'static str, glyph: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .active(|d| d.opacity(0.8))
        .child(icon(glyph, 18., tok::fg_secondary()))
        .tooltip(super::kit::tooltip::tooltip(label))
}

/// A row of the call card that opens something
fn entry(id: &'static str, glyph: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
    super::kit::hrow()
        .id(id)
        .mx(px(6.))
        .h(px(38.))
        .px(px(8.))
        .gap(px(10.))
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .active(|d| d.opacity(0.85))
        .child(icon(glyph, 18., tok::icon_neutral()))
        .child(div().flex_1().min_w_0().child(line(
            &label,
            14.,
            FontWeight::MEDIUM,
            tok::fg_primary(),
        )))
        .child(icon(
            if is_rtl() {
                "caret-left"
            } else {
                "caret-right"
            },
            14.,
            tok::fg_muted(),
        ))
}

impl Render for VoiceModeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::screens::set_window(window);
        super::voice::soundboard::note_dialog(window.has_active_dialog(cx));
        let call = voice::current_channel(cx);
        if super::voice_edge::shown() == super::voice_edge::Shown::Tab {
            self.chat = None;
            draw_way(false);
            // the caller's tone and a missed call go on without their card
            let rings = super::voice::ringing::render(&self.state, window, cx).is_some();
            return super::voice_edge::tab(rings, cx);
        }
        if call.is_none() {
            self.page = Page::Rooms;
        }
        if self.page != Page::Chat {
            self.chat = None;
        }
        draw_way(self.page == Page::Call);
        let p = colors(cx);
        let title = call
            .as_deref()
            .map(|c| names(self.state.read(cx), c).0)
            .unwrap_or_default();
        let mut alone = false;
        let (head, body) = match (self.page, call.as_deref()) {
            (Page::Chat, Some(channel)) => {
                let linked = super::voice_channel::room_chat_of(self.state.read(cx), channel).0;
                if self.chat.as_ref().is_none_or(|(c, _)| c != &linked) {
                    let (st, ch) = (self.state.clone(), linked.clone());
                    self.chat =
                        Some((linked, cx.new(|cx| ChatView::room_chat(st, ch, window, cx))));
                }
                let chat = self
                    .chat
                    .as_ref()
                    .map(|(_, v)| v.clone().into_any_element());
                let body = div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(p.bg_chat)
                    .children(chat)
                    .into_any_element();
                (self.header(title, true, cx), body)
            }
            (Page::Call, Some(_)) => {
                voice::mark_seen(cx);
                super::voice::stage::ensure(&self.state, cx);
                let v = voice::entity(cx);
                let vs = v.read(cx);
                alone = vs.fullscreen || vs.screen_full.is_some();
                let shown = vs.phase != Phase::Idle;
                let room =
                    shown.then(|| super::voice::room::render(&self.state, vs, &p, window, cx));
                let body = div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(tok::call_bg())
                    .children(room)
                    .into_any_element();
                (self.header(title, true, cx), body)
            }
            _ => (
                self.header(t("Voice channels").into_owned(), false, cx),
                self.rooms(call.as_deref(), cx),
            ),
        };
        let ringing = super::voice::ringing::render(&self.state, window, cx);
        v_flex()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .bg(super::frame::tok::bg_frame())
            .on_action(cx.listener(Self::shortcut))
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                if ev.keystroke.key != "escape" {
                    return;
                }
                if super::voice::room::on_escape(cx) {
                    cx.stop_propagation();
                } else if this.page != Page::Rooms {
                    this.go(Page::Rooms, cx);
                    cx.stop_propagation();
                } else if super::voice_edge::shown() == super::voice_edge::Shown::Out {
                    let st = this.state.clone();
                    window.defer(cx, move |window, cx| {
                        super::voice_edge::tuck(&st, window, cx)
                    });
                    cx.stop_propagation();
                }
            }))
            // a shared screen or the call over the whole window: nothing else
            .when(!alone, |d| d.child(head))
            .child(body)
            // the call view has these buttons itself
            .when(!alone && self.page != Page::Call, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w_full()
                        .p(px(super::dock::GAP))
                        .child(super::dock::render(&self.state, cx)),
                )
            })
            .children(ringing)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_opens_for_people_or_by_hand() {
        assert!(!shown_open(None, 0, 5));
        assert!(shown_open(None, 2, 5), "someone is there");
        assert!(shown_open(None, 0, 1), "the only server");
        assert!(
            !shown_open(Some(false), 2, 1),
            "closed by hand stays closed"
        );
        assert!(shown_open(Some(true), 0, 5));
    }

    #[test]
    fn every_icon_of_the_window_is_drawn() {
        for name in [
            "arrow-left",
            "arrow-right",
            "arrows-out",
            "caret-down",
            "caret-left",
            "caret-right",
            "chat-circle",
            "lock-simple",
            "speaker-high",
            "speaker-plus",
            "video-camera",
        ] {
            assert!(
                super::super::voice::has_icon(name),
                "{name} would be an empty picture"
            );
        }
    }

    #[test]
    fn it_is_off_until_chosen() {
        assert!(!crate::desktop::DesktopConfig::default().voice_mode);
        let old: crate::desktop::DesktopConfig =
            serde_json::from_str("{}").expect("an older file reads");
        assert!(!old.voice_mode && old.voice_mode_back.is_none());
    }
}

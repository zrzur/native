//! The call in a window of its own (Discord's "Pop Out", the web's
//! `openInWindow` for a place of the app): the same call view as the
//! channel's page (`ui/voice/room.rs`), in a second window that can sit on
//! another screen. While it is open the main window's floating call card
//! steps aside; closing it, or the call ending, brings the card back.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Window, div, px,
};

use crate::state::AppState;
use crate::voice::{self, Phase};

static OPEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The call's window while open (main thread)
    static HANDLE: std::cell::RefCell<Option<gpui::AnyWindowHandle>> = const { std::cell::RefCell::new(None) };
}

/// Is the call shown in its own window now?
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// The window the call and its activity are shown in: its own while open,
/// else the main one. An activity of a chat stands in the main window.
pub fn window_of_call(cx: &App) -> Option<gpui::AnyWindowHandle> {
    if crate::ui::activity::in_chat() {
        return crate::redraw::main_handle(cx);
    }
    let own = HANDLE
        .with(|h| *h.borrow())
        .filter(|h| is_open() && cx.windows().iter().any(|w| w.window_id() == h.window_id()));
    own.or_else(|| crate::redraw::main_handle(cx))
}

struct PopOut {
    state: Entity<AppState>,
}

impl Render for PopOut {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let in_call = voice::get(cx).is_some_and(|v| {
            let vs = v.read(cx);
            vs.phase != Phase::Idle && vs.channel.is_some()
        });
        if !in_call {
            // the call ended: the window goes with it
            OPEN.store(false, Ordering::Relaxed);
            crate::ui::activity::go_home();
            window.remove_window();
            return div().into_any_element();
        }
        voice::mark_seen(cx);
        crate::ui::activity::ensure(&self.state, true, window, cx);
        crate::ui::activity::after_frame(window);
        #[cfg(windows)]
        if let Some(game) = crate::ui::activity::full::layer(&self.state, window, cx) {
            return game;
        }
        // streamer mode: a private call's window is private
        let shows = crate::ui::stream_privacy::call(self.state.read(cx), cx);
        crate::ui::stream_privacy::begin(shows.as_slice(), window);
        let v = voice::get(cx).expect("in a call");
        let vs = v.read(cx);
        // the call's buttons (mute, deafen, camera, share, leave) are in the
        // call view's own row under it (`own_window`): the window adds no row
        // of its own, which showed them twice (Maher 2026-12-18)
        let room = crate::ui::voice::room::render_in(&self.state, vs, &p, true, window, cx);
        let vs_channel = vs.channel.clone();
        // our bar on top, the call's channel in its centre (ui/frame.rs)
        let channel_name = vs
            .channel
            .as_ref()
            .and_then(|c| match self.state.read(cx).store.channels.get(c) {
                Some(zrzur_core::models::Channel::TextChannel { name, .. }) => Some(name.clone()),
                Some(zrzur_core::models::Channel::Group { name, .. }) => Some(name.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let centre = crate::ui::kit::hrow()
            .gap(px(8.))
            .min_w_0()
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(crate::ui::frame::tok::fg_primary())
            .child(
                div()
                    .text_color(crate::ui::frame::tok::icon_muted())
                    .child(crate::ui::frame::icon("speaker-high", 16.)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(crate::ui::dir_text::auto_one(&channel_name)),
            )
            .into_any_element();
        let bar = crate::ui::frame::window_bar(centre, window, cx);
        let below = if bar.is_some() { 32. } else { 0. };
        // (lane screens) the pin: kept above other windows (a game) or not
        let pinned = crate::ui::screens::windows::call_on_top();
        let hwnd = crate::overlay::win::hwnd_of(window);
        // in the line of an activity's head, one step after its buttons
        let (from_top, from_side) = if vs_channel
            .as_deref()
            .is_some_and(crate::ui::activity::inside)
        {
            (2., 14.)
        } else {
            (8., 8.)
        };
        let pin = {
            use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};
            let color = if pinned {
                crate::ui::frame::tok::fg_primary()
            } else {
                crate::ui::frame::tok::fg_muted()
            };
            div()
                .id("popout-pin")
                .absolute()
                .top(px(from_top + below))
                .when(crate::ui::is_rtl(), |d| d.left(px(from_side)))
                .when(!crate::ui::is_rtl(), |d| d.right(px(from_side)))
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .when(pinned, |d| d.bg(crate::ui::frame::tok::bg_raised()))
                .hover(|d| d.bg(crate::ui::frame::tok::bg_raised()))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    if pinned {
                        zrzur_i18n::t("Unpin")
                    } else {
                        zrzur_i18n::t("Pin")
                    }
                    .into_owned(),
                ))
                .on_click(move |_, window, _| {
                    crate::ui::screens::windows::set_call_on_top(!pinned, hwnd);
                    window.refresh();
                })
                .child(crate::ui::chat::icons::icon("push-pin", 18., color))
        };
        div()
            .relative()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.fg_primary)
            .font_family(crate::ui::reading::ui_font())
            .flex()
            .flex_col()
            .children(bar)
            .child(div().flex_1().min_h_0().w_full().child(room))
            .child(pin)
            .into_any_element()
    }
}

/// Opens the call's window (or brings it forward when open).
pub fn open(state: &Entity<AppState>, cx: &mut App) {
    if voice::current_channel(cx).is_none() {
        return;
    }
    if OPEN.swap(true, Ordering::Relaxed) {
        // already open: brought forward
        if let Some(handle) = HANDLE.with(|h| *h.borrow()) {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
        return;
    }
    let state = state.clone();
    // (lane screens) on another screen than the main window, then where it
    // was left; kept above a game while pinned (ui/screens/windows.rs)
    let options =
        crate::ui::screens::windows::options("call", (720., 480.), false, (400., 300.), cx);
    let opened = cx.open_window(options, move |window, cx| {
        crate::ui::screens::windows::call_opened(window);
        crate::overlay::win::round_corners(crate::overlay::win::hwnd_of(window));
        let voice_entity = voice::entity(cx);
        let view = cx.new(|cx: &mut Context<PopOut>| {
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            cx.observe(&voice_entity, |_, _, cx| cx.notify()).detach();
            PopOut { state }
        });
        crate::ui::frame::on_close(window, cx, |window, cx| {
            crate::ui::screens::windows::remember("call", window, cx);
            crate::ui::activity::go_home();
            OPEN.store(false, Ordering::Relaxed);
            cx.refresh_windows();
            true
        });
        cx.refresh_windows();
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    });
    cx.spawn(async move |_: &mut gpui::AsyncApp| match opened.await {
        Ok(handle) => HANDLE.with(|h| *h.borrow_mut() = Some(handle.into())),
        Err(e) => {
            OPEN.store(false, Ordering::Relaxed);
            log::warn!("call window not opened: {e}");
        }
    })
    .detach();
}

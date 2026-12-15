//! The call in a window of its own (Discord's "Pop Out", the web's
//! `openInWindow` for a place of the app): the same call view as the
//! channel's page (`ui/voice/room.rs`), in a second window that can sit on
//! another screen. While it is open the main window's floating call card
//! steps aside; closing it, or the call ending, brings the card back.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, px, size,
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
            window.remove_window();
            return div().into_any_element();
        }
        voice::mark_seen(cx);
        let v = voice::get(cx).expect("in a call");
        let vs = v.read(cx);
        let room = crate::ui::voice::room::render(&self.state, vs, &p, window, cx);
        div()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.fg_primary)
            .font_family(crate::theme::UI_FONT)
            .child(room)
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
    let bounds = Bounds::centered(None, size(px(720.), px(480.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(400.), px(300.))),
        titlebar: Some(TitlebarOptions { title: Some(crate::platform::identity::NAME.into()), appears_transparent: false, traffic_light_position: None }),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        let voice_entity = voice::entity(cx);
        let view = cx.new(|cx: &mut Context<PopOut>| {
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            cx.observe(&voice_entity, |_, _, cx| cx.notify()).detach();
            PopOut { state }
        });
        window.on_window_should_close(cx, |_, cx| {
            OPEN.store(false, Ordering::Relaxed);
            cx.refresh_windows();
            true
        });
        cx.refresh_windows();
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    });
    cx.spawn(async move |_: &mut gpui::AsyncApp| {
        match opened.await {
            Ok(handle) => HANDLE.with(|h| *h.borrow_mut() = Some(handle.into())),
            Err(e) => {
                OPEN.store(false, Ordering::Relaxed);
                log::warn!("call window not opened: {e}");
            }
        }
    })
    .detach();
}

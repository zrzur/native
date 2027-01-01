//! (lane screens) Windows of their own for the second screen (proposal
//! 0038 stage 2, 0040 stage 3; the web's `side_window.rs` in the Tauri app):
//!
//! - **A place in a window**: any channel, conversation or page
//!   ([`open_place`], the channel menu's and a part's "Open in a new
//!   window"). At most two; a third reuses the oldest. The first time it
//!   opens on another screen than the main window, a tall one first, up to
//!   640 wide and as tall as that screen; after that where it was left (the
//!   screen is known by its id, so a screen that is gone is not used).
//! - **The call window** (`parity/popout.rs`) is placed the same way and is
//!   kept above other windows (a game) while pinned; the pin is kept.
//!
//! Places are kept in `screens.json` beside the app's other files. A side
//! window is the same `PlaceView` the split view and the parts use: no
//! second app, only one more window of the same views (and its own memory:
//! one chat view, its pictures from the shared cache).

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, DisplayId, Entity, Pixels, TitlebarOptions,
    Window, WindowBounds, WindowOptions, point, px, size,
};
use serde::{Deserialize, Serialize};

use crate::state::AppState;
use crate::ui::tabs::side::PlaceView;

/// At most this many place windows
const MAX_SIDE: usize = 2;

/// Where a window was, in the app's (logical) screen coordinates
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    /// the screen's id (`PlatformDisplay::uuid`)
    pub display: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    spots: HashMap<String, Spot>,
    /// the call window above other windows
    #[serde(default = "yes")]
    call_on_top: bool,
}

fn yes() -> bool {
    true
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            spots: HashMap::new(),
            call_on_top: true,
        }
    }
}

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("screens.json")
}

fn load() -> Kept {
    std::fs::read(file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn store(k: &Kept) {
    if let Ok(b) = serde_json::to_vec_pretty(k) {
        let _ = std::fs::write(file(), b);
    }
}

thread_local! {
    /// the open place windows, oldest first
    static SIDE: RefCell<Vec<(AnyWindowHandle, Entity<PlaceView>, String)>> = const { RefCell::new(Vec::new()) };
}

/// One screen as the app sees it
#[derive(Clone, Debug)]
pub struct Screen {
    pub id: Option<DisplayId>,
    pub uuid: String,
    pub bounds: (f32, f32, f32, f32),
}

/// Where a window goes: its kept spot when that screen is still there and
/// the spot is on it, else on the first other screen than `main` (tall
/// ones first), else on `main`. `default` is the wanted size; `tall_fill`
/// makes it as tall as the screen (place windows).
pub fn choose(
    kept: Option<&Spot>,
    screens: &[Screen],
    main: Option<&str>,
    default: (f32, f32),
    tall_fill: bool,
) -> Option<(usize, (f32, f32, f32, f32))> {
    if let Some(k) = kept
        && let Some(i) = screens.iter().position(|s| s.uuid == k.display)
    {
        let (sx, sy, sw, sh) = screens[i].bounds;
        let w = k.width.min(sw).max(200.);
        let h = k.height.min(sh).max(150.);
        let x = k.x.clamp(sx, sx + sw - w);
        let y = k.y.clamp(sy, sy + sh - h);
        return Some((i, (x, y, w, h)));
    }
    let others: Vec<usize> = (0..screens.len())
        .filter(|&i| Some(screens[i].uuid.as_str()) != main)
        .collect();
    let pick = others
        .iter()
        .copied()
        .find(|&i| screens[i].bounds.3 > screens[i].bounds.2)
        .or_else(|| others.first().copied())
        .or_else(|| screens.iter().position(|s| Some(s.uuid.as_str()) == main))
        .or(if screens.is_empty() { None } else { Some(0) })?;
    let (sx, sy, sw, sh) = screens[pick].bounds;
    let w = default.0.min(sw * 0.9);
    let h = if tall_fill {
        sh * 0.94
    } else {
        default.1.min(sh * 0.9)
    };
    Some((pick, (sx + (sw - w) / 2., sy + (sh - h) / 2., w, h)))
}

fn screens(cx: &App) -> Vec<Screen> {
    cx.displays()
        .iter()
        .map(|d| {
            let b = d.bounds();
            Screen {
                id: Some(d.id()),
                uuid: d
                    .uuid()
                    .map(|u| u.to_string())
                    .unwrap_or_else(|_| format!("{:?}", d.id())),
                bounds: (
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                ),
            }
        })
        .collect()
}

fn main_screen(cx: &mut App) -> Option<String> {
    let main = crate::redraw::main_handle(cx)?;
    main.update(cx, |_, w, cx| {
        w.display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|u| u.to_string())
    })
    .ok()
    .flatten()
}

/// The window options for the window kept as `slot`.
pub fn options(
    slot: &str,
    default: (f32, f32),
    tall_fill: bool,
    min: (f32, f32),
    cx: &mut App,
) -> WindowOptions {
    let kept = load();
    let all = screens(cx);
    let main = main_screen(cx);
    let (display_id, bounds) = match choose(
        kept.spots.get(slot),
        &all,
        main.as_deref(),
        default,
        tall_fill,
    ) {
        Some((i, (x, y, w, h))) => (
            all[i].id,
            Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
        ),
        None => (
            None,
            Bounds::centered(None, size(px(default.0), px(default.1)), cx),
        ),
    };
    // our bar and buttons, as the main window (ui/frame.rs)
    crate::ui::frame::window_options(WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        window_min_size: Some(size(px(min.0), px(min.1))),
        // a test run does not take the front from whoever sits here
        focus: !(cfg!(debug_assertions) && std::env::var_os("ZRZUR_DEV_COMMANDS").is_some()),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::platform::identity::NAME.into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        ..Default::default()
    })
}

/// Keeps where the window `slot` is now (on closing it).
pub fn remember(slot: &str, window: &Window, cx: &App) {
    let b: Bounds<Pixels> = match window.window_bounds() {
        WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b,
    };
    let Some(display) = window
        .display(cx)
        .and_then(|d| d.uuid().ok())
        .map(|u| u.to_string())
    else {
        return;
    };
    let spot = Spot {
        display,
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        width: f32::from(b.size.width),
        height: f32::from(b.size.height),
    };
    if spot.width < 200. || spot.height < 150. {
        return;
    }
    let mut k = load();
    k.spots.insert(slot.to_owned(), spot);
    store(&k);
}

/// The call window above other windows?
pub fn call_on_top() -> bool {
    load().call_on_top
}

/// Pins or unpins the call window (`hwnd` its native handle), kept.
pub fn set_call_on_top(on: bool, hwnd: isize) {
    let mut k = load();
    k.call_on_top = on;
    store(&k);
    super::monitors::set_on_top(hwnd, on);
}

/// Called with the call window once it is open: pinned if it was.
pub fn call_opened(window: &Window) {
    if call_on_top() {
        super::monitors::set_on_top(crate::overlay::win::hwnd_of(window), true);
    }
}

/// Opens `path` (a place: `/server/<s>/channel/<c>`, `/channel/<c>`,
/// `/friends`…) in a window of its own, or shows it in the oldest one when
/// two are open already.
pub fn open_place(state: &Entity<AppState>, path: String, cx: &mut App) {
    // already open somewhere: brought forward
    let found = SIDE.with(|s| {
        s.borrow()
            .iter()
            .find(|(_, _, p)| *p == path)
            .map(|(h, _, _)| *h)
    });
    if let Some(h) = found {
        let _ = h.update(cx, |_, w, _| w.activate_window());
        return;
    }
    let full = SIDE.with(|s| s.borrow().len() >= MAX_SIDE);
    if full {
        let oldest = SIDE.with(|s| s.borrow_mut().remove(0));
        let (h, view, _) = oldest;
        view.update(cx, |v, cx| v.set_path(&path, cx));
        let _ = h.update(cx, |_, w, _| w.activate_window());
        SIDE.with(|s| s.borrow_mut().push((h, view, path)));
        return;
    }
    let slot = format!("side{}", SIDE.with(|s| s.borrow().len()));
    let options = options(&slot, (640., 900.), true, (super::MIN_WINDOW.0, 400.), cx);
    let state = state.clone();
    let p = path.clone();
    let opened = cx.open_window(options, move |window, cx| {
        // Windows 11 round corners, as the main window (overlay/win.rs)
        crate::overlay::win::round_corners(crate::overlay::win::hwnd_of(window));
        let view = cx.new(|cx| PlaceView::new(state, p.clone(), cx));
        let keep = view.clone();
        let slot2 = slot.clone();
        crate::ui::frame::on_close(window, cx, move |window, cx| {
            remember(&slot2, window, cx);
            let handle = window.window_handle();
            SIDE.with(|s| s.borrow_mut().retain(|(h, _, _)| *h != handle));
            true
        });
        SIDE.with(|s| s.borrow_mut().push((window.window_handle(), keep, p)));
        let root = cx.new(|_| Frame { view });
        cx.new(|cx| gpui_component::Root::new(root, window, cx))
    });
    cx.spawn(async move |_: &mut gpui::AsyncApp| {
        if let Err(e) = opened.await {
            log::warn!("screens: no window for {path}: {e}");
        }
    })
    .detach();
}

/// The place's window: the app's background and font around the place
struct Frame {
    view: Entity<PlaceView>,
}

impl gpui::Render for Frame {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        let p = crate::ui::colors(cx);
        let path = self.view.read(cx).path().to_owned();
        // streamer mode: this window for itself (ui/stream_privacy.rs)
        crate::ui::stream_privacy::begin(
            crate::ui::stream_privacy::place(&path).as_slice(),
            window,
        );
        let centre = crate::ui::frame::place_centre(self.view.read(cx).state().read(cx), &path);
        gpui::div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg_chat)
            .text_color(p.fg_primary)
            .font_family(crate::ui::reading::ui_font())
            .children(crate::ui::frame::window_bar(centre, window, cx))
            .child(
                gpui::div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.view.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scr(uuid: &str, b: (f32, f32, f32, f32)) -> Screen {
        Screen {
            id: None,
            uuid: uuid.into(),
            bounds: b,
        }
    }

    #[test]
    fn a_new_window_goes_to_the_tall_side_screen() {
        let all = [
            scr("main", (0., 0., 1920., 1080.)),
            scr("wide", (1920., 0., 2560., 1440.)),
            scr("tall", (-1080., 0., 1080., 1920.)),
        ];
        let (i, (x, _, w, h)) = choose(None, &all, Some("main"), (640., 900.), true).unwrap();
        assert_eq!(i, 2);
        assert_eq!(w, 640.);
        assert!((h - 1804.8).abs() < 0.1);
        assert_eq!(x, -1080. + 220.);
    }

    #[test]
    fn a_kept_spot_on_a_screen_that_is_gone_is_not_used() {
        let all = [scr("main", (0., 0., 1920., 1080.))];
        let gone = Spot {
            display: "tall".into(),
            x: -1000.,
            y: 0.,
            width: 640.,
            height: 1800.,
        };
        let (i, (_, _, w, h)) =
            choose(Some(&gone), &all, Some("main"), (720., 480.), false).unwrap();
        assert_eq!(i, 0);
        assert_eq!((w, h), (720., 480.));
        // and a kept spot on a screen that is there, pulled inside it
        let here = Spot {
            display: "main".into(),
            x: 1800.,
            y: 900.,
            width: 720.,
            height: 480.,
        };
        let (_, (x, y, _, _)) =
            choose(Some(&here), &all, Some("main"), (720., 480.), false).unwrap();
        assert_eq!((x, y), (1200., 600.));
    }
}

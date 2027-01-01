//! Sharing your screen (the web's `modals/ScreenSharePicker.tsx` with the
//! desktop app's own capture, as Zrzur Voice does it), laid out as Discord's
//! share window (fixK, Maher 2026-12-19): three tabs across the top
//! (windows, entire screen, devices) over two columns of live previews (one
//! is always chosen, so "Start sharing" works at once); along the bottom
//! the stream mode and its quality in words, SD / HD, Start, and the gear
//! with the stream settings (Gaming or Custom, the computer's sound). HD is
//! what the account allows (Zrzur Plus), never a banner. The capture itself
//! is `zrzur_voice::screen` (WebRTC's capturer: Windows Graphics Capture).
//!
//! "Share audio" (Windows): what the computer plays goes with the share,
//! this app's own sound left out (`zrzur_voice::loopback`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement,
    Styled, StyledImage as _, Window, div, img, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    v_flex,
};
use zrzur_i18n::t;
use zrzur_voice::screen::{Content, Kind, Limit, Source};

use super::{icon, tok, vector_icon};
use crate::state::AppState;
use crate::ui::kit::presence::{self, Curve};
use crate::ui::modals::voice_dialogs::ShareData;
use crate::ui::{arg, tf};
use crate::voice;

/// Share, or stop sharing (the call buttons and the voice card call this)
pub fn toggle(state: &Entity<AppState>, cx: &mut App) {
    if voice::get(cx).is_some_and(|v| v.read(cx).sharing()) {
        voice::stop_share(cx);
        return;
    }
    let state = state.clone();
    // (lane setx) "Ask every time" off (Settings › Screen share): no picker,
    // the main screen at the saved quality and content
    if !crate::ui::modals::voice_dialogs::screen_share_saved().ask {
        share_now(&state, Kind::Screen, None, cx);
        return;
    }
    // (fixW) the list and the previews start now, before the dialog is built
    prewarm();
    cx.defer(move |cx| {
        let Some(window) = cx
            .active_window()
            .or_else(|| crate::redraw::main_handle(cx))
        else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| open(&state, window, cx));
    });
}

/// Share this screen or window at once, at the saved quality and content
/// (no picker): "Ask every time" off, and the game under the overlay
pub fn share_now(state: &Entity<AppState>, kind: Kind, id: Option<u64>, cx: &mut App) {
    let saved = crate::ui::modals::voice_dialogs::screen_share_saved();
    {
        let api = state.read(cx).api.clone();
        let cap = voice::share_cap(cx);
        cx.spawn(async move |cx| {
            // the commentary room's cap comes last
            let limit = voice::share_limit(api).await.capped(cap);
            let offered = limit.offered();
            let quality =
                crate::ui::settings::voice_prefs::resolve_quality(&offered, &saved.quality)
                    .unwrap_or(Limit::BASIC);
            let content = match saved.content {
                crate::ui::modals::voice_dialogs::ScreenShareContent::Detail => Content::Detail,
                crate::ui::modals::voice_dialogs::ScreenShareContent::Motion => Content::Motion,
            };
            let _ = cx.update(|cx| {
                // no picker: the computer's sound as Settings › Voice ›
                // "Share sound" says (off by default, K35)
                let audio = saved.audio && zrzur_voice::loopback::supported();
                voice::start_share_with(kind, id, quality, content, audio, cx);
                // off: offered here, for this share
                if !audio && zrzur_voice::loopback::supported() {
                    // (lane motion) the app's one toast; the action closes it
                    let note =
                        crate::ui::kit::snackbar::SnackbarItem::new(t("Share audio").into_owned())
                            .closeable()
                            .action(t("Turn on").into_owned(), |_, cx| {
                                voice::turn_on_share_audio(cx)
                            });
                    crate::ui::kit::snackbar::Snackbars::show(note, cx);
                }
            });
        })
        .detach();
    }
}

/// Open the picker
pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Entity<Picker> {
    open_with(state, false, window, cx)
}

/// (fixK) The picker, as Discord's "share your screen" window: no title and
/// no close button (Escape or a click outside closes it), the tabs across
/// the top, 960 wide. `preview`: a development look, its Start only closes.
fn open_with(
    state: &Entity<AppState>,
    preview: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Picker> {
    // a Mac asks the person the first time
    zrzur_voice::screen::allowed(true);
    let view = cx.new(|cx| Picker::new(state.clone(), preview, cx));
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    let shown = view.clone();
    let put = move |window: &mut Window, cx: &mut App| {
        window.open_dialog(cx, move |dialog, window, cx| {
            let dialog = dialog
                .entrance(motion_entrance)
                .w(px(crate::ui::screens::dialog_width(WIDTH, window)));
            crate::ui::modals::frame::shell(dialog, cx)
                .close_button(false)
                .child(shown.clone())
        });
    };
    #[cfg(windows)]
    crate::ui::activity::full::then(window, cx, put);
    #[cfg(not(windows))]
    put(window, cx);
    crate::ui::modals::dev_view(cx, &view, Picker::dev);
    // (fixO) the arrows move between the tabs: the picker holds the focus
    let focus = view.read(cx).focus.clone();
    window.defer(cx, move |window, cx| window.focus(&focus, cx));
    view
}

/// The box that streams the activity you are in: its live picture instead of
/// the screens and windows, everything else as for any share
pub fn open_activity(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    #[cfg(windows)]
    if crate::ui::activity::full::here(window) {
        let state = state.clone();
        return crate::ui::activity::full::leave_first(window, cx, move |window, cx| {
            open_activity(&state, window, cx)
        });
    }
    if crate::ui::activity::stream::ready().is_none() {
        return;
    }
    let view = cx.new(|cx| Picker::of_activity(state.clone(), cx));
    let entrance = crate::ui::kit::presence::dialog_entrance(cx);
    let shown = view.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let dialog = dialog
            .entrance(entrance)
            .w(px(crate::ui::screens::dialog_width(ACTIVITY_WIDTH, window)));
        crate::ui::modals::frame::shell(dialog, cx)
            .close_button(false)
            .child(shown.clone())
    });
    crate::ui::modals::dev_view(cx, &view, Picker::dev);
    let to = view.downgrade();
    crate::ui::activity::stream::preview(
        move |picture, cx| {
            to.update(cx, |p, cx| {
                if let Some(new) = picture {
                    if let Some(old) = p.page.as_mut().and_then(|page| page.replace(new)) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                }
            })
            .is_ok()
        },
        cx,
    );
}

/// The person pressed the box's own button. Nothing outside this file can make
/// one, so no page, no restored state and no event of the call starts a stream.
pub struct Pressed(());

/// Development only: the picker with nothing behind its Start button
/// (`voice-picker-preview`); the dialog commands (`dlg tab window|screen|devices`,
/// `dlg settings`, `dlg mode custom|gaming`, `dlg hd on|off`) drive it
pub fn open_preview(state: &Entity<AppState>, cx: &mut App) {
    let state = state.clone();
    cx.defer(move |cx| {
        let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| open_with(&state, true, window, cx));
    });
}

/// Discord's share window: 960 px at 1920 wide
const WIDTH: f32 = 960.;
/// The activity's box holds one picture
const ACTIVITY_WIDTH: f32 = 760.;
/// The previews' place (two columns of 16:9 cards, scrolling)
const GRID_H: f32 = 520.;

/// [`GRID_H`], less in a small window so the buttons under it stay in view
fn grid_h(window: &Window) -> f32 {
    let small = crate::ui::screens::phone();
    GRID_H
        .min(f32::from(window.viewport_size().height) - if small { 290. } else { 220. })
        .max(160.)
}

/// (fixO) The tabs and SD / HD sit in a strip sunk below the dialog; the
/// chosen one is a raised pill (`--z-tab-active-bg` with the tab lift),
/// as Discord's share window shows it. Before, the strip was
/// `--z-bg-input` and the chosen one `--z-nav-selected`: the same colour
/// in the Zrzur theme (both #1D1F31), so nothing showed which was open.
fn strip_bg() -> gpui::Hsla {
    tok::bg_app()
}

/// The raised pill under the chosen one of `count` equal slots; it slides
/// to `slot` (counted from the left: a row mirrors in right-to-left), at
/// once with reduced motion
fn slide_pill(
    id: &'static str,
    slot: usize,
    count: usize,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let at = presence::tween(id, slot as f32, 220, Curve::Standard, window, cx);
    let n = count.max(1) as f32;
    // (fixW) the pill sits inside its slot by [`SLOT_INSET`] on every side,
    // as a hovered slot's box does: two boxes side by side never touch
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(at / n))
        .w(relative(1. / n))
        .p(px(SLOT_INSET))
        .child(
            div()
                .size_full()
                .rounded(px(8.))
                .bg(crate::ui::settings::parts::tab_active_bg())
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., 0.35),
                    offset: gpui::point(px(0.), px(1.)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: false,
                }]),
        )
        .into_any_element()
}

/// (fixW) Each slot of a strip keeps its box (the pill, the hover) this far
/// inside its edges: 4 px between two boxes, and with the strip's own
/// [`SLOT_INSET`] padding, 4 px from the strip's edge as well. Before, the
/// slots had no gap, so the chosen pill and a hovered tab's box touched
/// (Maher, 2026-12-19).
const SLOT_INSET: f32 = 2.;

/// Slot `i` of `count` counted from the left of a row that mirrors in
/// right-to-left
fn slot_from_left(i: usize, count: usize) -> usize {
    if crate::ui::is_rtl() {
        count - 1 - i
    } else {
        i
    }
}

/// (fixW) The screens and windows with their previews and app icons, kept
/// between openings of the picker and filled off the UI thread. Before, the
/// picker showed "Loading…" until every window had been captured one after
/// the other (a capture session each, up to 180 ms of waiting for its first
/// frame), seconds with many windows open, and did it all again each time it
/// opened. Now the list (the system's, milliseconds) comes first, with app
/// icons, and the previews stream in, several at a time.
#[derive(Default)]
struct Cache {
    /// The sources as last listed (without pictures)
    list: Vec<Source>,
    thumbs: HashMap<(Kind, u64), Arc<RenderImage>>,
    /// The app icon of each window (`None`: it has none)
    icons: HashMap<u64, Option<Arc<RenderImage>>>,
    /// Windows that gave no picture (cloaked, closing): not offered
    dead: HashSet<u64>,
    listed: Option<Instant>,
    busy: bool,
    /// Goes up with every change (the picker redraws when it moves)
    version: u64,
}

static CACHE: LazyLock<parking_lot::Mutex<Cache>> = LazyLock::new(Default::default);

/// (fixW) List the sources and take their previews now, on threads of their
/// own, unless that was done a moment ago: called when the share button is
/// pressed or hovered, so the picker opens on a full list
pub fn prewarm() {
    let fresh = CACHE
        .lock()
        .listed
        .is_some_and(|at| at.elapsed() < Duration::from_millis(1500));
    if !fresh {
        start_refresh();
    }
}

fn start_refresh() {
    {
        let mut c = CACHE.lock();
        if c.busy {
            return;
        }
        c.busy = true;
    }
    let _ = std::thread::Builder::new()
        .name("share-sources".into())
        .spawn(refresh);
}

/// One round: the list, the new windows' icons, then the previews, each
/// stored as soon as it is there
fn refresh() {
    let began = Instant::now();
    let list = zrzur_voice::screen::list();
    let listed_ms = began.elapsed().as_millis();
    let known: Vec<u64> = CACHE.lock().icons.keys().copied().collect();
    let icons: Vec<(u64, Option<Arc<RenderImage>>)> = list
        .iter()
        .filter(|s| s.kind == Kind::Window && !known.contains(&s.id))
        .map(|s| {
            (
                s.id,
                window_icon(s.id).and_then(|(w, h, px)| render_image(w, h, px)),
            )
        })
        .collect();
    let keys: Vec<(Kind, u64)> = list.iter().map(|s| (s.kind, s.id)).collect();
    {
        let mut c = CACHE.lock();
        let alive: HashSet<(Kind, u64)> = keys.iter().copied().collect();
        c.thumbs.retain(|k, _| alive.contains(k));
        c.icons.retain(|id, _| alive.contains(&(Kind::Window, *id)));
        c.icons.extend(icons);
        c.dead.retain(|id| alive.contains(&(Kind::Window, *id)));
        c.list = list;
        c.listed = Some(Instant::now());
        c.version += 1;
    }
    let first = parking_lot::Mutex::new(None::<u128>);
    zrzur_voice::screen::thumbnails(&keys, |kind, id, thumb| {
        let image = thumb.and_then(|(w, h, px)| render_image(w, h, px));
        let mut f = first.lock();
        if f.is_none() {
            *f = Some(began.elapsed().as_millis());
        }
        drop(f);
        let mut c = CACHE.lock();
        match image {
            Some(image) => {
                c.dead.remove(&id);
                c.thumbs.insert((kind, id), image);
            }
            // a window that gives no picture can't be shared; one that did
            // before keeps its last picture
            None if kind == Kind::Window && !c.thumbs.contains_key(&(kind, id)) => {
                c.dead.insert(id);
            }
            None => return,
        }
        c.version += 1;
    });
    log::info!(
        "share picker: {} sources listed in {listed_ms} ms, first preview at {} ms, all at {} ms",
        keys.len(),
        first.lock().unwrap_or(0),
        began.elapsed().as_millis()
    );
    let mut c = CACHE.lock();
    c.busy = false;
    c.version += 1;
}

/// B, G, R, A pixels as an image GPUI can draw
fn render_image(w: u32, h: u32, px: Vec<u8>) -> Option<Arc<RenderImage>> {
    image::RgbaImage::from_raw(w, h, px)
        .map(|b| Arc::new(RenderImage::new(vec![image::Frame::new(b)])))
}

/// What the picker shows now: the listed sources with what is known of
/// them, the windows that gave no picture left out
fn snapshot() -> Option<(u64, Vec<Shown>)> {
    let c = CACHE.lock();
    c.listed?;
    let shown = c
        .list
        .iter()
        .filter(|s| !(s.kind == Kind::Window && c.dead.contains(&s.id)))
        .map(|s| Shown {
            source: s.clone(),
            thumb: c.thumbs.get(&(s.kind, s.id)).cloned(),
            icon: if s.kind == Kind::Window {
                c.icons.get(&s.id).cloned().flatten()
            } else {
                None
            },
        })
        .collect();
    Some((c.version, shown))
}

/// (fixW, gap 1a) A window's app icon, 32 px, B, G, R, A: the icon the
/// window shows in its title bar (its class's when it sets none)
#[cfg(windows)]
fn window_icon(id: u64) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DI_NORMAL, DrawIconEx, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, HICON, SMTO_ABORTIFHUNG,
        SendMessageTimeoutW, WM_GETICON,
    };
    const SIZE: i32 = 32;
    let hwnd = HWND(id as usize as *mut _);
    // ICON_BIG (1), then ICON_SMALL2 (2), then the class's; a hung window
    // is not waited for
    let ask = |kind: usize| -> usize {
        let mut out = 0usize;
        let ok = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                30,
                Some(&mut out),
            )
        };
        if ok.0 == 0 { 0 } else { out }
    };
    let handle = [
        ask(1),
        ask(2),
        unsafe { GetClassLongPtrW(hwnd, GCLP_HICON) },
        unsafe { GetClassLongPtrW(hwnd, GCLP_HICONSM) },
    ]
    .into_iter()
    .find(|h| *h != 0)?;
    let icon = HICON(handle as *mut _);
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            // negative: top-down rows
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap.into());
        let drawn = DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, None, DI_NORMAL).is_ok();
        let n = (SIZE * SIZE * 4) as usize;
        let mut px = if drawn && !bits.is_null() {
            std::slice::from_raw_parts(bits as *const u8, n).to_vec()
        } else {
            Vec::new()
        };
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        if px.len() != n {
            return None;
        }
        // an old icon without an alpha channel: what was drawn is opaque
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            for p in px.chunks_exact_mut(4) {
                if p[0] != 0 || p[1] != 0 || p[2] != 0 {
                    p[3] = 255;
                }
            }
        }
        Some((SIZE as u32, SIZE as u32, px))
    }
}

#[cfg(not(windows))]
fn window_icon(_: u64) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// The picker's tabs (Discord: Applications, Entire Screen, Devices)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Windows,
    Screens,
    Devices,
}

impl Tab {
    fn kind(self) -> Option<Kind> {
        match self {
            Tab::Windows => Some(Kind::Window),
            Tab::Screens => Some(Kind::Screen),
            Tab::Devices => None,
        }
    }
}

struct Shown {
    source: Source,
    thumb: Option<Arc<RenderImage>>,
    /// (fixW) the window's app icon
    icon: Option<Arc<RenderImage>>,
}

pub struct Picker {
    sources: Option<Vec<Shown>>,
    chosen: Option<(Kind, u64)>,
    tab: Tab,
    qualities: Vec<Limit>,
    quality: usize,
    content: Content,
    /// How much of the connection it takes (Custom)
    data: ShareData,
    /// "Share audio" (Windows: the computer's sound, this app left out)
    audio: bool,
    started: bool,
    /// (fixK) Stream mode: "Gaming" (smooth motion, SD or HD) or "Custom"
    /// (any quality the account allows, and what the picture is tuned for)
    custom: bool,
    /// (fixK) the stream settings card above the gear
    settings_open: bool,
    settings_closed_at: Option<std::time::Instant>,
    /// The tab was chosen by hand (the first list does not move it)
    tab_set: bool,
    preview: bool,
    /// The activity you are in instead of the screens: its last picture
    page: Option<Option<Arc<RenderImage>>>,
    app: Entity<AppState>,
    /// (fixO) the picker takes the keys: the arrows move between the tabs
    focus: gpui::FocusHandle,
    /// (fixW) the cache's version shown now
    seen: Option<u64>,
    /// (fixW) when the picker opened (the log says how long the list took)
    opened: Instant,
}

impl Picker {
    fn new(state: Entity<AppState>, preview: bool, cx: &mut Context<Self>) -> Self {
        // (fixW) the screens and windows: what is known of them at once
        // (kept from the last opening or the button's hover), then the
        // cache's news as they come (the list in milliseconds, each preview
        // as soon as it is taken); listed and pictured again every 3 s while
        // the picker is open, so the previews stay live and new windows appear
        cx.spawn(async move |this, cx| {
            let mut last: Option<Instant> = None;
            loop {
                if last.is_none_or(|at| at.elapsed() >= Duration::from_secs(3)) {
                    last = Some(Instant::now());
                    start_refresh();
                }
                let alive = this.update(cx, |p, cx| p.catch_up(cx));
                if alive.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
            }
        })
        .detach();
        let mut picker = Self::base(state, preview, cx);
        // (fixW) a list kept from before shows in the first frame
        picker.catch_up(cx);
        picker
    }

    fn of_activity(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        // its own sound belongs to it (never the call's)
        Self {
            page: Some(None),
            audio: zrzur_voice::loopback::supported(),
            ..Self::base(state, false, cx)
        }
    }

    fn base(state: Entity<AppState>, preview: bool, cx: &mut Context<Self>) -> Self {
        // the qualities your account allows
        let api = state.read(cx).api.clone();
        let cap = voice::share_cap(cx);
        cx.spawn(async move |this, cx| {
            // the commentary room's cap comes last
            let limit = voice::share_limit(api).await.capped(cap);
            let _ = this.update(cx, |p, cx| {
                // (0058 B6) every size and frame rate allowed, chosen apart
                p.qualities = limit.combos();
                // `offeredQuality`: the saved one when offered, else the
                // nearest one below it (720p 30 when nothing was saved)
                let saved = crate::ui::modals::voice_dialogs::screen_share_saved().quality;
                let rank = |q: &Limit| (q.height, q.fps);
                let wanted = p.qualities.iter().position(|q| q.name() == saved);
                let below = || {
                    let target = saved
                        .trim_end_matches(char::is_numeric)
                        .trim_end_matches('p')
                        .parse::<u32>()
                        .ok();
                    let fps = saved.rsplit('p').next().and_then(|f| f.parse::<u32>().ok());
                    match (target, fps) {
                        (Some(h), Some(f)) => p.qualities.iter().position(|q| rank(q) <= (h, f)),
                        _ => None,
                    }
                };
                p.quality = wanted
                    .or_else(below)
                    .unwrap_or(p.qualities.len().saturating_sub(1));
                // Gaming keeps to its two steps (SD 720p 30, HD 1080p 60)
                if !p.custom {
                    p.set_hd(p.is_hd());
                }
                cx.notify();
            });
        })
        .detach();
        // the previews leave the GPU with the dialog
        // (the pictures stay in the cache, for the next opening)
        cx.on_release(|p: &mut Self, cx| {
            for s in p.sources.take().unwrap_or_default() {
                for image in [s.thumb, s.icon].into_iter().flatten() {
                    cx.drop_image(image, None);
                }
            }
            if let Some(image) = p.page.take().flatten() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let saved = crate::ui::modals::voice_dialogs::screen_share_saved();
        let content = match saved.content {
            crate::ui::modals::voice_dialogs::ScreenShareContent::Detail => Content::Detail,
            crate::ui::modals::voice_dialogs::ScreenShareContent::Motion => Content::Motion,
        };
        Self {
            sources: None,
            chosen: None,
            tab: Tab::Windows,
            qualities: vec![Limit::BASIC],
            quality: 0,
            // "Gaming" is smooth motion; a share tuned for text was "Custom"
            // and so was a quality that is neither of its two steps
            custom: content == Content::Detail
                || !matches!(saved.quality.as_str(), "720p30" | "1080p60"),
            data: saved.data,
            content,
            // "Share audio" starts at Settings › Voice › "Share sound" (off by
            // default, K35) and can be changed here for this share
            audio: saved.audio,
            started: false,
            settings_open: false,
            settings_closed_at: None,
            tab_set: false,
            preview,
            page: None,
            app: state,
            focus: cx.focus_handle(),
            seen: None,
            opened: Instant::now(),
        }
    }

    /// (fixW) Take the cache's news: the sources and their pictures. The
    /// first list picks the tab and a source; a closed window's choice
    /// moves to the first of the tab.
    fn catch_up(&mut self, cx: &mut Context<Self>) {
        if self.seen.is_some_and(|v| CACHE.lock().version == v) {
            return;
        }
        let Some((version, shown)) = snapshot() else {
            return;
        };
        self.seen = Some(version);
        let first = self.sources.is_none();
        if first {
            log::info!(
                "share picker: list shown {} ms after opening ({} sources)",
                self.opened.elapsed().as_millis(),
                shown.len()
            );
        }
        let kept = self.chosen.filter(|(k, id)| {
            shown
                .iter()
                .any(|s| s.source.kind == *k && s.source.id == *id)
        });
        if first {
            // Discord opens on the windows ("Applications"); none: the screens
            if !self.tab_set {
                self.tab = if shown.iter().any(|s| s.source.kind == Kind::Window) {
                    Tab::Windows
                } else {
                    Tab::Screens
                };
            }
            let kind = self.tab.kind().unwrap_or(Kind::Screen);
            self.chosen = shown
                .iter()
                .find(|s| s.source.kind == kind)
                .or(shown.first())
                .map(|s| (s.source.kind, s.source.id));
        } else if kept.is_none() {
            let kind = self.tab.kind().unwrap_or(Kind::Screen);
            self.chosen = shown
                .iter()
                .find(|s| s.source.kind == kind)
                .or(shown.first())
                .map(|s| (s.source.kind, s.source.id));
        }
        // the pictures no longer shown leave the GPU (they stay in the cache)
        let now: HashSet<gpui::ImageId> = shown
            .iter()
            .flat_map(|s| [s.thumb.as_ref(), s.icon.as_ref()])
            .flatten()
            .map(|i| i.id)
            .collect();
        for old in self.sources.replace(shown).unwrap_or_default() {
            for image in [old.thumb, old.icon].into_iter().flatten() {
                if !now.contains(&image.id) {
                    cx.drop_image(image, None);
                }
            }
        }
        cx.notify();
    }

    /// Development commands: `tab window|screen|devices`, `pick <n>`,
    /// `start`, `audio on|off`, `quality <720p30>`, `settings [off]`,
    /// `mode custom|gaming`, `hd on|off`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "tab" => self.open_tab(match arg {
                "window" => Tab::Windows,
                "devices" => Tab::Devices,
                _ => Tab::Screens,
            }),
            "pick" => {
                let n: usize = arg.parse().unwrap_or(0);
                if let Some(kind) = self.tab.kind()
                    && let Some(s) = self.list(kind).get(n)
                {
                    self.chosen = Some((kind, s.source.id));
                }
            }
            "start" => self.start(window, cx),
            "audio" => self.audio = arg != "off",
            "quality" => {
                if let Some(i) = self.qualities.iter().position(|q| q.name() == arg) {
                    self.quality = i;
                }
            }
            "settings" => self.settings_open = arg != "off",
            "mode" => self.set_custom(arg == "custom"),
            "hd" => self.set_hd(arg != "off"),
            _ => {}
        }
        cx.notify();
    }

    fn list(&self, kind: Kind) -> Vec<&Shown> {
        self.sources
            .iter()
            .flatten()
            .filter(|s| s.source.kind == kind)
            .collect()
    }

    /// (fixO) Left / right: the tab beside the open one, as the strip shows
    /// them (mirrored in right-to-left)
    fn on_key(&mut self, ev: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.page.is_some() {
            return;
        }
        const ORDER: [Tab; 3] = [Tab::Windows, Tab::Screens, Tab::Devices];
        let at = ORDER.iter().position(|t| *t == self.tab).unwrap_or(0);
        let rtl = crate::ui::is_rtl();
        let next = match ev.keystroke.key.as_str() {
            "right" if !rtl => at.checked_add(1),
            "left" if rtl => at.checked_add(1),
            "left" => at.checked_sub(1),
            "right" => at.checked_sub(1),
            _ => return,
        };
        if let Some(tab) = next.and_then(|i| ORDER.get(i)) {
            self.open_tab(*tab);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.tab_set = true;
        // a choice is always visible: the first one of the tab
        let Some(kind) = tab.kind() else { return };
        let first = self.list(kind).first().map(|s| s.source.id);
        if self.chosen.is_none_or(|(k, _)| k != kind)
            && let Some(id) = first
        {
            self.chosen = Some((kind, id));
        }
    }

    fn limit(&self) -> Limit {
        self.qualities
            .get(self.quality)
            .copied()
            .unwrap_or(Limit::BASIC)
    }

    /// (0058 B6) A size or a frame rate picked: the other one stays when the
    /// pair is allowed, else the nearest allowed below it (else the lowest)
    fn pick(&mut self, height: Option<u32>, fps: Option<u32>) {
        let now = self.limit();
        let (h, f) = (height.unwrap_or(now.height), fps.unwrap_or(now.fps));
        let at = self
            .qualities
            .iter()
            .position(|q| q.height == h && q.fps == f)
            .or_else(|| {
                self.qualities
                    .iter()
                    .position(|q| q.height == h && q.fps <= f)
            })
            .or_else(|| self.qualities.iter().rposition(|q| q.height == h));
        if let Some(i) = at {
            self.quality = i;
        }
    }

    /// The chosen window's app is heard alone
    fn one_app(&self) -> bool {
        matches!(self.chosen, Some((Kind::Window, id)) if matches!(zrzur_voice::loopback::of_window(id), zrzur_voice::loopback::Hear::Only(_)))
    }

    fn is_hd(&self) -> bool {
        self.limit().height >= 1080
    }

    /// The HD step: 1080p at 60 when offered, else the first 1080p
    fn hd_index(&self) -> Option<usize> {
        self.qualities
            .iter()
            .position(|q| q.height == 1080 && q.fps == 60)
            .or_else(|| self.qualities.iter().position(|q| q.height == 1080))
    }

    fn sd_index(&self) -> Option<usize> {
        self.qualities
            .iter()
            .position(|q| *q == Limit::BASIC)
            .or_else(|| self.qualities.iter().position(|q| q.height <= 720))
    }

    fn set_hd(&mut self, hd: bool) {
        let i = if hd { self.hd_index() } else { self.sd_index() };
        if let Some(i) = i {
            self.quality = i;
        }
    }

    fn set_custom(&mut self, custom: bool) {
        self.custom = custom;
        if !custom {
            // Gaming: smooth motion, at the SD or HD step
            self.content = Content::Motion;
            self.set_hd(self.is_hd());
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.chosen;
        if self.started || self.page.is_none() && (chosen.is_none() || self.tab == Tab::Devices) {
            return;
        }
        if self.preview {
            window.close_dialog(cx);
            return;
        }
        self.started = true;
        let limit = self.limit();
        // the choice is kept for the next share (and Settings › Voice)
        let mut saved = crate::ui::modals::voice_dialogs::screen_share_saved();
        saved.quality = limit.name();
        saved.data = if self.custom {
            self.data
        } else {
            ShareData::Automatic
        };
        saved.content = match self.content {
            Content::Detail => crate::ui::modals::voice_dialogs::ScreenShareContent::Detail,
            Content::Motion => crate::ui::modals::voice_dialogs::ScreenShareContent::Motion,
        };
        crate::ui::modals::voice_dialogs::save_screen_share(&saved);
        if self.page.is_some() {
            crate::ui::activity::stream::start(Pressed(()), limit, self.content, self.audio, cx);
        } else if let Some((kind, id)) = chosen {
            voice::start_share_with(kind, Some(id), limit, self.content, self.audio, cx);
        }
        window.close_dialog(cx);
    }

    fn label(&self, s: &Source) -> String {
        match s.kind {
            Kind::Screen => {
                let screens = self.list(Kind::Screen);
                let n = screens
                    .iter()
                    .position(|x| x.source.id == s.id)
                    .unwrap_or(0)
                    + 1;
                // Discord: "Screen 1" even when there is one
                tf("Screen {0}", &[arg(n.to_string())])
            }
            Kind::Window if s.title.trim().is_empty() => t("Untitled window").into_owned(),
            Kind::Window => s.title.clone(),
        }
    }

    /// One window or screen: its live picture (16:9), and its name under it
    fn card(&self, s: &Shown, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.chosen == Some((s.source.kind, s.source.id));
        let glyph = if s.source.kind == Kind::Screen {
            "monitor"
        } else {
            "app-window"
        };
        let key = (s.source.kind, s.source.id);
        // (fixO) hover: the picture lifts 2 px and its border comes up
        // (150 ms ease; still with reduced motion)
        let (lift, sensor) = presence::hover(
            SharedString::from(format!("share-card-hover:{}", s.source.id)),
            150,
            Curve::Ease,
            window,
            cx,
        );
        let border = if chosen {
            tok::accent()
        } else {
            presence::lerp_color(gpui::transparent_black(), tok::border_strong(), lift)
        };
        let preview = div()
            .relative()
            .top(px(-2. * lift))
            .w_full()
            .aspect_ratio(16. / 9.)
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(10.))
            .bg(tok::bg_app())
            .border_2()
            // the chosen one shows by its accent border only: no check
            // circle (Maher's rule, docs/design/README.md)
            .border_color(border)
            .when(lift > 0.01, |d| d.shadow_md())
            .child(match (&s.thumb, &s.icon) {
                // the picture's corners follow the border's inner edge
                (Some(t), _) => img(t.clone())
                    .size_full()
                    .rounded(px(8.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                // (fixW) until the picture comes: the app's icon
                (None, Some(i)) => img(i.clone())
                    .size(px(40.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                (None, None) => vector_icon(glyph, 32., tok::fg_muted()).into_any_element(),
            });
        let fg = if chosen || lift > 0.5 {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        };
        v_flex()
            .id(SharedString::from(format!("share-source:{}", s.source.id)))
            .relative()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .cursor_pointer()
            .text_color(fg)
            .child(preview)
            .child(
                crate::ui::kit::hrow()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(20.))
                    // the same window / monitor icon as the tabs, centred on the name's line
                    // (fixW) a window's own app icon when it has one
                    .child(
                        div()
                            .flex_none()
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(match &s.icon {
                                Some(i) => img(i.clone())
                                    .size(px(18.))
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element(),
                                None => vector_icon(glyph, 16., fg).into_any_element(),
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(crate::ui::dir_text::auto_one(&self.label(&s.source))),
                    ),
            )
            .child(sensor)
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, window, cx| {
                p.chosen = Some(key);
                if ev.click_count() >= 2 {
                    p.start(window, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The empty place of a tab: an icon, a line in bold and one under it
    fn empty(high: f32, glyph: &'static str, title: String, body: String) -> AnyElement {
        v_flex()
            .h(px(high))
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .child(div().mb(px(8.)).child(icon(glyph, 32., tok::fg_muted())))
            .child(
                div()
                    .text_center()
                    .text_size(px(18.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(520.))
                    .text_center()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(crate::ui::dir_text::says(body)),
            )
            .into_any_element()
    }

    /// The tabs across the top: a sunk strip, the open tab on a raised pill
    /// that slides between them (fixO)
    fn tabs(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let small = crate::ui::screens::phone();
        let screens = if small {
            t("Screens")
        } else {
            t("Entire screen")
        };
        let tabs = [
            (Tab::Windows, t("Windows"), "app-window"),
            (Tab::Screens, screens, "monitor"),
            (Tab::Devices, t("Devices"), "video-camera"),
        ];
        let open = tabs
            .iter()
            .position(|(tab, _, _)| *tab == self.tab)
            .unwrap_or(0);
        let pill = slide_pill(
            "share-tab-pill",
            slot_from_left(open, tabs.len()),
            tabs.len(),
            window,
            cx,
        );
        // the slots with no gap, so the pill's thirds match them exactly;
        // (fixW) each slot's box (pill or hover) sits [`SLOT_INSET`] inside it
        let mut row = crate::ui::kit::hrow().relative().w_full().child(pill);
        for (tab, name, glyph) in tabs {
            let selected = self.tab == tab;
            let fg = if selected {
                tok::fg_primary()
            } else {
                tok::fg_secondary()
            };
            let group = SharedString::from(format!("share-tab:{tab:?}"));
            row = row.child(
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .flex_1()
                    .min_w_0()
                    .p(px(SLOT_INSET))
                    .when(!selected, |d| d.cursor_pointer())
                    .child(
                        crate::ui::kit::hrow()
                            .h(px(32.))
                            .px(px(if small { 4. } else { 12. }))
                            .justify_center()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(8.))
                            .text_size(px(if small { 13. } else { 14. }))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .when(!selected, |d| {
                                d.group_hover(group.clone(), |d| {
                                    d.bg(tok::nav_hover()).text_color(tok::fg_primary())
                                })
                            })
                            // the outline set's icon, as the call bar's: 18 px on the
                            // label's 20 px line, centred with it (a small window
                            // has room for the names only)
                            .when(!small, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .size(px(20.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(vector_icon(glyph, 18., fg).when(!selected, |d| {
                                            d.group_hover(group.clone(), |d| {
                                                d.text_color(tok::fg_primary())
                                            })
                                        })),
                                )
                            })
                            .child(div().min_w_0().truncate().child(name.into_owned())),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.open_tab(tab);
                        cx.notify();
                    })),
            );
        }
        div()
            .w_full()
            .p(px(4. - SLOT_INSET))
            .rounded(px(12.))
            .bg(strip_bg())
            .child(row)
            .into_any_element()
    }

    /// The previews of the open tab, two to a row
    fn body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let high = grid_h(window);
        let Some(kind) = self.tab.kind() else {
            // Devices: Zrzur streams screens and windows; a camera goes in
            // the call by its own button
            return Self::empty(
                high,
                "video-camera",
                t("No capture devices to stream").into_owned(),
                t("To show your camera, use the camera button in the call.").into_owned(),
            );
        };
        if self.sources.is_none() {
            // (fixW) the list comes within milliseconds: an empty place,
            // not a "Loading…" that flashes
            return div().h(px(high)).into_any_element();
        }
        let shown = self.list(kind);
        if shown.is_empty() && !zrzur_voice::screen::allowed(false) {
            return Self::empty(
                high, "monitor",
                t("Zrzur may not see the screen yet").into_owned(),
                t("Allow Zrzur under System Settings, Privacy & Security, Screen Recording. Then start Zrzur again.").into_owned(),
            );
        }
        if shown.is_empty() {
            return if kind == Kind::Screen {
                Self::empty(
                    high,
                    "monitor",
                    t("No screen can be shared right now.").into_owned(),
                    String::new(),
                )
            } else {
                Self::empty(high, "app-window", t("No open window can be shared right now. Open the app you want to show, then try again.").into_owned(), String::new())
            };
        }
        let ids: Vec<(Kind, u64)> = shown.iter().map(|s| (s.source.kind, s.source.id)).collect();
        // (fixO) room above the first row for the hover lift
        let mut grid = v_flex()
            .id("share-grid")
            .h(px(high))
            .pt(px(4.))
            .gap(px(20.))
            .overflow_y_scroll();
        for row in ids.chunks(2) {
            let mut r = crate::ui::kit::hrow().gap(px(16.)).items_start();
            for key in row {
                if let Some(s) = self
                    .sources
                    .iter()
                    .flatten()
                    .find(|s| (s.source.kind, s.source.id) == *key)
                {
                    r = r.child(self.card(s, window, cx));
                }
            }
            if row.len() < 2 {
                r = r.child(div().flex_1());
            }
            grid = grid.child(r);
        }
        if kind == Kind::Window {
            grid = grid.child(
                div()
                    .pb(px(4.))
                    .text_color(tok::fg_muted())
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .child(crate::ui::dir_text::says(t(
                        "A minimised window is not listed. Open it first.",
                    ))),
            );
        }
        grid.into_any_element()
    }

    /// "720p · 30fps" and what the mode means, as the footer says it
    fn details(&self) -> Vec<String> {
        let q = self.limit();
        let what = if self.custom {
            match self.content {
                Content::Detail => t("Text and slides"),
                Content::Motion => t("Video and games"),
            }
        } else {
            t("Smoother video")
        };
        let mut parts = vec![
            what.into_owned(),
            format!("{}p", q.height),
            format!("{}fps", q.fps),
        ];
        if self.audio && zrzur_voice::loopback::supported() {
            parts.push(t("Share audio").into_owned());
        }
        parts
    }

    /// Parts of a line side by side with a dot between, each its own text
    /// (Arabic words and "720p" in one text came out of order)
    fn parts_row(parts: Vec<String>) -> AnyElement {
        let mut row = crate::ui::kit::hrow()
            .min_w_0()
            .flex_wrap()
            .gap_x(px(6.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_muted());
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                row = row.child(div().flex_none().child("·"));
            }
            row = row.child(div().flex_none().whitespace_nowrap().child(part));
        }
        row.into_any_element()
    }

    /// SD and HD side by side; HD off when the account (or the room) does
    /// not allow 1080p, with the reason on hover
    fn sd_hd(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let hd_ok = self.hd_index().is_some();
        let hd = self.is_hd();
        let why = if voice::share_cap(cx) == Some(720) {
            t("This room allows up to 720p.")
        } else {
            t("HD streaming comes with Zrzur Plus.")
        }
        .into_owned();
        // (fixO) the tabs' look: a sunk strip, the chosen one on the sliding pill
        let pill = slide_pill(
            "share-sd-hd-pill",
            slot_from_left(usize::from(hd), 2),
            2,
            window,
            cx,
        );
        let mut row = crate::ui::kit::hrow().relative().child(pill);
        for (on, name) in [(false, "SD"), (true, "HD")] {
            let selected = hd == on;
            let disabled = on && !hd_ok;
            // (fixW) the box sits [`SLOT_INSET`] inside its slot, as the tabs'
            let group = SharedString::from(format!("share-sd-hd:{name}"));
            let item = div()
                .id(group.clone())
                .group(group.clone())
                .p(px(SLOT_INSET))
                .when(disabled, |d| d.cursor_not_allowed())
                .when(!disabled && !selected, |d| d.cursor_pointer())
                .child(
                    div()
                        .h(px(32.))
                        .w(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected {
                            tok::fg_primary()
                        } else {
                            tok::fg_secondary()
                        })
                        .line_height(px(20.))
                        .when(disabled, |d| d.opacity(0.45))
                        .when(!disabled && !selected, |d| {
                            d.group_hover(group.clone(), |d| {
                                d.bg(tok::nav_hover()).text_color(tok::fg_primary())
                            })
                        })
                        .child(name),
                )
                .when(disabled, |d| {
                    d.tooltip(crate::ui::kit::tooltip::tooltip(why.clone()))
                })
                .on_click(cx.listener(move |p, _, _, cx| {
                    if !disabled {
                        p.set_hd(on);
                        cx.notify();
                    }
                }));
            row = row.child(item);
        }
        div()
            .flex_none()
            .p(px(4. - SLOT_INSET))
            .rounded(px(12.))
            .bg(strip_bg())
            .child(row)
            .into_any_element()
    }

    /// A row of the settings card: a radio dot at the end
    fn mode_row(
        &self,
        id: &'static str,
        title: String,
        sub: AnyElement,
        checked: bool,
        custom: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rtl = crate::ui::is_rtl();
        crate::ui::kit::hrow()
            .id(id)
            .gap(px(12.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(rtl, |d| d.items_end())
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(title),
                    )
                    .child(sub),
            )
            .child(crate::ui::kit::radio::radio_dot(checked, cx).size(px(20.)))
            .on_click(cx.listener(move |p, _, _, cx| {
                p.set_custom(custom);
                cx.notify();
            }))
            .into_any_element()
    }

    /// A small choice inside the card (quality, what the picture is for)
    fn chip(id: SharedString, selected: bool, label: String) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .px(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(if selected {
                tok::accent()
            } else {
                tok::border_subtle()
            })
            .bg(if selected {
                tok::nav_selected()
            } else {
                tok::bg_input()
            })
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if selected {
                tok::fg_primary()
            } else {
                tok::fg_secondary()
            })
            .cursor_pointer()
            .hover(|d| d.text_color(tok::fg_primary()))
            .child(div().truncate().child(label))
    }

    /// The stream settings card above the gear (Discord's: Stream mode,
    /// Gaming or Custom; the stream's sound; and for Custom, the quality
    /// and what the picture is tuned for)
    fn settings_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let rtl = crate::ui::is_rtl();
        let section = |s: String| {
            div()
                .when(rtl, |d| d.text_right())
                .px(px(10.))
                .pt(px(8.))
                .pb(px(4.))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .child(s)
        };
        let gaming_sub = {
            let steps = match self.hd_index().map(|i| self.qualities[i]) {
                Some(h) => format!("720p 30fps / {}p {}fps", h.height, h.fps),
                None => "720p 30fps".to_owned(),
            };
            Self::parts_row(vec![t("Smoother video").into_owned(), steps])
        };
        let custom_sub = div()
            .when(rtl, |d| d.text_right())
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_muted())
            .child(crate::ui::dir_text::says(t(
                "Choose the quality and what the picture is for.",
            )))
            .into_any_element();
        let mut card = v_flex()
            .id("share-settings")
            .w(px(crate::ui::screens::width().max(300.).min(384.) - 64.))
            .p(px(6.))
            .rounded(px(crate::ui::kit::shape::menu()))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(tok::bg_popover())
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|p, _, _, cx| {
                if p.settings_open {
                    p.settings_open = false;
                    p.settings_closed_at = Some(std::time::Instant::now());
                    cx.notify();
                }
            }))
            .child(section(t("Stream mode").into_owned()))
            .child(self.mode_row(
                "share-mode-gaming",
                t("Gaming").into_owned(),
                gaming_sub,
                !self.custom,
                false,
                cx,
            ))
            .child(self.mode_row(
                "share-mode-custom",
                t("Custom").into_owned(),
                custom_sub,
                self.custom,
                true,
                cx,
            ));
        if self.custom {
            // (0058 B6) the size and the frame rate apart, as Discord's two rows
            let now = self.limit();
            let mut heights: Vec<u32> = self.qualities.iter().map(|q| q.height).collect();
            heights.dedup();
            heights.sort_unstable();
            let mut rates: Vec<u32> = self
                .qualities
                .iter()
                .filter(|q| q.height == now.height)
                .map(|q| q.fps)
                .collect();
            rates.sort_unstable();
            rates.dedup();
            let mut sizes = crate::ui::kit::hrow().gap(px(6.)).px(px(10.)).pb(px(4.));
            for h in heights {
                sizes = sizes.child(
                    Self::chip(
                        SharedString::from(format!("share-res:{h}")),
                        now.height == h,
                        format!("{h}p"),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.pick(Some(h), None);
                        cx.notify();
                    })),
                );
            }
            let mut quality = crate::ui::kit::hrow().gap(px(6.)).px(px(10.)).pb(px(4.));
            for f in rates {
                quality = quality.child(
                    Self::chip(
                        SharedString::from(format!("share-fps:{f}")),
                        now.fps == f,
                        f.to_string(),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.pick(None, Some(f));
                        cx.notify();
                    })),
                );
            }
            let mut contents = crate::ui::kit::hrow().gap(px(6.)).px(px(10.)).pb(px(6.));
            for (value, name) in [
                (Content::Detail, t("Text and slides")),
                (Content::Motion, t("Video and games")),
            ] {
                contents = contents.child(
                    Self::chip(
                        SharedString::from(format!("share-c:{value:?}")),
                        self.content == value,
                        name.into_owned(),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.content = value;
                        cx.notify();
                    })),
                );
            }
            let mut data = crate::ui::kit::hrow().gap(px(6.)).px(px(10.)).pb(px(6.));
            for (value, name) in [
                (ShareData::Less, t("Less data")),
                (ShareData::Automatic, t("Automatic")),
                (ShareData::More, t("More data")),
            ] {
                data = data.child(
                    Self::chip(
                        SharedString::from(format!("share-d:{value:?}")),
                        self.data == value,
                        name.into_owned(),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.data = value;
                        cx.notify();
                    })),
                );
            }
            card = card
                .child(section(t("Resolution").into_owned()))
                .child(sizes)
                .child(section(t("Frame rate").into_owned()))
                .child(quality)
                .when(now.fps == zrzur_voice::screen::FILM, |d| {
                    d.child(
                        div()
                            .when(rtl, |d| d.text_right())
                            .px(px(10.))
                            .pb(px(4.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(tok::fg_muted())
                            .child(crate::ui::dir_text::says(t(
                                "For films: fewer pictures a second, each one sharper.",
                            ))),
                    )
                })
                .child(section(t("Optimise for").into_owned()))
                .child(contents)
                .child(section(t("Internet use").into_owned()))
                .child(data);
        }
        // the sound of the computer (Windows only: the system's loopback)
        if zrzur_voice::loopback::supported() {
            let me = cx.entity().downgrade();
            let p = crate::ui::colors(cx);
            card = card.child(div().my(px(6.)).mx(px(4.)).h(px(1.)).bg(tok::border_subtle())).child(
                crate::ui::kit::hrow()
                    .gap(px(12.))
                    .px(px(10.))
                    .py(px(6.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .when(rtl, |d| d.items_end())
                            .child(div().text_color(tok::fg_primary()).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).line_height(px(20.)).child(t("Share audio").into_owned()))
                            .child(div().text_color(tok::fg_muted()).text_size(px(12.)).line_height(px(16.)).child(crate::ui::dir_text::says(if self.page.is_some() { t("Others hear the activity, not the call.") } else if self.one_app() { t("Others hear only this app, nothing else from your computer.") } else { t("Others hear what plays on your computer.") }))),
                    )
                    .child(crate::ui::settings::parts::toggle(&p, "share-audio", self.audio, move |on, _, cx| {
                        let _ = me.update(cx, |picker, cx| {
                            picker.audio = on;
                            cx.notify();
                        });
                    })),
            );
        }
        card.into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // the activity it would stream is over: the box goes too
        if self.page.is_some() && !self.started && crate::ui::activity::stream::ready().is_none() {
            self.started = true;
            window.defer(cx, |window, cx| window.close_dialog(cx));
        }
        let rtl = crate::ui::is_rtl();
        let can_start = self.page.is_some() && !self.started
            || self.chosen.is_some() && !self.started && self.tab != Tab::Devices;
        let open = self.settings_open;
        let gear = div()
            .id("share-settings-open")
            .relative()
            .flex_none()
            .size(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            // (fixO) a raised button beside the strips: lighter on hover and while its card is open
            .bg(if open {
                crate::ui::settings::parts::tab_active_bg()
            } else {
                tok::bg_input()
            })
            .cursor_pointer()
            .hover(|d| d.bg(crate::ui::settings::parts::tab_active_bg()))
            // (lane fixQ) the settings gear turns on hover, as every gear does
            .child(crate::ui::kit::alive::gear(
                "share-settings-open",
                20.,
                tok::fg_primary(),
                tok::fg_primary(),
            ))
            .child(crate::ui::kit::alive::sensor("share-settings-open"))
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Stream settings").into_owned(),
            ))
            .on_click(cx.listener(|p, _, _, cx| {
                // the click that closed the card (outside it, on the gear) does not open it again
                let just_closed = p
                    .settings_closed_at
                    .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(250));
                p.settings_open = !p.settings_open && !just_closed;
                cx.notify();
            }));
        // the card's lower corner 8 px above the gear's upper one, inside
        // the dialog (drawn after the previews, so on top); beside the gear,
        // not in it, so its clicks are its own
        let gear = div().relative().flex_none().child(gear).when(open, |d| {
            let at = div().absolute().bottom(px(48.));
            let at = if rtl { at.left_0() } else { at.right_0() };
            d.child(at.child(self.settings_card(cx)))
        });
        // a small window (Zrzur Voice): the text and its gear in one line, the
        // quality and Start under it, and a button to leave beside the tabs
        let small = crate::ui::screens::phone();
        let mine = self
            .page
            .as_ref()
            .and_then(|_| crate::ui::activity::shown::mine(&self.app, 40., cx));
        let (face, title) = match mine {
            Some((face, name)) => (Some(face), name),
            None => (
                None,
                if self.custom {
                    t("Custom")
                } else {
                    t("Gaming")
                }
                .into_owned(),
            ),
        };
        let about = v_flex()
            .flex_1()
            .min_w_0()
            .when(rtl, |d| d.items_end())
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .child(crate::ui::dir_text::name_one(title)),
                    ),
            )
            .child(Self::parts_row(self.details()));
        let about = crate::ui::kit::hrow()
            .flex_1()
            .min_w_0()
            .gap(px(12.))
            .children(face)
            .child(about);
        let start = Button::new("share-start")
            .primary()
            .h(px(40.))
            .px(px(20.))
            .when(small, |b| b.flex_1())
            .label(
                if self.page.is_some() {
                    zrzur_i18n::t_ctx("activity", "Stream")
                } else {
                    t("Start sharing")
                }
                .into_owned(),
            )
            .disabled(!can_start)
            .on_click(cx.listener(|p, _, window, cx| p.start(window, cx)));
        let quality = self.sd_hd(window, cx);
        let footer = if small {
            v_flex()
                .gap(px(12.))
                .child(
                    crate::ui::kit::hrow()
                        .w_full()
                        .gap(px(12.))
                        .child(about)
                        .child(gear),
                )
                .child(
                    crate::ui::kit::hrow()
                        .w_full()
                        .gap(px(12.))
                        .child(quality)
                        .child(start),
                )
        } else {
            crate::ui::kit::hrow()
                .gap(px(12.))
                .child(about)
                .child(quality)
                .child(start)
                .child(gear)
        };
        if let Some(page) = &self.page {
            let high = ((crate::ui::screens::dialog_width(ACTIVITY_WIDTH, window) - 48.) * 9.
                / 16.)
                .min(grid_h(window));
            let picture = div()
                .w_full()
                .h(px(high))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(12.))
                .bg(tok::bg_input())
                .map(|d| match page {
                    Some(i) => d.child(
                        img(i.clone())
                            .size_full()
                            .rounded(px(12.))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None => d
                        .text_size(px(14.))
                        .text_color(tok::fg_muted())
                        .child(t("Loading…").into_owned()),
                });
            return v_flex()
                .track_focus(&self.focus)
                .gap(px(16.))
                .child(picture)
                .child(footer);
        }
        let tabs = self.tabs(window, cx);
        let tabs = if small {
            let p = crate::ui::colors(cx);
            crate::ui::kit::hrow()
                .w_full()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(tabs))
                .child(
                    crate::ui::settings::parts::toolbar_button(
                        &p,
                        "share-close",
                        gpui_kit_assets::IconName::X,
                        20.,
                    )
                    .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .into_any_element()
        } else {
            tabs
        };
        v_flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .gap(px(16.))
            .child(tabs)
            .child(self.body(window, cx))
            .child(footer)
    }
}

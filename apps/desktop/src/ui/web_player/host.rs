//! The WebView2 windows of the players (Windows). Each loaded player is a
//! child window of the app's window, made the first time it shows (the
//! WebView2 environment with it: start-up is not touched) and placed after
//! every drawn frame over its element: moved and sized to it, clipped to
//! the message list and to its rounded corners, cut around whatever GPUI
//! draws over it (menus, the message's tool bar, the remove X), hidden
//! when it is covered for the most part (a dialog), not drawn (scrolled
//! away, another page) or the window is minimised (the system hides child
//! windows with it). A player that leaves the screen pauses; one not seen
//! for a minute, or past the few kept, is closed.
//!
//! A WebView2 is made outside GPUI's borrow of the app (a task): making
//! one pumps window messages until it is ready, and GPUI may draw a frame
//! meanwhile.

use std::cell::RefCell;
use std::collections::HashSet;
use std::num::NonZeroIsize;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Hitbox, MouseDownEvent, Pixels, Window, px};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_STATE_DENY, ICoreWebView2_8, ICoreWebView2PermissionRequestedEventArgs,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, ICoreWebView2Environment,
    ICoreWebView2WebResourceRequestedEventArgs,
};
use webview2_com::{
    ContainsFullScreenElementChangedEventHandler, NavigationCompletedEventHandler,
    PermissionRequestedEventHandler, WebResourceRequestedEventHandler,
};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_AND, RGN_DIFF, ScreenToClient,
    SetWindowRgn,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, HWND_TOP, IsChild, PostMessageW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetWindowPos, WM_MOUSEMOVE,
};
use windows_core::Interface as _;
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows, dpi,
};

/// Players kept alive while hidden (scrolled away): more are closed. Each
/// is a WebView2 page of its own (50-150 MB with the site's player), so
/// one at most waits to come back (27.0.0 kept 3 for a minute)
const KEEP: usize = 1;
/// A hidden player is closed after this long.
const IDLE: Duration = Duration::from_secs(15);
/// Covered for this part or more (a dialog, a big menu): hidden whole.
const MOSTLY_COVERED: f32 = 0.6;

/// One drawn player element in this frame.
pub struct Seen {
    pub embed: String,
    pub address: String,
    pub bounds: Bounds<Pixels>,
    pub mask: Bounds<Pixels>,
    pub hitbox: Hitbox,
    pub corner: Option<bool>,
}

struct Live {
    embed: String,
    address: String,
    parent: isize,
    view: WebView,
    shown: bool,
    last_seen: Instant,
    /// physical x, y, w, h last given
    rect: (i32, i32, i32, i32),
    /// the region last set (local physical rectangles)
    region: Vec<((i32, i32, i32, i32), i32)>,
    /// where it is now (logical, window), for the pointer
    at: Option<(Bounds<Pixels>, Option<bool>, f32)>,
    /// the page has painted (before that its picture shows, under it)
    loaded: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// the page shows an element full screen (its player's button)
    full: std::sync::Arc<std::sync::atomic::AtomicBool>,
    made: Instant,
}

/// A page that has not painted after this long failed (its picture stays).
const LOAD_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Default)]
struct Host {
    seen: Vec<(isize, Seen)>,
    live: Vec<Live>,
    making: HashSet<String>,
    scheduled: bool,
    hovered: HashSet<String>,
    polling: bool,
    links: Option<futures::channel::mpsc::UnboundedSender<String>>,
    environment: Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment>,
    broken: bool,
    failed: HashSet<String>,
    /// the app's window went full screen for a player (and goes back)
    full_window: bool,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::default());
}

/// WebView2's runtime is installed (checked once) and no player failed.
pub fn available() -> bool {
    static RUNTIME: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let runtime = *RUNTIME.get_or_init(|| match runtime_version() {
        Ok(v) => {
            log::info!("web players: WebView2 {v}");
            true
        }
        Err(e) => {
            log::warn!("web players: no WebView2 runtime ({e}), players open in the browser");
            false
        }
    });
    runtime && !HOST.with(|h| h.borrow().broken)
}

/// The installed WebView2 runtime's version (wry's `webview_version`).
fn runtime_version() -> windows_core::Result<String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
    let mut version = windows_core::PWSTR::null();
    unsafe {
        GetAvailableCoreWebView2BrowserVersionString(windows_core::PCWSTR::null(), &mut version)
    }?;
    if version.is_null() {
        return Err(windows_core::Error::from_hresult(windows_core::HRESULT(-1)));
    }
    Ok(webview2_com::take_pwstr(version))
}

pub fn painted(embed: &str) -> bool {
    HOST.with(|h| {
        h.try_borrow().is_ok_and(|h| {
            h.live
                .iter()
                .any(|l| l.embed == embed && l.loaded.load(std::sync::atomic::Ordering::Relaxed))
        })
    })
}

pub fn failed(embed: &str) -> bool {
    HOST.with(|h| h.borrow().failed.contains(embed))
}

pub fn pointer_over(embed: &str) -> bool {
    HOST.with(|h| h.borrow().hovered.contains(embed))
}

/// A player element was drawn: placed after this frame.
pub fn seen(s: Seen, window: &mut Window, _cx: &mut App) {
    let parent = crate::overlay::win::hwnd_of(window);
    if parent == 0 {
        return;
    }
    // a press anywhere in the app's own content takes the keys back from
    // a player that had them (a child window keeps the focus otherwise)
    // (after the press is handled: a focus change inside GPUI's dispatch
    // of the press could drop the click)
    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Capture {
            cx.defer(move |_| take_focus_back(parent));
        }
    });
    HOST.with(|h| h.borrow_mut().seen.push((parent, s)));
    schedule(window);
}

/// The chat (or any page) drew a frame: players not drawn in it hide.
pub fn after_frame(window: &mut Window) {
    if HOST.with(|h| !h.borrow().live.is_empty()) {
        schedule(window);
    }
}

fn schedule(window: &mut Window) {
    let first = HOST.with(|h| !std::mem::replace(&mut h.borrow_mut().scheduled, true));
    if first {
        window.on_next_frame(place);
    }
}

fn tell_pointer(parent: isize, cursor: POINT) {
    unsafe {
        let main = HWND(parent as _);
        let mut p = cursor;
        let mut client = windows::Win32::Foundation::RECT::default();
        if ScreenToClient(main, &mut p).as_bool() && GetClientRect(main, &mut client).is_ok() {
            if p.x >= 0 && p.y >= 0 && p.x < client.right && p.y < client.bottom {
                let at = ((p.y as u32 & 0xFFFF) << 16) | (p.x as u32 & 0xFFFF);
                let _ = PostMessageW(
                    Some(main),
                    WM_MOUSEMOVE,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(at as isize),
                );
            } else {
                let _ = PostMessageW(
                    Some(main),
                    /* WM_MOUSELEAVE */ 0x02A3,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        }
    }
}

fn take_focus_back(parent: isize) {
    unsafe {
        let main = HWND(parent as _);
        let focus = GetFocus();
        if focus != main && (focus.0.is_null() || IsChild(main, focus).as_bool()) {
            let _ = SetFocus(Some(main));
        }
    }
}

struct Target {
    bounds: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    /// what is drawn over the player: each one's own box and corner radius
    cuts: Vec<(Bounds<Pixels>, Pixels)>,
    corner: Option<bool>,
}

fn area(b: &Bounds<Pixels>) -> f32 {
    f32::from(b.size.width).max(0.) * f32::from(b.size.height).max(0.)
}

fn inside(inner: &Bounds<Pixels>, outer: &Bounds<Pixels>) -> bool {
    let slack = px(2.);
    inner.origin.x >= outer.origin.x - slack
        && inner.origin.y >= outer.origin.y - slack
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + slack
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + slack
}

/// After a drawn frame: every player of this window to its place.
fn place(window: &mut Window, cx: &mut App) {
    let parent = crate::overlay::win::hwnd_of(window);
    let scale = window.scale_factor();
    let viewport = Bounds::new(gpui::point(px(0.), px(0.)), window.viewport_size());
    let mouse = window.mouse_position();
    let seen: Vec<Seen> = HOST.with(|h| {
        let mut h = h.borrow_mut();
        h.scheduled = false;
        let (mine, rest) = std::mem::take(&mut h.seen)
            .into_iter()
            .partition(|(p, _)| *p == parent);
        h.seen = rest;
        mine.into_iter().map(|(_, s)| s).collect()
    });

    // where each drawn player goes, if anywhere
    let mut targets: Vec<(String, String, Option<Target>)> = Vec::new();
    for s in seen {
        if targets.iter().any(|(e, ..)| *e == s.embed) || !s.hitbox.was_drawn(window) {
            continue;
        }
        let visible = s.bounds.intersect(&s.mask).intersect(&viewport);
        let target = (area(&visible) >= 1.).then(|| {
            let corner = s.corner.map(|left| super::corner_rect(s.bounds, left));
            let hovered = HOST.with(|h| h.borrow().hovered.contains(&s.embed))
                || s.bounds.contains(&mouse)
                || corner.is_some_and(|c| c.contains(&mouse));
            let mut cuts = s.hitbox.covered_in(visible, window);
            // the player's own element again (a list lays a row out twice
            // in a frame): exactly its own box is not something over it
            let own = s.bounds.intersect(&s.mask);
            cuts.retain(|(b, _)| *b != own);
            // the remove X is there (transparent) while the player is not
            // hovered: its square stays the player's then
            if let Some(c) = corner.filter(|_| !hovered) {
                cuts.retain(|(b, _)| !inside(b, &c));
            }
            Target {
                bounds: s.bounds,
                visible,
                cuts,
                corner: s.corner,
            }
        });
        let target = target.filter(|t| {
            let covered: f32 = t
                .cuts
                .iter()
                .map(|(b, _)| area(&b.intersect(&t.visible)))
                .sum();
            covered < area(&t.visible) * MOSTLY_COVERED
        });
        targets.push((s.embed, s.address, target));
    }

    let mut make: Vec<(String, String)> = Vec::new();
    HOST.with(|h| {
        let mut h = h.borrow_mut();
        let now = Instant::now();
        // a player whose address changed (an edited message) starts again
        h.live.retain(|l| {
            l.parent != parent
                || targets
                    .iter()
                    .all(|(e, a, _)| *e != l.embed || *a == l.address)
        });
        // a player full screen (its own button): the whole window is its,
        // the window full screen with it; Escape or the button brings it back
        let full = h.live.iter().position(|l| {
            l.parent == parent && l.shown && l.full.load(std::sync::atomic::Ordering::Relaxed)
        });
        if let Some(ix) = full {
            if !h.full_window && !window.is_fullscreen() {
                h.full_window = true;
                window.toggle_fullscreen();
            }
            for (i, l) in h
                .live
                .iter_mut()
                .enumerate()
                .filter(|(_, l)| l.parent == parent)
            {
                l.last_seen = now;
                if i == ix {
                    show_full(l, viewport, scale);
                } else {
                    hide(l, false);
                }
            }
            return;
        }
        if std::mem::take(&mut h.full_window) && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        for l in h.live.iter_mut().filter(|l| l.parent == parent) {
            match targets.iter().find(|(e, ..)| *e == l.embed) {
                Some((_, _, Some(t))) => {
                    l.last_seen = now;
                    show(l, t, scale);
                }
                // drawn but clipped or covered: hidden, still playing
                Some((_, _, None)) => {
                    l.last_seen = now;
                    hide(l, false);
                }
                // not drawn: scrolled away or another page; it pauses
                None => hide(l, true),
            }
        }
        // a page that never painted: closed, its picture stays for good
        let late: Vec<String> = h
            .live
            .iter()
            .filter(|l| {
                !l.loaded.load(std::sync::atomic::Ordering::Relaxed)
                    && now.duration_since(l.made) > LOAD_TIMEOUT
            })
            .map(|l| l.embed.clone())
            .collect();
        for e in late {
            log::warn!("web players: {e} did not load, its picture stays");
            h.failed.insert(e.clone());
            h.live.retain(|l| l.embed != e);
        }
        // close the ones hidden for long, then the oldest hidden past KEEP
        h.live.retain(|l| {
            let stays = l.shown || now.duration_since(l.last_seen) < IDLE;
            if !stays {
                super::closed(&l.embed);
            }
            stays
        });
        let mut hidden: Vec<(Instant, String)> = h
            .live
            .iter()
            .filter(|l| !l.shown)
            .map(|l| (l.last_seen, l.embed.clone()))
            .collect();
        if hidden.len() > KEEP {
            // the oldest hidden first; players on screen stay
            hidden.sort();
            let extra = hidden.len() - KEEP;
            let gone: HashSet<String> = hidden.into_iter().take(extra).map(|(_, e)| e).collect();
            gone.iter().for_each(|e| super::closed(e));
            h.live.retain(|l| !gone.contains(&l.embed));
        }
        // no player left: let WebView2's own processes (browser, GPU,
        // network, storage; about 90 MB, Maher 2026-12-20) end too; the
        // next player makes them again
        if h.live.is_empty() && h.making.is_empty() && targets.iter().all(|(_, _, t)| t.is_none()) {
            h.environment = None;
        }
        for (embed, address, target) in &targets {
            if target.is_some()
                && !h.failed.contains(embed)
                && !h.making.contains(embed)
                && !h.live.iter().any(|l| l.embed == *embed)
            {
                h.making.insert(embed.clone());
                make.push((embed.clone(), address.clone()));
            }
        }
    });

    if !make.is_empty() {
        start_links(cx);
        start_pointer(cx);
    }
    for (embed, address) in make {
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            // made outside the app's borrow: WebView2 pumps messages here
            let loaded = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let full = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let made = build(parent, &address, loaded.clone(), full.clone());
            HOST.with(|h| {
                let mut h = h.borrow_mut();
                h.making.remove(&embed);
                match made {
                    Ok(view) => {
                        if h.environment.is_none() {
                            h.environment = Some(view.environment());
                        }
                        h.live.push(Live {
                            embed,
                            address,
                            parent,
                            view,
                            shown: false,
                            last_seen: Instant::now(),
                            rect: (0, 0, 0, 0),
                            region: Vec::new(),
                            at: None,
                            loaded,
                            full,
                            made: Instant::now(),
                        });
                    }
                    Err(e) => {
                        log::warn!("web players: a player could not start ({e}), players open in the browser");
                        h.broken = true;
                    }
                }
            });
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }
}

fn show(l: &mut Live, t: &Target, scale: f32) {
    if !l.loaded.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let phys = |v: Pixels| (f32::from(v) * scale).round() as i32;
    let rect = (
        phys(t.bounds.origin.x),
        phys(t.bounds.origin.y),
        phys(t.bounds.size.width).max(1),
        phys(t.bounds.size.height).max(1),
    );
    if rect != l.rect {
        l.rect = rect;
        let _ = l.view.set_bounds(Rect {
            position: dpi::PhysicalPosition::new(rect.0, rect.1).into(),
            size: dpi::PhysicalSize::new(rect.2 as u32, rect.3 as u32).into(),
        });
    }
    // the region, in the player's own physical pixels: the visible part,
    // less what is drawn over it, inside the rounded frame
    let local = |b: &Bounds<Pixels>| {
        let x0 = phys(b.origin.x) - rect.0;
        let y0 = phys(b.origin.y) - rect.1;
        (
            x0,
            y0,
            phys(b.origin.x + b.size.width) - rect.0,
            phys(b.origin.y + b.size.height) - rect.1,
        )
    };
    let mut region = vec![(local(&t.visible), 0)];
    region.extend(
        t.cuts
            .iter()
            .map(|(b, r)| (local(b), (f32::from(*r) * scale).round() as i32 * 2)),
    );
    if region != l.region {
        l.region = region.clone();
        let r = (super::RADIUS * scale).round() as i32 * 2;
        unsafe {
            let shape = CreateRoundRectRgn(0, 0, rect.2 + 1, rect.3 + 1, r, r);
            let ((x0, y0, x1, y1), _) = region[0];
            let clip = CreateRectRgn(x0, y0, x1, y1);
            CombineRgn(Some(shape), Some(shape), Some(clip), RGN_AND);
            let _ = DeleteObject(clip.into());
            // each cover in its own shape (a rounded toolbar, menu or
            // tooltip keeps its corners; no shadow falls on the player)
            for &((x0, y0, x1, y1), d) in &region[1..] {
                let cut = if d > 0 {
                    CreateRoundRectRgn(x0, y0, x1 + 1, y1 + 1, d, d)
                } else {
                    CreateRectRgn(x0, y0, x1, y1)
                };
                CombineRgn(Some(shape), Some(shape), Some(cut), RGN_DIFF);
                let _ = DeleteObject(cut.into());
            }
            // the system owns the region from here
            SetWindowRgn(l.view.hwnd(), Some(shape), true);
        }
    }
    l.at = Some((t.bounds, t.corner, scale));
    if !l.shown {
        l.shown = true;
        let _ = l.view.set_visible(true);
        let _ = l.view.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
        set_muted(&l.view, false);
    }
}

/// The player full screen: over the whole window, no region.
fn show_full(l: &mut Live, viewport: Bounds<Pixels>, scale: f32) {
    let phys = |v: Pixels| (f32::from(v) * scale).round() as i32;
    let rect = (
        0,
        0,
        phys(viewport.size.width).max(1),
        phys(viewport.size.height).max(1),
    );
    if rect != l.rect || !l.region.is_empty() {
        l.rect = rect;
        l.region.clear();
        let _ = l.view.set_bounds(Rect {
            position: dpi::PhysicalPosition::new(0, 0).into(),
            size: dpi::PhysicalSize::new(rect.2 as u32, rect.3 as u32).into(),
        });
        unsafe {
            SetWindowRgn(l.view.hwnd(), None, true);
            let _ = SetWindowPos(
                l.view.hwnd(),
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        let _ = l.view.focus();
    }
    l.at = None;
    if !l.shown {
        l.shown = true;
        let _ = l.view.set_visible(true);
    }
}

fn set_muted(view: &WebView, muted: bool) {
    let muted =
        muted || (cfg!(debug_assertions) && std::env::var_os("ZRZUR_PLAYERS_MUTED").is_some());
    unsafe {
        if let Ok(core8) = view.webview().cast::<ICoreWebView2_8>() {
            let _ = core8.SetIsMuted(muted);
        }
    }
}

fn hide(l: &mut Live, away: bool) {
    l.at = None;
    if l.shown {
        l.shown = false;
        let _ = l.view.set_visible(false);
        let _ = l.view.set_memory_usage_level(wry::MemoryUsageLevel::Low);
        take_focus_back(l.parent);
        if away {
            // the web's iframe leaves the page with its message: no sound
            // from a player nobody sees (the player is in a frame of
            // another site: the web view itself goes quiet)
            set_muted(&l.view, true);
        }
    }
}

struct Parent(isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        // the app's own window, alive while the app draws into it
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)))
        })
    }
}

/// Opens a link the player asked for (a new window, a page off the
/// player) in the person's browser through the link rules; at most one
/// every 2 s, so a page cannot flood the browser.
fn external(to: &str) {
    static LAST: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);
    let Some(link) = super::external_link(to) else {
        return;
    };
    {
        let mut last = LAST.lock();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        *last = Some(Instant::now());
    }
    HOST.with(|h| {
        if let Ok(h) = h.try_borrow()
            && let Some(tx) = h.links.as_ref()
        {
            let _ = tx.unbounded_send(link);
        }
    });
}

/// Asks the app to draw a frame (a page finished loading: it can show).
fn redraw() {
    HOST.with(|h| {
        if let Ok(h) = h.try_borrow()
            && let Some(tx) = h.links.as_ref()
        {
            let _ = tx.unbounded_send(String::new());
        }
    });
}

fn start_links(cx: &mut App) {
    if HOST.with(|h| h.borrow().links.is_some()) {
        return;
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<String>();
    HOST.with(|h| h.borrow_mut().links = Some(tx));
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        use futures::StreamExt as _;
        while let Some(link) = rx.next().await {
            if link.is_empty() {
                let _ = cx.update(|cx| cx.refresh_windows());
                continue;
            }
            let _ = cx.update(|cx| {
                if let Some(main) = crate::redraw::main_handle(cx) {
                    let _ = main.update(cx, |_, window, cx| {
                        crate::ui::link_open::open_user_link(&link, &link, window, cx)
                    });
                }
            });
        }
    })
    .detach();
}

/// While players are open: whether the pointer is over one (it is over the
/// web page then, which GPUI does not see), for the remove-previews X.
fn start_pointer(cx: &mut App) {
    if HOST.with(|h| std::mem::replace(&mut h.borrow_mut().polling, true)) {
        return;
    }
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let (changed, done) = HOST.with(|h| {
                let mut h = h.borrow_mut();
                if h.live.is_empty() {
                    h.polling = false;
                    let had = !h.hovered.is_empty();
                    h.hovered.clear();
                    return (had, true);
                }
                let mut now = HashSet::new();
                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                    for l in h.live.iter().filter(|l| l.shown) {
                        let Some((b, corner, scale)) = l.at else {
                            continue;
                        };
                        let mut p = cursor;
                        if !unsafe { ScreenToClient(HWND(l.parent as _), &mut p) }.as_bool() {
                            continue;
                        }
                        let at = gpui::point(px(p.x as f32 / scale), px(p.y as f32 / scale));
                        let over = b.contains(&at)
                            || corner.is_some_and(|left| super::corner_rect(b, left).contains(&at));
                        if over {
                            now.insert(l.embed.clone());
                        }
                    }
                }
                // a player hidden past IDLE closes at the next placing: ask
                // for a frame (frames are drawn on demand)
                let idle = h
                    .live
                    .iter()
                    .any(|l| !l.shown && l.last_seen.elapsed() > IDLE);
                let changed = now != h.hovered;
                // the pointer left a player: GPUI saw nothing while it was
                // over the page, so it hears where the pointer is now (the
                // message's tool bar shows over its player, as on the web,
                // and goes when the pointer leaves)
                if changed && now.is_empty() {
                    let parents: HashSet<isize> = h.live.iter().map(|l| l.parent).collect();
                    for parent in parents {
                        tell_pointer(parent, cursor);
                    }
                }
                h.hovered = now;
                (changed || idle, false)
            });
            if changed {
                let _ = cx.update(|cx| cx.refresh_windows());
            }
            if done {
                break;
            }
        }
    })
    .detach();
}

/// One player's WebView2, hidden until placed.
fn build(
    parent: isize,
    address: &str,
    loaded: std::sync::Arc<std::sync::atomic::AtomicBool>,
    full: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> wry::Result<WebView> {
    let folder = crate::session::data_dir().join("web-players");
    let _ = std::fs::create_dir_all(&folder);
    let mut context = WebContext::new(Some(folder));
    let environment = HOST.with(|h| h.borrow().environment.clone());
    // the player in a frame page, as the web's iframe in the app's page:
    // served at the app's own web host (never fetched from it: the page is
    // made here), so the player sees the app as its embedder
    let host = super::frame_host(&crate::ui::modals::app_origin());
    let frame = match &host {
        Some(h) => format!("https://{h}/player"),
        None => "https://zrzur.localhost/player".to_owned(),
    };
    // test lanes (development builds only): players start by themselves
    // with sound, to check the sound path where no real press can be made
    let devplay = cfg!(debug_assertions) && std::env::var_os("ZRZUR_PLAYERS_DEVPLAY").is_some();
    let address = if devplay {
        super::start_on_click(address)
    } else {
        address.to_owned()
    };
    let play = [
        "autoplay=1",
        "autoplay=true",
        "auto_play=true",
        "autoPlay=true",
    ]
    .iter()
    .any(|k| address.contains(k));
    let page = super::frame_page(&address, play);
    // (security review 27.0.1) the frame page may hold the player's own
    // site only, not any https page
    let csp = format!(
        "Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; frame-src {}; style-src 'unsafe-inline'\r\nCache-Control: no-store",
        super::player_origin(&address).unwrap_or_else(|| "'none'".into())
    );
    let start = frame.clone();
    // blank first: the frame page is answered here (below) before it is
    // asked for, so nothing goes to the real host
    let mut builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url("about:blank")
        .with_visible(false)
        .with_focused(false)
        .with_devtools(false)
        // (fixS) the players' browser lets a page start with sound: a player
        // the person pressed in the app (a press in GPUI is no press in the
        // web view) started muted or silent (Kick: picture, no sound,
        // Maher 2026-12-19). What may start is still decided here: only a
        // pressed player's address asks for autoplay and only its frame
        // allows it (`frame_page`); the first player made sets this for
        // the shared environment, so it is the same for every player
        .with_autoplay(true)
        .with_hotkeys_zoom(false)
        .with_back_forward_navigation_gestures(false)
        .with_general_autofill_enabled(false)
        .with_background_color((8, 10, 16, 255))
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        // the page goes nowhere else: other pages open in the browser
        .with_navigation_handler(move |to| {
            if to == "about:blank" || to == start {
                true
            } else {
                external(&to);
                false
            }
        })
        .with_new_window_req_handler(|to, _| {
            external(&to);
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false);
    if let Some(script) = super::start_script(&address) {
        builder = builder.with_initialization_script_for_main_only(script, true);
    }
    if let Some(env) = environment {
        builder = builder.with_environment(env);
    }
    let view = builder.build_as_child(&Parent(parent))?;
    unsafe {
        let core = view.webview();
        if let Ok(settings) = core.Settings() {
            let _ = settings.SetIsWebMessageEnabled(false);
            let _ = settings.SetAreHostObjectsAllowed(false);
            let _ = settings.SetAreDefaultScriptDialogsEnabled(false);
        }
        // camera, microphone, location, notifications, clipboard ...: no
        let mut token = 0i64;
        let _ = core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(
                |_, args: Option<ICoreWebView2PermissionRequestedEventArgs>| {
                    if let Some(args) = args {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    Ok(())
                },
            )),
            &mut token,
        );
        // the frame page, made here: every request to its host is answered
        // here (the page, or an empty 404), none goes out
        if let Ok(env) = view.environment().cast::<ICoreWebView2Environment>() {
            let filter =
                windows_core::HSTRING::from(format!("{}*", frame.trim_end_matches("player")));
            let _ =
                core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
            let frame = frame.clone();
            let csp = csp.clone();
            let _ = core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(
                    move |_, args: Option<ICoreWebView2WebResourceRequestedEventArgs>| {
                        let Some(args) = args else { return Ok(()) };
                        let mut uri = windows_core::PWSTR::null();
                        args.Request()?.Uri(&mut uri)?;
                        let uri = webview2_com::take_pwstr(uri);
                        let (status, reason, body, headers) = if uri == frame {
                            (200, "OK", page.as_bytes(), csp.as_str())
                        } else {
                            (404, "Not Found", &b""[..], "Content-Type: text/plain")
                        };
                        let stream = SHCreateMemStream(Some(body));
                        let response = env.CreateWebResourceResponse(
                            stream.as_ref(),
                            status,
                            &windows_core::HSTRING::from(reason),
                            &windows_core::HSTRING::from(headers),
                        )?;
                        args.SetResponse(&response)?;
                        Ok(())
                    },
                )),
                &mut token,
            );
        }
        // shown once the player's frame is there: its place's plain
        // surface until then, never an empty box
        let _ = core.add_FrameNavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                if !loaded.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    redraw();
                }
                Ok(())
            })),
            &mut token,
        );
        // the player's own full-screen button (and Escape to leave it)
        let _ = core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(
                move |sender: Option<ICoreWebView2>, _| {
                    if let Some(sender) = sender {
                        let mut on = windows_core::BOOL::default();
                        sender.ContainsFullScreenElement(&mut on)?;
                        full.store(on.as_bool(), std::sync::atomic::Ordering::Relaxed);
                        redraw();
                    }
                    Ok(())
                },
            )),
            &mut token,
        );
    }
    view.load_url(&frame)?;
    Ok(view)
}

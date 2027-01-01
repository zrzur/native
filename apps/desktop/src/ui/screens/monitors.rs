//! (lane screens) Monitors coming and going.
//!
//! - A monitor unplugged (or a dock removed) while Zrzur runs leaves the
//!   window where no screen is: when the screens change (and once a minute)
//!   the window's title strip is checked against the screens, and a window off all of them comes back
//!   to the middle of the main screen, no larger than 90 % of it.
//! - Dragging the window to a screen with another scale is GPUI's own
//!   (`WM_DPICHANGED`): the window takes the new scale and the layout
//!   follows the new logical size on the next frame (`screens::set_window`).
//! - Restoring a window kept on a screen that is gone is
//!   `parity::window_place::initial` (dropped, then centred), which also
//!   shrinks a kept size to the screen it opens on.
//!
//! Window moves go through a short-lived thread with
//! `SWP_ASYNCWINDOWPOS`: called on the UI thread, Windows would hand the
//! move straight back to GPUI while it is busy drawing.

use std::time::Duration;

use gpui::{AnyWindowHandle, App, AsyncApp};

/// At least this much of the window's top (where it is dragged) must be on
/// a screen
const STRIP: (i32, i32) = (160, 40);

/// Where a window off every screen goes on `work` (left, top, right,
/// bottom): its own size, at most 90 % of the screen, in the middle.
pub fn bring_back(win: (i32, i32, i32, i32), work: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (ww, wh) = (work.2 - work.0, work.3 - work.1);
    let w = (win.2 - win.0).min(ww * 9 / 10).max(1);
    let h = (win.3 - win.1).min(wh * 9 / 10).max(1);
    (work.0 + (ww - w) / 2, work.1 + (wh - h) / 2, w, h)
}

/// (lane tall) A window taller (or wider) than its screen's free area: its
/// bottom (composer, account bar) is under the taskbar or off the screen
/// and can never be scrolled to. It is made to fit, kept where it is as far
/// as it can. `None`: it fits.
pub fn fit_in(
    win: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
) -> Option<(i32, i32, i32, i32)> {
    let (ww, wh) = (work.2 - work.0, work.3 - work.1);
    let (w, h) = (win.2 - win.0, win.3 - win.1);
    if (w <= ww && h <= wh) || ww <= 0 || wh <= 0 {
        return None;
    }
    let (w, h) = (w.min(ww), h.min(wh));
    let x = win.0.clamp(work.0, work.2 - w);
    let y = win.1.clamp(work.1, work.3 - h);
    Some((x, y, w, h))
}

/// The strip of the window's top that must show (its middle part)
pub fn title_strip(win: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let w = win.2 - win.0;
    let inset = ((w - STRIP.0) / 2).max(0);
    (win.0 + inset, win.1, win.2 - inset, win.1 + STRIP.1)
}

#[cfg(windows)]
mod ffi {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    pub struct MonitorInfo {
        pub cb_size: u32,
        pub rc_monitor: Rect,
        pub rc_work: Rect,
        pub flags: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn MonitorFromRect(r: *const Rect, flags: u32) -> *mut c_void;
        pub fn MonitorFromWindow(h: *mut c_void, flags: u32) -> *mut c_void;
        pub fn GetMonitorInfoW(m: *mut c_void, info: *mut MonitorInfo) -> i32;
        pub fn GetWindowRect(h: *mut c_void, r: *mut Rect) -> i32;
        pub fn IsIconic(h: *mut c_void) -> i32;
        pub fn IsZoomed(h: *mut c_void) -> i32;
        pub fn IsWindowVisible(h: *mut c_void) -> i32;
        pub fn SetWindowPos(
            h: *mut c_void,
            after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    pub const MONITOR_DEFAULTTONULL: u32 = 0;
    pub const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
    pub const SWP_NOSIZE: u32 = 0x0001;
    pub const SWP_NOMOVE: u32 = 0x0002;
    pub const SWP_NOZORDER: u32 = 0x0004;
    pub const SWP_NOACTIVATE: u32 = 0x0010;
    pub const SWP_ASYNCWINDOWPOS: u32 = 0x4000;
}

/// Sets a window's place and size off the UI thread (see the module notes).
#[cfg(windows)]
fn set_pos(hwnd: isize, after: isize, x: i32, y: i32, w: i32, h: i32, flags: u32) {
    if hwnd == 0 {
        return;
    }
    // one worker, so that quick changes land in their order
    crate::overlay::win::later(move || unsafe {
        ffi::SetWindowPos(
            hwnd as *mut _,
            after as *mut _,
            x,
            y,
            w,
            h,
            flags | ffi::SWP_ASYNCWINDOWPOS | ffi::SWP_NOACTIVATE,
        );
    });
}

/// Moves a window's top-left corner to (x, y) in screen pixels.
pub fn move_to(hwnd: isize, x: i32, y: i32) {
    #[cfg(windows)]
    set_pos(hwnd, 0, x, y, 0, 0, ffi::SWP_NOSIZE | ffi::SWP_NOZORDER);
    #[cfg(not(windows))]
    let _ = (hwnd, x, y);
}

/// Keeps a window above every other one (the small call window beside a
/// game), or lets it go back among them.
pub fn set_on_top(hwnd: isize, on: bool) {
    #[cfg(windows)]
    set_pos(
        hwnd,
        if on { -1 } else { -2 },
        0,
        0,
        0,
        0,
        ffi::SWP_NOSIZE | ffi::SWP_NOMOVE,
    );
    #[cfg(not(windows))]
    let _ = (hwnd, on);
}

/// The free part of the screen a window is on: left, top, right, bottom
pub fn work_area(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    return work_of(unsafe {
        ffi::MonitorFromWindow(hwnd as *mut _, ffi::MONITOR_DEFAULTTOPRIMARY)
    });
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

/// The free part of the screen a point is on (the nearest one outside all)
pub fn work_area_at(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    {
        const MONITOR_DEFAULTTONEAREST: u32 = 2;
        let at = ffi::Rect {
            left: x,
            top: y,
            right: x + 1,
            bottom: y + 1,
        };
        return work_of(unsafe { ffi::MonitorFromRect(&at, MONITOR_DEFAULTTONEAREST) });
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        None
    }
}

#[cfg(windows)]
fn work_of(monitor: *mut std::ffi::c_void) -> Option<(i32, i32, i32, i32)> {
    let mut info = ffi::MonitorInfo {
        cb_size: std::mem::size_of::<ffi::MonitorInfo>() as u32,
        rc_monitor: Default::default(),
        rc_work: Default::default(),
        flags: 0,
    };
    if monitor.is_null() || unsafe { ffi::GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let w = info.rc_work;
    Some((w.left, w.top, w.right, w.bottom))
}

/// The inside of a window (without its unseen sizing border) at this place
/// and size in screen pixels, above every other window.
pub fn place_inside_on_top(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    #[cfg(windows)]
    {
        let mut r = ffi::Rect::default();
        let Some(inside) = crate::overlay::win::inside_of(hwnd) else {
            return;
        };
        if unsafe { ffi::GetWindowRect(hwnd as *mut _, &mut r) } == 0 {
            return;
        }
        let (left, top) = (inside.x - r.left, inside.y - r.top);
        let (right, bottom) = (
            r.right - inside.x - inside.w,
            r.bottom - inside.y - inside.h,
        );
        set_pos(
            hwnd,
            -1,
            x - left,
            y - top,
            w + left + right,
            h + top + bottom,
            0,
        );
    }
    #[cfg(not(windows))]
    let _ = (hwnd, x, y, w, h);
}

/// A window in the tray or minimised shows again, and what is in front
/// (a game) stays there
pub fn show_quietly(hwnd: isize) {
    #[cfg(windows)]
    if hwnd != 0 {
        crate::overlay::win::later(move || unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                IsIconic, IsWindowVisible, SW_SHOWNOACTIVATE, ShowWindow,
            };
            if IsWindowVisible(hwnd as _) == 0 || IsIconic(hwnd as _) != 0 {
                ShowWindow(hwnd as _, SW_SHOWNOACTIVATE);
            }
        });
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// While `on`, a press on the window does not take the keyboard from the
/// game in front. It keeps its taskbar button.
pub fn no_focus(hwnd: isize, on: bool) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        };
        if hwnd == 0 {
            return;
        }
        let ex = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE);
        let want = if on {
            ex | (WS_EX_NOACTIVATE | WS_EX_APPWINDOW) as isize
        } else {
            ex & !(WS_EX_NOACTIVATE as isize)
        };
        if want != ex {
            SetWindowLongPtrW(hwnd as _, GWL_EXSTYLE, want);
        }
    }
    #[cfg(not(windows))]
    let _ = (hwnd, on);
}

/// While `on`, the window may be smaller than the app's smallest size and
/// its edges do not resize it (Zrzur Voice's arrow, ui/voice_edge.rs).
pub fn free_size(hwnd: isize, on: bool) {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::sync::atomic::{AtomicBool, Ordering};
        static ON: AtomicBool = AtomicBool::new(false);
        #[repr(C)]
        struct MinMax {
            before: [[i32; 2]; 3],
            min_track: [i32; 2],
            max_track: [i32; 2],
        }
        #[link(name = "comctl32")]
        unsafe extern "system" {
            fn SetWindowSubclass(
                h: *mut c_void,
                proc_: unsafe extern "system" fn(
                    *mut c_void,
                    u32,
                    usize,
                    isize,
                    usize,
                    usize,
                ) -> isize,
                id: usize,
                data: usize,
            ) -> i32;
            fn DefSubclassProc(h: *mut c_void, msg: u32, wp: usize, lp: isize) -> isize;
        }
        unsafe extern "system" fn proc_(
            h: *mut c_void,
            msg: u32,
            wp: usize,
            lp: isize,
            _id: usize,
            _data: usize,
        ) -> isize {
            const WM_GETMINMAXINFO: u32 = 0x0024;
            const WM_NCHITTEST: u32 = 0x0084;
            const WM_WINDOWPOSCHANGING: u32 = 0x0046;
            const HTCLIENT: isize = 1;
            let on = ON.load(Ordering::Relaxed);
            if on && msg == WM_NCHITTEST {
                return HTCLIENT;
            }
            // the system would widen a titled window to its own least width (136)
            if on && msg == WM_WINDOWPOSCHANGING {
                return 0;
            }
            let r = unsafe { DefSubclassProc(h, msg, wp, lp) };
            if on && msg == WM_GETMINMAXINFO && lp != 0 {
                unsafe { (*(lp as *mut MinMax)).min_track = [1, 1] };
            }
            r
        }
        if hwnd != 0 {
            ON.store(on, Ordering::Relaxed);
            // the same procedure and number again only updates it
            unsafe { SetWindowSubclass(hwnd as *mut c_void, proc_, 0x5a56, 0) };
        }
    }
    #[cfg(not(windows))]
    let _ = (hwnd, on);
}

/// Brings a window whose top is on no screen back to the main one. Returns
/// whether it moved.
pub fn rescue(hwnd: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        let h = hwnd as *mut std::ffi::c_void;
        if hwnd == 0
            || ffi::IsIconic(h) != 0
            || ffi::IsZoomed(h) != 0
            || ffi::IsWindowVisible(h) == 0
        {
            return false;
        }
        let mut r = ffi::Rect::default();
        if ffi::GetWindowRect(h, &mut r) == 0 {
            return false;
        }
        let win = (r.left, r.top, r.right, r.bottom);
        let s = title_strip(win);
        let strip = ffi::Rect {
            left: s.0,
            top: s.1,
            right: s.2,
            bottom: s.3,
        };
        if !ffi::MonitorFromRect(&strip, ffi::MONITOR_DEFAULTTONULL).is_null() {
            return false;
        }
        let monitor = ffi::MonitorFromWindow(h, ffi::MONITOR_DEFAULTTOPRIMARY);
        let mut info: ffi::MonitorInfo = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<ffi::MonitorInfo>() as u32;
        if monitor.is_null() || ffi::GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        let w = info.rc_work;
        let (x, y, cw, ch) = bring_back(win, (w.left, w.top, w.right, w.bottom));
        log::info!("screens: the window was on no screen, brought back to {x},{y} {cw}x{ch}");
        set_pos(hwnd, 0, x, y, cw, ch, ffi::SWP_NOZORDER);
        true
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Makes a window larger than its screen's free area fit it (`fit_in`).
/// Returns whether it changed.
pub fn fit(hwnd: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        let h = hwnd as *mut std::ffi::c_void;
        if hwnd == 0
            || ffi::IsIconic(h) != 0
            || ffi::IsZoomed(h) != 0
            || ffi::IsWindowVisible(h) == 0
        {
            return false;
        }
        let mut r = ffi::Rect::default();
        if ffi::GetWindowRect(h, &mut r) == 0 {
            return false;
        }
        let monitor = ffi::MonitorFromWindow(h, ffi::MONITOR_DEFAULTTOPRIMARY);
        let mut info: ffi::MonitorInfo = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<ffi::MonitorInfo>() as u32;
        if monitor.is_null() || ffi::GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        let w = info.rc_work;
        let Some((x, y, cw, ch)) = fit_in(
            (r.left, r.top, r.right, r.bottom),
            (w.left, w.top, w.right, w.bottom),
        ) else {
            return false;
        };
        log::info!(
            "screens: the window was larger than its screen, made to fit at {x},{y} {cw}x{ch}"
        );
        set_pos(hwnd, 0, x, y, cw, ch, ffi::SWP_NOZORDER);
        true
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Development (the size matrix): lets a window be made larger than this
/// machine's screens (5120 × 1440, 1080 × 1920 on a 1080p screen). Windows
/// caps a window at the screen's size through `WM_GETMINMAXINFO`; GPUI sets
/// only the minimum there, so a subclass raises the maximum after it.
#[cfg(all(windows, debug_assertions))]
pub fn allow_any_size(hwnd: isize) {
    use std::ffi::c_void;
    #[repr(C)]
    struct MinMax {
        reserved: [i32; 2],
        max_size: [i32; 2],
        max_position: [i32; 2],
        min_track: [i32; 2],
        max_track: [i32; 2],
    }
    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(
            h: *mut c_void,
            proc_: unsafe extern "system" fn(*mut c_void, u32, usize, isize, usize, usize) -> isize,
            id: usize,
            data: usize,
        ) -> i32;
        fn DefSubclassProc(h: *mut c_void, msg: u32, wp: usize, lp: isize) -> isize;
    }
    unsafe extern "system" fn proc_(
        h: *mut c_void,
        msg: u32,
        wp: usize,
        lp: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        const WM_GETMINMAXINFO: u32 = 0x0024;
        let r = unsafe { DefSubclassProc(h, msg, wp, lp) };
        if msg == WM_GETMINMAXINFO && lp != 0 {
            let mm = unsafe { &mut *(lp as *mut MinMax) };
            mm.max_track = [16384, 16384];
            mm.max_size = [16384, 16384];
        }
        r
    }
    if hwnd != 0 {
        unsafe { SetWindowSubclass(hwnd as *mut c_void, proc_, 0x5a52, 0) };
    }
}

/// Looks at the window when the screens change (and once a minute, in
/// case a change came unheard) while it is open. (0058 A5: it looked every
/// two seconds.)
pub fn keep_on_screen(window: AnyWindowHandle, cx: &mut App) {
    let hwnd = window
        .update(cx, |_, w, _| crate::overlay::win::hwnd_of(w))
        .unwrap_or(0);
    let mut changes = crate::sysevents::screen_changes(hwnd);
    cx.spawn(async move |cx: &mut AsyncApp| {
        use futures::StreamExt as _;
        loop {
            let timer = cx.background_executor().timer(Duration::from_secs(60));
            futures::pin_mut!(timer);
            match futures::future::select(timer, changes.next()).await {
                futures::future::Either::Right((Some(()), _)) => {
                    // the screens settle (a dock's monitors come one by one)
                    cx.background_executor()
                        .timer(Duration::from_millis(800))
                        .await;
                    while let Ok(Some(())) = changes.try_next() {}
                }
                futures::future::Either::Right((None, _)) => break,
                futures::future::Either::Left(_) => {}
            }
            let Ok((hwnd, whole)) = window.update(cx, |_, w, _| {
                (crate::overlay::win::hwnd_of(w), w.is_fullscreen())
            }) else {
                break;
            };
            // over the whole screen it is larger than the work area on purpose
            if !rescue(hwnd) && !whole && !super::dev_sized() {
                fit(hwnd);
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_taller_than_the_screen_is_made_to_fit() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(fit_in((100, 0, 900, 1500), work), Some((100, 0, 800, 1040)));
        assert_eq!(
            fit_in((100, -20, 900, 1100), work),
            Some((100, 0, 800, 1040))
        );
        assert_eq!(fit_in((100, 10, 900, 1000), work), None);
        assert_eq!(fit_in((1500, 0, 3600, 900), work), Some((0, 0, 1920, 900)));
    }

    #[test]
    fn a_lost_window_comes_back_in_the_middle_and_fits() {
        // 2560 wide window kept from a big screen, back on a 1920 screen
        let (x, y, w, h) = bring_back((3000, 100, 5560, 1540), (0, 0, 1920, 1040));
        assert_eq!((w, h), (1728, 936));
        assert_eq!((x, y), (96, 52));
        // a small one keeps its size
        assert_eq!(
            bring_back((-900, 0, -500, 600), (0, 0, 1920, 1040)),
            (760, 220, 400, 600)
        );
    }

    #[test]
    fn the_strip_is_the_middle_of_the_top() {
        assert_eq!(title_strip((0, 0, 1000, 800)), (420, 0, 580, 40));
        assert_eq!(title_strip((0, 0, 100, 800)), (0, 0, 100, 40));
    }
}

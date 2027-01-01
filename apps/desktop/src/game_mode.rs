//! Stay out of a game's way: while another app covers its whole screen (a
//! full-screen or borderless game) and is in front, Zrzur's process runs at
//! below-normal priority, and back at normal once the person returns.
//!
//! A look when another window comes to the front, again 2 and 6 s later (a
//! game may fill its screen a moment after it opens), and otherwise once a
//! half minute (a window going full screen where it is). It looked every two
//! seconds before (0058 A4). A look is a few system calls, no drawing. The gateway
//! and the call keep running: only the scheduler's preference changes. Audio
//! threads that ask Windows for "Pro Audio" scheduling (MMCSS, as the call's
//! capture and playback do) or for time-critical priority keep their level,
//! which does not depend on the process class.
//!
//! Drawing needs nothing here: GPUI draws only when something changed, and
//! not at all while the window is minimised or hidden.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::App;

static GAMING: AtomicBool = AtomicBool::new(false);

/// Whether a full-screen app of someone else is in front right now (as of
/// the last look). Views may use it to skip work that is only for show; the
/// memory trim treats it as the window hidden (platform/trim.rs).
pub fn gaming() -> bool {
    GAMING.load(Ordering::Relaxed)
}

/// Starts the look (once, at start-up).
pub fn start(cx: &mut App) {
    // render counter for the perf checks (startup.rs)
    crate::startup::log_renders(cx);
    if std::env::var_os("ZRZUR_NO_GAME_MODE").is_some() {
        return;
    }
    // (lane toggles) Settings › Desktop can turn it off
    // (test builds) a made-up game (`ZRZUR_GAME_MODE_FAKE`) turns it on
    let fake = cfg!(debug_assertions) && std::env::var_os("ZRZUR_GAME_MODE_FAKE").is_some();
    set_enabled(fake || crate::desktop::current().game_mode, cx);
}

/// The look while it runs; dropping it stops the loop (lane toggles)
struct Look(#[allow(dead_code)] Option<gpui::Task<()>>);
impl gpui::Global for Look {}

/// (lane toggles) Turns the look on or off at once: off drops its loop and
/// gives the process its normal priority back.
pub fn set_enabled(on: bool, cx: &mut App) {
    if !on {
        cx.set_global(Look(None));
        if GAMING.swap(false, Ordering::Relaxed) {
            sys::below_normal(false);
        }
        return;
    }
    if cx.try_global::<Look>().is_some_and(|l| l.0.is_some())
        || std::env::var_os("ZRZUR_NO_GAME_MODE").is_some()
    {
        return;
    }
    // test builds: `ZRZUR_GAME_MODE_FAKE=<file>` plays "a game is in front"
    // while that file exists (a system prompt can hold the foreground)
    #[cfg(debug_assertions)]
    let fake = std::env::var_os("ZRZUR_GAME_MODE_FAKE").map(std::path::PathBuf::from);
    #[cfg(not(debug_assertions))]
    let fake: Option<std::path::PathBuf> = None;
    let mut changes = crate::sysevents::foreground_changes();
    let task = cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        use futures::StreamExt as _;
        // after a change in front: looks at 0, 2 and 6 s
        let mut again: &[u64] = &[];
        loop {
            // (a test's made-up game is a file: looked for every 2 s)
            let rest = if fake.is_some() { 2 } else { 30 };
            let wait = Duration::from_secs(again.first().copied().unwrap_or(rest));
            let timer = cx.background_executor().timer(wait);
            futures::pin_mut!(timer);
            match futures::future::select(timer, changes.next()).await {
                futures::future::Either::Left(_) => again = again.get(1..).unwrap_or(&[]),
                futures::future::Either::Right((Some(()), _)) => {
                    while let Ok(Some(())) = changes.try_next() {}
                    again = &[2, 4];
                }
                futures::future::Either::Right((None, _)) => break,
            }
            let now = match &fake {
                Some(f) => f.exists(),
                None => sys::other_app_full_screen(),
            };
            if GAMING.swap(now, Ordering::Relaxed) != now {
                sys::below_normal(now);
                log::warn!(
                    "[game mode] {}",
                    if now {
                        "a full-screen app is in front: below-normal priority"
                    } else {
                        "back: normal priority"
                    }
                );
            }
        }
    });
    cx.set_global(Look(Some(task)));
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[repr(C)]
    struct Rect {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetShellWindow() -> *mut c_void;
        fn GetDesktopWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn IsZoomed(hwnd: *mut c_void) -> i32;
        fn GetClassNameW(hwnd: *mut c_void, name: *mut u16, max: i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentProcess() -> *mut c_void;
        fn SetPriorityClass(process: *mut c_void, class: u32) -> i32;
    }

    const GWL_STYLE: i32 = -16;
    const WS_CAPTION: u32 = 0x00C0_0000;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const NORMAL_PRIORITY_CLASS: u32 = 0x20;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;

    /// Another process's window is in front and covers its whole monitor
    /// (not a maximised window with a title bar, not the desktop or taskbar).
    pub fn other_app_full_screen() -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || fg == GetShellWindow() || fg == GetDesktopWindow() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            if pid == GetCurrentProcessId() {
                return false;
            }
            let mut class = [0u16; 32];
            let n = GetClassNameW(fg, class.as_mut_ptr(), class.len() as i32);
            let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
            if matches!(
                class.as_str(),
                "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            if IsZoomed(fg) != 0 && style & WS_CAPTION == WS_CAPTION {
                return false;
            }
            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            let mut info = MonitorInfo {
                size: std::mem::size_of::<MonitorInfo>() as u32,
                monitor: Rect {
                    l: 0,
                    t: 0,
                    r: 0,
                    b: 0,
                },
                work: Rect {
                    l: 0,
                    t: 0,
                    r: 0,
                    b: 0,
                },
                flags: 0,
            };
            let mut r = Rect {
                l: 0,
                t: 0,
                r: 0,
                b: 0,
            };
            if mon.is_null()
                || GetMonitorInfoW(mon, &mut info) == 0
                || GetWindowRect(fg, &mut r) == 0
            {
                return false;
            }
            let m = &info.monitor;
            r.l <= m.l && r.t <= m.t && r.r >= m.r && r.b >= m.b
        }
    }

    pub fn below_normal(on: bool) {
        unsafe {
            SetPriorityClass(
                GetCurrentProcess(),
                if on {
                    BELOW_NORMAL_PRIORITY_CLASS
                } else {
                    NORMAL_PRIORITY_CLASS
                },
            );
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn other_app_full_screen() -> bool {
        false
    }
    pub fn below_normal(_on: bool) {}
}

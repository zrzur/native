//! (27.0.1 RAM) Gives memory back to Windows while Zrzur is out of sight:
//! the window hidden in the tray or minimised, or behind other windows with
//! no key or mouse for a minute. Never during a call (its audio must not
//! fault pages in). The pages come back as they are touched again, so
//! nothing is lost; Task Manager's figure drops from ~80 MB to ~20-30 MB.
//! Checked every 15 s on the UI thread; trims once per time out of sight.
//!
//! (0058 A6) Minimised or in the tray, the app also lets go of what it can
//! load again: every decoded picture (and its copy in the window's atlas)
//! and the messages of channels not on screen; then the heaps give their
//! free pages back. That lowers the memory committed, not only what is in
//! RAM. A full-screen game in front counts as hidden (A7): the idle check
//! below never fires while the person plays. Behind other windows only the
//! trim runs: the person may come back with Alt+Tab at any moment and must
//! not see pictures load again.

use std::time::Duration;

use gpui::{AnyWindowHandle, App, Entity};

use crate::state::AppState;

/// Out of sight for this long before the trim (the window just hidden or
/// minimised may come back at once)
const SETTLE: Duration = Duration::from_secs(15);
/// Behind other windows: no input for this long
const IDLE_MS: u32 = 60_000;

pub fn start(window: AnyWindowHandle, state: Entity<AppState>, cx: &mut App) {
    #[cfg(windows)]
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let mut trimmed = false;
        let mut released = false;
        loop {
            cx.background_executor().timer(SETTLE).await;
            let (away, hidden, in_call) = cx.update(|cx| {
                let in_call =
                    crate::voice::get(cx).is_some_and(|v| v.read(cx).session.channel.is_some());
                let hwnd = window
                    .update(cx, |_, w, _| crate::overlay::win::hwnd_of(w))
                    .unwrap_or(0);
                // (0058 A7) a full-screen game in front: as hidden
                let gaming = crate::game_mode::gaming();
                (
                    hwnd != 0 && (gaming || imp::out_of_sight(hwnd)),
                    hwnd != 0 && (gaming || imp::hidden(hwnd)),
                    in_call,
                )
            });
            if hidden && !released {
                released = true;
                let _ = cx.update(|cx| {
                    let _ = window.update(cx, |_, w, cx| {
                        crate::image_cache::shared(cx).update(cx, |c, cx| c.release_all(w, cx));
                    });
                    state.update(cx, |s, _| s.release_hidden());
                });
                imp::compact_heaps();
            } else if !hidden {
                released = false;
            }
            if away && !in_call && !trimmed {
                trimmed = true;
                imp::trim();
            } else if !away {
                trimmed = false;
            }
        }
    })
    .detach();
    #[cfg(not(windows))]
    let _ = (window, state, cx);
}

/// Zrzur Voice opened, or went to its arrow: what the whole app had loaded
/// is let go at once (pictures, the messages of channels not on screen), and
/// the free memory goes back once the old views are gone. Never the working
/// set in a call, as above.
pub fn let_go(window: AnyWindowHandle, state: Entity<AppState>, cx: &mut App) {
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(600))
            .await;
        let in_call = cx.update(|cx| {
            let _ = window.update(cx, |_, w, cx| {
                crate::image_cache::shared(cx).update(cx, |c, cx| c.release_all(w, cx));
            });
            state.update(cx, |s, _| s.release_hidden());
            crate::voice::get(cx).is_some_and(|v| v.read(cx).session.channel.is_some())
        });
        #[cfg(windows)]
        {
            imp::compact_heaps();
            if !in_call {
                imp::trim();
            }
        }
        #[cfg(not(windows))]
        let _ = in_call;
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Free memory the heaps still hold goes back to the system; nothing in use
/// is touched and nothing leaves the working set.
pub fn compact() {
    #[cfg(windows)]
    imp::compact_heaps();
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    #[repr(C)]
    struct LastInput {
        size: u32,
        time: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSizeEx(process: isize, min: usize, max: usize, flags: u32) -> i32;
        fn GetTickCount() -> u32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetLastInputInfo(info: *mut LastInput) -> i32;
    }

    /// Minimised or hidden (in the tray)
    pub fn hidden(hwnd: isize) -> bool {
        let h = hwnd as *mut c_void;
        unsafe { IsWindowVisible(h) == 0 || IsIconic(h) != 0 }
    }

    /// The heaps give their free pages back (after the pictures went)
    pub fn compact_heaps() {
        use windows_sys::Win32::System::Memory::{GetProcessHeaps, HeapCompact};
        let mut heaps = [std::ptr::null_mut(); 64];
        let n = unsafe { GetProcessHeaps(heaps.len() as u32, heaps.as_mut_ptr()) } as usize;
        for &heap in heaps.iter().take(n.min(heaps.len())) {
            unsafe { HeapCompact(heap, 0) };
        }
    }

    pub fn out_of_sight(hwnd: isize) -> bool {
        unsafe {
            let h = hwnd as *mut c_void;
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                return true;
            }
            if GetForegroundWindow() == h {
                return false;
            }
            let mut info = LastInput {
                size: std::mem::size_of::<LastInput>() as u32,
                time: 0,
            };
            GetLastInputInfo(&mut info) != 0
                && GetTickCount().wrapping_sub(info.time) >= super::IDLE_MS
        }
    }

    /// (-1, -1): empty the working set; no hard limit is set
    pub fn trim() {
        unsafe {
            SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
        }
        log::debug!("[memory] working set given back while out of sight");
    }
}

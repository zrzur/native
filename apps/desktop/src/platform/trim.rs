//! (27.0.1 RAM) Gives memory back to Windows while Zrzur is out of sight:
//! the window hidden in the tray or minimised, or behind other windows with
//! no key or mouse for a minute. Never during a call (its audio must not
//! fault pages in). The pages come back as they are touched again, so
//! nothing is lost; Task Manager's figure drops from ~80 MB to ~20-30 MB.
//! Checked every 15 s on the UI thread; trims once per time out of sight.

use std::time::Duration;

use gpui::{AnyWindowHandle, App};

/// Out of sight for this long before the trim (the window just hidden or
/// minimised may come back at once)
const SETTLE: Duration = Duration::from_secs(15);
/// Behind other windows: no input for this long
const IDLE_MS: u32 = 60_000;

pub fn start(window: AnyWindowHandle, cx: &mut App) {
    #[cfg(windows)]
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let mut trimmed = false;
        loop {
            cx.background_executor().timer(SETTLE).await;
            let away = cx.update(|cx| {
                let in_call = crate::voice::get(cx).is_some_and(|v| v.read(cx).session.channel.is_some());
                let hwnd = window.update(cx, |_, w, _| crate::overlay::win::hwnd_of(w)).unwrap_or(0);
                !in_call && hwnd != 0 && imp::out_of_sight(hwnd)
            });
            if away && !trimmed {
                trimmed = true;
                imp::trim();
            } else if !away {
                trimmed = false;
            }
        }
    })
    .detach();
    #[cfg(not(windows))]
    let _ = (window, cx);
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

    pub fn out_of_sight(hwnd: isize) -> bool {
        unsafe {
            let h = hwnd as *mut c_void;
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                return true;
            }
            if GetForegroundWindow() == h {
                return false;
            }
            let mut info = LastInput { size: std::mem::size_of::<LastInput>() as u32, time: 0 };
            GetLastInputInfo(&mut info) != 0 && GetTickCount().wrapping_sub(info.time) >= super::IDLE_MS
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
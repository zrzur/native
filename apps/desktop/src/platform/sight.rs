//! (0058) Whether a window can be seen right now: not minimised, on a
//! screen, on this virtual desktop, and not covered by a window above it.
//! Things that only change how the window looks (a running call time) skip
//! their redraw while it cannot be seen, and draw again once it can.
//!
//! "Covered" means one window above it (in the stacking order) hides all of
//! its part on the screen. It errs on the side of drawing: a window half
//! hidden by two others still counts as seen, and click-through overlays and
//! tool windows above it are not counted.

/// A rectangle in screen pixels (left, top, right, bottom)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    fn intersect(self, o: Rect) -> Option<Rect> {
        let r = Rect {
            l: self.l.max(o.l),
            t: self.t.max(o.t),
            r: self.r.min(o.r),
            b: self.b.min(o.b),
        };
        (r.l < r.r && r.t < r.b).then_some(r)
    }

    fn contains(self, o: Rect) -> bool {
        self.l <= o.l && self.t <= o.t && self.r >= o.r && self.b >= o.b
    }
}

/// The part of `window` on its screen (its work area) is wholly under one of the windows
/// `above` it; a window on no screen at all is hidden as well.
pub fn covered(window: Rect, screen: Rect, above: &[Rect]) -> bool {
    match window.intersect(screen) {
        None => true,
        Some(seen) => above.iter().any(|a| a.contains(seen)),
    }
}

/// The window cannot be seen now (minimised, hidden, on no screen, on
/// another virtual desktop, or under a window above it)
#[cfg(windows)]
pub fn out_of_view(hwnd: isize) -> bool {
    imp::out_of_view(hwnd)
}

#[cfg(not(windows))]
pub fn out_of_view(_hwnd: isize) -> bool {
    false
}

/// A timer waiting on this window keeps waiting: the window still exists and
/// cannot be seen. A closed window (its handle dead) ends the wait, so the
/// timer is never stuck on a window that is gone.
pub fn keep_waiting(hwnd: isize) -> bool {
    alive(hwnd) && out_of_view(hwnd)
}

/// The window behind this handle still exists (`IsWindow`); no handle (0,
/// or not Windows) counts as alive and never as out of view
#[cfg(windows)]
pub fn alive(hwnd: isize) -> bool {
    hwnd == 0 || imp::alive(hwnd)
}

#[cfg(not(windows))]
pub fn alive(_hwnd: isize) -> bool {
    true
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use super::Rect;

    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn IsWindow(hwnd: *mut c_void) -> i32;
        fn GetWindow(hwnd: *mut c_void, cmd: u32) -> *mut c_void;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: *mut c_void,
            attribute: u32,
            value: *mut c_void,
            size: u32,
        ) -> i32;
    }
    /// `DWMWA_CLOAKED`: on another virtual desktop (or cloaked by the shell)
    const DWMWA_CLOAKED: u32 = 14;
    const MONITOR_DEFAULTTONULL: u32 = 0;
    /// `GW_HWNDPREV`: the next window above in the stacking order
    const GW_HWNDPREV: u32 = 3;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TRANSPARENT: isize = 0x20;
    const WS_EX_TOOLWINDOW: isize = 0x80;
    /// Windows above looked at, at most (a desktop has a few hundred)
    const MAX_ABOVE: usize = 400;

    fn cloaked(h: *mut c_void) -> bool {
        let mut cloaked: u32 = 0;
        unsafe {
            DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4) == 0
                && cloaked != 0
        }
    }

    fn rect_of(h: *mut c_void) -> Option<Rect> {
        let mut r = Rect {
            l: 0,
            t: 0,
            r: 0,
            b: 0,
        };
        (unsafe { GetWindowRect(h, &mut r) } != 0).then_some(r)
    }

    pub fn alive(hwnd: isize) -> bool {
        unsafe { IsWindow(hwnd as *mut c_void) != 0 }
    }

    pub fn out_of_view(hwnd: isize) -> bool {
        let h = hwnd as *mut c_void;
        if h.is_null() {
            return false;
        }
        unsafe {
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                return true;
            }
            if cloaked(h) {
                return true;
            }
            let Some(window) = rect_of(h) else {
                return false;
            };
            let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
            if monitor.is_null() {
                return true;
            }
            let mut info = MonitorInfo {
                size: std::mem::size_of::<MonitorInfo>() as u32,
                monitor: window,
                work: window,
                flags: 0,
            };
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return false;
            }
            // the windows above, others' only, that hide what is under them
            let me = GetCurrentProcessId();
            let mut above = Vec::new();
            let mut w = GetWindow(h, GW_HWNDPREV);
            for _ in 0..MAX_ABOVE {
                if w.is_null() {
                    break;
                }
                let ex = GetWindowLongPtrW(w, GWL_EXSTYLE);
                let mut pid = 0u32;
                GetWindowThreadProcessId(w, &mut pid);
                if pid != me
                    && IsWindowVisible(w) != 0
                    && IsIconic(w) == 0
                    && ex & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW) == 0
                    && !cloaked(w)
                    && let Some(r) = rect_of(w)
                {
                    above.push(r);
                }
                w = GetWindow(w, GW_HWNDPREV);
            }
            // the work area: the taskbar hides what is under it
            super::covered(window, info.work, &above)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window that was closed: its handle is dead, `IsWindowVisible`
    /// answers 0 ("hidden"), and the wait must still end
    #[cfg(windows)]
    #[test]
    fn a_closed_window_ends_the_wait() {
        // a handle no window has (handles are multiples of 2 well below this)
        let dead: isize = 0x7fff_fff1;
        assert!(!alive(dead));
        assert!(out_of_view(dead), "a dead handle reads as hidden");
        assert!(!keep_waiting(dead));
        // no handle at all: never waits
        assert!(!keep_waiting(0));
    }

    const SCREEN: Rect = Rect {
        l: 0,
        t: 0,
        r: 1920,
        b: 1080,
    };

    #[test]
    fn covered_only_when_a_window_above_hides_all_of_it() {
        let win = Rect {
            l: 100,
            t: 100,
            r: 1300,
            b: 900,
        };
        // a maximised window in front (its frame reaches past the screen)
        assert!(covered(
            win,
            SCREEN,
            &[Rect {
                l: -8,
                t: -8,
                r: 1928,
                b: 1088
            }]
        ));
        // a smaller one in front: part of the window shows
        assert!(!covered(
            win,
            SCREEN,
            &[Rect {
                l: 0,
                t: 0,
                r: 1000,
                b: 1080
            }]
        ));
        // a small one in front, a maximised one under it: covered
        assert!(covered(
            win,
            SCREEN,
            &[
                Rect {
                    l: 1500,
                    t: 800,
                    r: 1900,
                    b: 1000
                },
                Rect {
                    l: -8,
                    t: -8,
                    r: 1928,
                    b: 1088
                }
            ]
        ));
        // nothing (of someone else) in front
        assert!(!covered(win, SCREEN, &[]));
        // half off the screen: only the part on it counts
        let edge = Rect {
            l: 1500,
            t: 100,
            r: 2500,
            b: 600,
        };
        assert!(covered(
            edge,
            SCREEN,
            &[Rect {
                l: 1400,
                t: 0,
                r: 1920,
                b: 1080
            }]
        ));
        // on no screen at all
        assert!(covered(
            Rect {
                l: 6000,
                t: 100,
                r: 7280,
                b: 960
            },
            SCREEN,
            &[]
        ));
    }
}

//! The pointer a page holds is given back here, on every way out. The engine
//! gives it back by itself; this is for when it does not (a page or an engine
//! that hangs or is gone).

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    ClipCursor, GetClipCursor, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
};

/// Why the page loses it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// a box of ours stands over the page
    Box,
    /// Escape, and the engine did not follow
    Escape,
    /// the keys went elsewhere: Alt+Tab, another part of the app
    Away,
    /// the page or its engine fell over, or did not answer
    Failed,
    /// the activity or the call is over, or the app closes
    Over,
}

/// What is asked of the system. The tests put their own in its place, so that
/// none of them touches the real mouse.
trait System {
    fn clip(&self) -> Option<RECT>;
    fn place(&self, window: isize) -> Option<RECT>;
    /// no other program is in front: what it holds is not ours to free
    fn ours_in_front(&self) -> bool;
    fn keys_to(&self, window: isize);
    fn free(&self);
}

struct Windows;

impl System for Windows {
    fn clip(&self) -> Option<RECT> {
        let mut r = RECT::default();
        unsafe { GetClipCursor(&mut r) }.is_ok().then_some(r)
    }

    fn place(&self, window: isize) -> Option<RECT> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(HWND(window as _), &mut r) }
            .is_ok()
            .then_some(r)
    }

    fn ours_in_front(&self) -> bool {
        let front = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        front.0.is_null() || pid == std::process::id()
    }

    fn keys_to(&self, window: isize) {
        super::host::focus_back(window);
    }

    fn free(&self) {
        let _ = unsafe { ClipCursor(None) };
    }
}

thread_local! {
    /// the page's window and the app's window it lies in
    static PAGE: Cell<Option<(isize, isize)>> = const { Cell::new(None) };
}

#[cfg(not(test))]
fn system<R>(f: impl FnOnce(&dyn System) -> R) -> R {
    f(&Windows)
}

#[cfg(test)]
use tests::system;

/// Which page it is about from now on
pub fn page_is(page: isize, parent: isize) {
    PAGE.set(Some((page, parent)));
}

/// Smaller on every side than the page: a screen's whole is no such thing
fn within(c: &RECT, page: &RECT) -> bool {
    c.left > page.left
        && c.top > page.top
        && c.right < page.right
        && c.bottom < page.bottom
        && c.right > c.left
        && c.bottom > c.top
}

fn holds(sys: &dyn System, page: isize) -> bool {
    sys.clip()
        .zip(sys.place(page))
        .is_some_and(|(c, p)| within(&c, &p))
}

/// The page holds the pointer: the engine keeps it inside the page's place
/// then. So this is known from the system, never by the page's word.
pub fn locked(page: isize) -> bool {
    system(|s| holds(s, page))
}

/// The page lets go of the pointer, whatever it does: without the keys it
/// cannot hold it. True if it still held it.
pub fn let_go(way: Way) -> bool {
    let Some((page, parent)) = PAGE.get() else {
        return false;
    };
    let held = system(|s| {
        // the keys are gone already, and with them the front
        let ours = way == Way::Away || s.ours_in_front();
        if !ours || !holds(s, page) {
            return false;
        }
        if way != Way::Away {
            s.keys_to(parent);
        }
        s.free();
        true
    });
    if held {
        log::info!("activity: the pointer was taken back ({way:?})");
    }
    held
}

/// The app draws: with a box of ours the pointer is the person's again
pub fn drawn(a_box: bool) {
    if a_box {
        let_go(Way::Box);
    }
}

/// The page got the keys, or lost them
pub fn keys(here: bool) {
    if !here {
        let_go(Way::Away);
    }
}

/// The page is over, whyever
pub fn over() {
    let_go(Way::Over);
    PAGE.set(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Stand {
        clip: Option<RECT>,
        other_in_front: bool,
        done: Vec<&'static str>,
    }

    thread_local! {
        static STAND: RefCell<Stand> = RefCell::default();
    }

    struct Instead;

    impl System for Instead {
        fn clip(&self) -> Option<RECT> {
            STAND.with(|s| s.borrow().clip)
        }
        fn place(&self, _: isize) -> Option<RECT> {
            Some(RECT {
                left: 100,
                top: 100,
                right: 900,
                bottom: 700,
            })
        }
        fn ours_in_front(&self) -> bool {
            STAND.with(|s| !s.borrow().other_in_front)
        }
        fn keys_to(&self, _: isize) {
            STAND.with(|s| s.borrow_mut().done.push("keys"));
        }
        fn free(&self) {
            STAND.with(|s| {
                let mut s = s.borrow_mut();
                s.clip = None;
                s.done.push("free");
            });
        }
    }

    pub(super) fn system<R>(f: impl FnOnce(&dyn System) -> R) -> R {
        f(&Instead)
    }

    /// The page holds the pointer; what was done to the system after `f`
    fn after(other_in_front: bool, f: impl FnOnce()) -> Vec<&'static str> {
        page_is(1, 2);
        STAND.set(Stand {
            clip: Some(RECT {
                left: 499,
                top: 399,
                right: 501,
                bottom: 401,
            }),
            other_in_front,
            done: vec![],
        });
        assert!(locked(1));
        f();
        STAND.take().done
    }

    #[test]
    fn every_way_out_gives_the_mouse_back() {
        assert_eq!(
            after(false, || drawn(true)),
            ["keys", "free"],
            "a box of ours"
        );
        assert_eq!(
            after(false, || drop(let_go(Way::Escape))),
            ["keys", "free"],
            "Escape, the page hangs"
        );
        assert_eq!(
            after(true, || super::super::host::note_focus(false)),
            ["free"],
            "Alt+Tab: the keys stay where they went"
        );
        for why in ["crash", "down", "memory", "flood"] {
            let (tell, mut heard) = futures::channel::mpsc::unbounded();
            assert_eq!(
                after(false, || super::super::host::stopped(&tell, why)),
                ["keys", "free"],
                "{why}"
            );
            assert!(matches!(heard.try_recv(), Ok(super::super::host::Ev::Stopped(w)) if w == why));
        }
        // the call or the activity is over; the app closes
        for wait in [false, true] {
            assert_eq!(
                after(false, || super::super::host::close(wait)),
                ["keys", "free"]
            );
        }
    }

    #[test]
    fn a_whole_screen_is_no_lock() {
        let r = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        assert!(within(&r(105, 105, 895, 595), &r(100, 100, 900, 600)));
        assert!(
            !within(&r(0, 0, 1920, 1080), &r(100, 100, 900, 600))
                && !within(&r(0, 0, 1920, 1080), &r(0, 0, 1920, 1080))
        );
    }

    #[test]
    fn nothing_is_freed_that_the_page_does_not_hold() {
        assert!(after(false, || drawn(false)).is_empty());
        assert!(after(false, || super::super::host::note_focus(true)).is_empty());
        // another program's game in front holds it
        assert!(after(true, || super::super::host::close(false)).is_empty());
        // the whole screen: nobody holds it
        let done = after(false, || {
            STAND.with(|s| {
                s.borrow_mut().clip = Some(RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                })
            });
            drawn(true);
        });
        assert!(done.is_empty());
        // no page any more
        after(false, over);
        STAND.with(|s| {
            s.borrow_mut().clip = Some(RECT {
                left: 499,
                top: 399,
                right: 501,
                bottom: 401,
            })
        });
        assert!(!let_go(Way::Box));
    }
}

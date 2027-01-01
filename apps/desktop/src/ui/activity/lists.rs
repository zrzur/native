//! The open list of a `<select>`, a date field's calendar and hints are
//! windows of their own, made by the engine: they reached over the app and
//! past its edge. Here each is brought into the page's place as it appears,
//! smaller if need be (its content scrolls), and hidden when there is none.
//! The page itself also has such a window, drawn by the engine from its start:
//! that one is left alone. Hidden, it would never draw again.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EnumWindows, GA_ROOT, GetAncestor,
    GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, OBJID_WINDOW, SW_HIDE,
    SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindowAsync, WINEVENT_OUTOFCONTEXT,
};
use windows_core::BOOL;

type Edges = (i32, i32, i32, i32);

thread_local! {
    /// The windows the engines had before their page was loaded
    static OWN: RefCell<Vec<isize>> = const { RefCell::new(vec![]) };
}

/// Smaller than this a list is of no use
const LEAST: i32 = 24;

#[derive(Debug, PartialEq, Eq)]
enum Fit {
    Stays,
    Goes(Edges),
    Hidden,
}

/// Where a list may be: inside the place, as near as it can to where it was.
fn fit(list: Edges, place: Option<Edges>) -> Fit {
    let Some((x0, y0, x1, y1)) = place.filter(|p| p.2 - p.0 >= LEAST && p.3 - p.1 >= LEAST) else {
        return Fit::Hidden;
    };
    let (w, h) = (
        (list.2 - list.0).min(x1 - x0),
        (list.3 - list.1).min(y1 - y0),
    );
    let (x, y) = (list.0.clamp(x0, x1 - w), list.1.clamp(y0, y1 - h));
    let to = (x, y, x + w, y + h);
    if to == list {
        Fit::Stays
    } else {
        Fit::Goes(to)
    }
}

fn is_list(w: HWND) -> bool {
    unsafe {
        if OWN.with_borrow(|o| o.contains(&(w.0 as isize)))
            || !IsWindowVisible(w).as_bool()
            || GetAncestor(w, GA_ROOT) != w
        {
            return false;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(w, &mut name).max(0) as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        name.starts_with("Chrome_WidgetWin") || name == "tooltips_class32"
    }
}

fn tame(w: HWND, place: Option<Edges>) {
    unsafe {
        let mut r = RECT::default();
        if !is_list(w)
            || GetWindowRect(w, &mut r).is_err()
            || r.right <= r.left
            || r.bottom <= r.top
        {
            return;
        }
        match fit((r.left, r.top, r.right, r.bottom), place) {
            Fit::Stays => {}
            Fit::Goes((x0, y0, x1, y1)) => drop(SetWindowPos(
                w,
                None,
                x0,
                y0,
                x1 - x0,
                y1 - y0,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )),
            Fit::Hidden => drop(ShowWindowAsync(w, SW_HIDE)),
        }
    }
}

unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    _: u32,
    w: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object == OBJID_WINDOW.0 && child == 0 && !w.0.is_null() {
        tame(w, super::host::place_on_screen());
    }
}

/// Looks after the windows of one engine until it is dropped
pub struct Watch {
    pid: u32,
    own: Vec<isize>,
    hooks: Cell<Vec<isize>>,
}

impl Watch {
    /// `pid`: the engine's browser process, which owns such windows. Called
    /// before its page is loaded, so nothing open yet can be a list.
    pub fn new(pid: u32) -> Self {
        let own = windows_of(pid);
        OWN.with_borrow_mut(|o| o.extend(&own));
        let hook = |e| unsafe { SetWinEventHook(e, e, None, Some(event), pid, 0, WINEVENT_OUTOFCONTEXT) }.0 as isize;
        let hooks = [hook(EVENT_OBJECT_SHOW), hook(EVENT_OBJECT_LOCATIONCHANGE)]
            .into_iter()
            .filter(|h| *h != 0)
            .collect();
        Self {
            pid,
            own,
            hooks: Cell::new(hooks),
        }
    }

    /// The page is out of sight, and what hangs on it
    pub fn hide(&self) {
        for w in windows_of(self.pid) {
            tame(HWND(w as _), None);
        }
    }
}

/// The windows of one process that hang on no other
fn windows_of(pid: u32) -> Vec<isize> {
    unsafe extern "system" fn each(w: HWND, all: LPARAM) -> BOOL {
        // SAFETY: the pair below, for as long as the call runs
        let (pid, all) = unsafe { &mut *(all.0 as *mut (u32, Vec<isize>)) };
        let mut of = 0;
        unsafe { GetWindowThreadProcessId(w, Some(&mut of)) };
        if of == *pid {
            all.push(w.0 as isize);
        }
        true.into()
    }
    let mut all = (pid, vec![]);
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    all.1
}

impl Drop for Watch {
    fn drop(&mut self) {
        OWN.with_borrow_mut(|o| o.retain(|w| !self.own.contains(w)));
        for h in self.hooks.take() {
            let _ = unsafe { UnhookWinEvent(HWINEVENTHOOK(h as _)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_stays_in_the_pages_place() {
        let place = Some((100, 100, 600, 500));
        assert_eq!(fit((120, 200, 240, 400), place), Fit::Stays);
        assert_eq!(
            fit((560, 90, 700, 300), place),
            Fit::Goes((460, 100, 600, 310))
        );
        assert_eq!(
            fit((0, 450, 2000, 1500), place),
            Fit::Goes((100, 100, 600, 500)),
            "larger than the place"
        );
        for none in [None, Some((100, 100, 110, 500))] {
            assert_eq!(fit((120, 200, 240, 400), none), Fit::Hidden);
        }
    }
}

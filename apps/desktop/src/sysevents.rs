//! (0058 A4/A5) What the system tells us, instead of looking every few
//! seconds: the window in front changed (game mode, the overlay), or the
//! screens changed (a monitor unplugged, a resolution or work area changed).
//!
//! Both come on the UI thread through its message loop: the foreground one
//! from a `SetWinEventHook` (out of context, no DLL injected), the screens
//! one from a subclass of the main window (`WM_DISPLAYCHANGE`,
//! `WM_SETTINGCHANGE` for the work area, `WM_DPICHANGED`). Listeners get a
//! message on an unbounded channel; dropping the receiver unsubscribes.

use std::cell::RefCell;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

thread_local! {
    static FOREGROUND: RefCell<Vec<UnboundedSender<()>>> = const { RefCell::new(Vec::new()) };
    static SCREENS: RefCell<Vec<UnboundedSender<()>>> = const { RefCell::new(Vec::new()) };
}

fn ring(list: &'static std::thread::LocalKey<RefCell<Vec<UnboundedSender<()>>>>) {
    list.with(|l| l.borrow_mut().retain(|tx| tx.unbounded_send(()).is_ok()));
}

/// Another window came to the front (call on the UI thread)
pub fn foreground_changes() -> UnboundedReceiver<()> {
    sys::hook_foreground();
    let (tx, rx) = unbounded();
    FOREGROUND.with(|l| l.borrow_mut().push(tx));
    rx
}

/// The screens changed, as the main window `hwnd` heard it (call on the UI
/// thread; the window is subclassed once)
pub fn screen_changes(hwnd: isize) -> UnboundedReceiver<()> {
    sys::hook_screens(hwnd);
    let (tx, rx) = unbounded();
    SCREENS.with(|l| l.borrow_mut().push(tx));
    rx
}

#[cfg(windows)]
mod sys {
    use std::cell::Cell;
    use std::ffi::c_void;

    const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
    const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
    const WINEVENT_OUTOFCONTEXT: u32 = 0;
    const WM_DISPLAYCHANGE: u32 = 0x007E;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const WM_DPICHANGED: u32 = 0x02E0;
    const SPI_SETWORKAREA: usize = 0x002F;

    type WinEventProc =
        unsafe extern "system" fn(*mut c_void, u32, *mut c_void, i32, i32, u32, u32);
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWinEventHook(
            min: u32,
            max: u32,
            module: *mut c_void,
            f: WinEventProc,
            pid: u32,
            tid: u32,
            flags: u32,
        ) -> *mut c_void;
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

    thread_local! {
        static HOOKED: Cell<bool> = const { Cell::new(false) };
        static SUBCLASSED: Cell<isize> = const { Cell::new(0) };
    }

    unsafe extern "system" fn on_event(
        _hook: *mut c_void,
        _event: u32,
        _hwnd: *mut c_void,
        _obj: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        super::ring(&super::FOREGROUND);
    }

    pub fn hook_foreground() {
        if HOOKED.with(|h| h.replace(true)) {
            return;
        }
        // the front window, and a window restored from the taskbar
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                on_event,
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            SetWinEventHook(
                EVENT_SYSTEM_MINIMIZEEND,
                EVENT_SYSTEM_MINIMIZEEND,
                std::ptr::null_mut(),
                on_event,
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }
    }

    unsafe extern "system" fn on_message(
        h: *mut c_void,
        msg: u32,
        wp: usize,
        lp: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        let r = unsafe { DefSubclassProc(h, msg, wp, lp) };
        if msg == WM_DISPLAYCHANGE
            || msg == WM_DPICHANGED
            || (msg == WM_SETTINGCHANGE && wp == SPI_SETWORKAREA)
        {
            super::ring(&super::SCREENS);
        }
        r
    }

    pub fn hook_screens(hwnd: isize) {
        if hwnd == 0 || SUBCLASSED.with(|s| s.replace(hwnd)) == hwnd {
            return;
        }
        unsafe { SetWindowSubclass(hwnd as *mut c_void, on_message, 0x5a53, 0) };
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn hook_foreground() {}
    pub fn hook_screens(_hwnd: isize) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn listeners_hear_and_gone_ones_drop() {
        let (tx, mut rx) = super::unbounded();
        let (gone, gone_rx) = super::unbounded();
        drop(gone_rx);
        super::FOREGROUND.with(|l| l.borrow_mut().extend([tx, gone]));
        super::ring(&super::FOREGROUND);
        assert!(matches!(rx.try_next(), Ok(Some(()))));
        assert_eq!(super::FOREGROUND.with(|l| l.borrow().len()), 1);
    }
}

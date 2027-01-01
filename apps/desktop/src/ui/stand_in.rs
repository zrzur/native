//! What viewers see in the place of a window that is out of the capture: a
//! calm plain card instead of a hole through which the desktop shows. It is a
//! small window of ours directly behind the hidden one and a little smaller,
//! so the person never sees it. It is not hidden from captures and holds no
//! private word (Maher 2026-12-23: viewers should not see the whole app
//! vanish).
//!
//! Plain Win32 and GDI: no GPUI window, no graphics device. It exists only
//! while `ui/stream_privacy.rs` keeps a window out. When the window moves,
//! resizes, minimises or hides, the card goes at once, before the change, and
//! returns when it has settled: it never shows beside a moving window. All
//! of it runs on the main thread, called by a message hook of that thread
//! which exists as long as a card does.

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Inside the window's edges: its round corners never uncover the card
    const INSET: i32 = 6;
    /// Longer than the system's animations of a window (ms)
    const SETTLE: u32 = 450;
    const TIMER: usize = 1;
    const BACK: u32 = 0x0018_1010;
    const TITLE: u32 = 0x00F2_EEEE;
    const LINE: u32 = 0x00A8_9A9A;

    #[repr(C)]
    struct Paint {
        dc: *mut c_void,
        erase: i32,
        rect: RECT,
        restore: i32,
        update: i32,
        reserved: [u8; 32],
    }

    // (windows-sys keeps these behind its Gdi feature)
    #[allow(clippy::upper_case_acronyms)]
    #[repr(C)]
    struct WNDCLASSW {
        style: u32,
        proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
        class_extra: i32,
        window_extra: i32,
        instance: *mut c_void,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu: *const u16,
        name: *const u16,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(class: *const WNDCLASSW) -> u16;
        fn BeginPaint(h: HWND, p: *mut Paint) -> *mut c_void;
        fn EndPaint(h: HWND, p: *const Paint) -> i32;
        fn FillRect(dc: *mut c_void, r: *const RECT, brush: *mut c_void) -> i32;
        fn DrawTextW(dc: *mut c_void, text: *const u16, n: i32, r: *mut RECT, format: u32) -> i32;
        fn UpdateWindow(h: HWND) -> i32;
        fn InvalidateRect(h: HWND, r: *const RECT, erase: i32) -> i32;
        fn GetDpiForWindow(h: HWND) -> u32;
        fn SetWinEventHook(
            from: u32,
            to: u32,
            module: *mut c_void,
            f: unsafe extern "system" fn(*mut c_void, u32, HWND, i32, i32, u32, u32),
            pid: u32,
            thread: u32,
            flags: u32,
        ) -> *mut c_void;
        fn UnhookWinEvent(hook: *mut c_void) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateSolidBrush(colour: u32) -> *mut c_void;
        fn DeleteObject(o: *mut c_void) -> i32;
        fn SelectObject(dc: *mut c_void, o: *mut c_void) -> *mut c_void;
        fn SetBkMode(dc: *mut c_void, mode: i32) -> i32;
        fn SetTextColor(dc: *mut c_void, colour: u32) -> u32;
        fn CreateFontW(
            h: i32,
            w: i32,
            e: i32,
            o: i32,
            weight: i32,
            it: u32,
            un: u32,
            st: u32,
            set: u32,
            out: u32,
            clip: u32,
            q: u32,
            pitch: u32,
            face: *const u16,
        ) -> *mut c_void;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(h: HWND, what: u32, to: *mut c_void, size: u32) -> i32;
        fn DwmSetWindowAttribute(h: HWND, what: u32, from: *const c_void, size: u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn GetCurrentProcessId() -> u32;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    struct Card {
        main: isize,
        card: isize,
        title: Vec<u16>,
        line: Vec<u16>,
        rtl: bool,
        /// hidden while the window moves: back in its place then. The timer
        /// does it, or the window's next frame: an animated page can keep
        /// the timer's messages waiting for as long as it runs
        due: Option<Instant>,
    }

    #[derive(Default)]
    struct Cards {
        all: Vec<Card>,
        /// the thread's message hook and the "other virtual desktop" events
        hooks: Option<(isize, isize)>,
    }

    thread_local! {
        static CARDS: RefCell<Cards> = RefCell::new(Cards::default());
    }

    fn card_of(main: isize) -> Option<isize> {
        CARDS.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|c| c.all.iter().find(|x| x.main == main).map(|x| x.card))
        })
    }

    fn main_of(card: isize) -> Option<isize> {
        CARDS.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|c| c.all.iter().find(|x| x.card == card).map(|x| x.main))
        })
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn show(main: isize, title: &str, line: &str, rtl: bool) {
        if main == 0 {
            return;
        }
        if card_of(main).is_some() {
            let late = CARDS.with(|c| {
                c.try_borrow().is_ok_and(|c| {
                    c.all
                        .iter()
                        .any(|x| x.main == main && x.due.is_some_and(|d| d <= Instant::now()))
                })
            });
            if late {
                // SAFETY: as below
                unsafe { place(main) };
            }
            return;
        }
        // SAFETY: plain window calls on this thread; the handles are ours
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let class = wide("ZrzurStandIn");
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.proc = Some(card_proc);
                wc.instance = module;
                wc.name = class.as_ptr();
                RegisterClassW(&wc);
            });
            let card = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module as _,
                std::ptr::null(),
            );
            if card.is_null() {
                return;
            }
            // no shadow, no animation of its own
            let (off, on) = (1i32, 1i32);
            DwmSetWindowAttribute(card, 2, &off as *const _ as _, 4); // NCRENDERING_POLICY = DISABLED
            DwmSetWindowAttribute(card, 3, &on as *const _ as _, 4); // TRANSITIONS_FORCEDISABLED
            CARDS.with(|c| {
                let mut c = c.borrow_mut();
                c.all.push(Card {
                    main,
                    card: card as isize,
                    title: wide(title),
                    line: wide(line),
                    rtl,
                    due: None,
                });
                if c.hooks.is_none() {
                    let messages = SetWindowsHookExW(
                        WH_CALLWNDPROC,
                        Some(before),
                        std::ptr::null_mut(),
                        GetCurrentThreadId(),
                    );
                    // EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED
                    let desktops = SetWinEventHook(
                        0x8017,
                        0x8018,
                        std::ptr::null_mut(),
                        cloaked,
                        GetCurrentProcessId(),
                        0,
                        0,
                    );
                    c.hooks = Some((messages as isize, desktops as isize));
                }
            });
            place(main);
        }
    }

    pub fn hide(main: isize) {
        let gone = CARDS.with(|c| {
            let mut c = c.borrow_mut();
            let at = c.all.iter().position(|x| x.main == main)?;
            let card = c.all.swap_remove(at).card;
            Some((
                card,
                if c.all.is_empty() {
                    c.hooks.take()
                } else {
                    None
                },
            ))
        });
        let Some((card, hooks)) = gone else { return };
        // SAFETY: our own window and hooks, taken off the list above
        unsafe {
            DestroyWindow(card as HWND);
            if let Some((messages, desktops)) = hooks {
                UnhookWindowsHookEx(messages as _);
                UnhookWinEvent(desktops as _);
            }
        }
    }

    fn due(main: isize, after: Option<u32>) {
        CARDS.with(|c| {
            if let Ok(mut c) = c.try_borrow_mut()
                && let Some(x) = c.all.iter_mut().find(|x| x.main == main)
            {
                x.due = after.map(|ms| Instant::now() + Duration::from_millis(ms as u64));
            }
        });
    }

    /// Directly behind its window, or nowhere while that one is not in sight
    unsafe fn place(main: isize) {
        let Some(card) = card_of(main) else { return };
        due(main, None);
        let (m, c) = (main as HWND, card as HWND);
        unsafe {
            let mut far = 0u32;
            DwmGetWindowAttribute(m, 14, &mut far as *mut _ as _, 4); // CLOAKED
            let mut r: RECT = std::mem::zeroed();
            // the frame people see (EXTENDED_FRAME_BOUNDS), without its shadow
            let known = DwmGetWindowAttribute(m, 9, &mut r as *mut _ as _, 16) == 0;
            let (w, h) = (r.right - r.left - 2 * INSET, r.bottom - r.top - 2 * INSET);
            if !known || far != 0 || IsWindowVisible(m) == 0 || IsIconic(m) != 0 || w < 40 || h < 40
            {
                ShowWindow(c, SW_HIDE);
                return;
            }
            SetWindowPos(
                c,
                m,
                r.left + INSET,
                r.top + INSET,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            );
            // drawn now, not when the thread has nothing else to do
            UpdateWindow(c);
        }
    }

    /// Before a message reaches a window of this thread
    unsafe extern "system" fn before(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: the system's CWPSTRUCT for this call
            let m = unsafe { &*(l as *const CWPSTRUCT) };
            if matches!(
                m.message,
                WM_WINDOWPOSCHANGING | WM_ENTERSIZEMOVE | WM_DESTROY
            ) && let Some(card) = card_of(m.hwnd as isize)
            {
                let card = card as HWND;
                unsafe {
                    let restack = m.message == WM_WINDOWPOSCHANGING && {
                        let p = &*(m.lParam as *const WINDOWPOS);
                        let mut r: RECT = std::mem::zeroed();
                        GetWindowRect(m.hwnd, &mut r);
                        let moves = p.flags & SWP_NOMOVE == 0 && (p.x, p.y) != (r.left, r.top);
                        let sizes = p.flags & SWP_NOSIZE == 0
                            && (p.cx, p.cy) != (r.right - r.left, r.bottom - r.top);
                        !(moves
                            || sizes
                            || p.flags & (SWP_SHOWWINDOW | SWP_HIDEWINDOW | SWP_FRAMECHANGED) != 0)
                    };
                    if !restack {
                        ShowWindow(card, SW_HIDE);
                    }
                    let wait = if restack { 10 } else { SETTLE };
                    due(m.hwnd as isize, Some(wait));
                    SetTimer(card, TIMER, wait, None);
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, w, l) }
    }

    /// The window went to another virtual desktop, or came back
    unsafe extern "system" fn cloaked(
        _: *mut c_void,
        event: u32,
        h: HWND,
        object: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        if object == 0
            && let Some(card) = card_of(h as isize)
        {
            unsafe {
                if event == 0x8017 {
                    ShowWindow(card as HWND, SW_HIDE);
                } else {
                    due(h as isize, Some(SETTLE));
                    SetTimer(card as HWND, TIMER, SETTLE, None);
                }
            }
        }
    }

    unsafe extern "system" fn card_proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            match message {
                WM_TIMER => {
                    KillTimer(h, TIMER);
                    if let Some(main) = main_of(h as isize) {
                        place(main);
                    }
                    0
                }
                WM_SIZE => {
                    InvalidateRect(h, std::ptr::null(), 0);
                    0
                }
                WM_ERASEBKGND => 1,
                WM_PAINT => {
                    let mut p: Paint = std::mem::zeroed();
                    let dc = BeginPaint(h, &mut p);
                    paint(h, dc);
                    EndPaint(h, &p);
                    0
                }
                _ => DefWindowProcW(h, message, w, l),
            }
        }
    }

    unsafe fn paint(h: HWND, dc: *mut c_void) {
        unsafe {
            let mut all: RECT = std::mem::zeroed();
            GetClientRect(h, &mut all);
            let brush = CreateSolidBrush(BACK);
            FillRect(dc, &all, brush);
            DeleteObject(brush);
            SetBkMode(dc, 1);
            let scale = GetDpiForWindow(h).max(96) as i32;
            let middle = (all.top + all.bottom) / 2;
            CARDS.with(|c| {
                let Ok(c) = c.try_borrow() else { return };
                let Some(card) = c.all.iter().find(|x| x.card == h as isize) else {
                    return;
                };
                let face = wide("Segoe UI");
                for (text, size, weight, colour, from) in [
                    (&card.title, 20, 600, TITLE, -30),
                    (&card.line, 14, 400, LINE, 4),
                ] {
                    let font = CreateFontW(
                        -size * scale / 96,
                        0,
                        0,
                        0,
                        weight,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        5,
                        0,
                        face.as_ptr(),
                    );
                    let old = SelectObject(dc, font);
                    SetTextColor(dc, colour);
                    let mut r = RECT {
                        left: 16,
                        top: middle + from * scale / 96,
                        right: all.right - 16,
                        bottom: all.bottom,
                    };
                    // DT_CENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS, DT_RTLREADING
                    DrawTextW(
                        dc,
                        text.as_ptr(),
                        -1,
                        &mut r,
                        0x1 | 0x20 | 0x800 | 0x8000 | if card.rtl { 0x2_0000 } else { 0 },
                    );
                    SelectObject(dc, old);
                    DeleteObject(font);
                }
            });
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn show(_main: isize, _title: &str, _line: &str, _rtl: bool) {}
    pub fn hide(_main: isize) {}
}

pub use imp::{hide, show};

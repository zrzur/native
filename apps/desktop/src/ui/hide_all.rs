//! Streamer mode, "nothing of Zrzur": every window of this process leaves
//! every capture, also those no page draws: the menu of the tray icon, the
//! system's file dialogs, a window in its first moment (Maher 2026-12-24).
//! `ui/stream_privacy.rs` decides when; its own windows it takes out itself,
//! frame by frame, and gets them back here untouched.
//!
//! Windows asks for each window on its own: a new one starts in the picture.
//! So while this is on, a hook on the thread that shows a window takes it out
//! before it is shown, and a small thread hears of windows made elsewhere in
//! the process (the file dialogs run on a thread of their own). Off: neither
//! exists.

use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// Is all of Zrzur hidden now? (any thread)
pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// All of Zrzur out, or back. `own`: windows that come back by the rules of
/// `stream_privacy` and not here. Main thread; the same again does nothing.
pub fn set(on: bool, own: &[isize]) {
    if ON.swap(on, Ordering::AcqRel) == on {
        return;
    }
    if on {
        imp::start();
    } else {
        imp::stop(own);
    }
}

/// `hwnd` just left the capture while it was in sight: whoever records gets
/// a new picture of its place. Without this a recorder could keep the last
/// one, with the window or its shadow in it, for as long as nothing else
/// changes there (desktop duplication hands over changed areas only, and
/// Windows does not always count a window that left as a change; seen in 1
/// of 9 and 1 of 6 tries).
pub fn wipe(hwnd: isize) {
    imp::wipe(hwnd);
}

/// While it lives, windows this thread shows are out before they are seen
pub fn thread() -> Option<Thread> {
    on().then(imp::thread).flatten().map(Thread)
}

pub struct Thread(isize);

impl Drop for Thread {
    fn drop(&mut self) {
        imp::unhook(self.0);
    }
}

#[cfg(windows)]
mod imp {
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CWPSTRUCT, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
        DispatchMessageW, EnumWindows, GA_ROOT, GetAncestor, GetClassNameW, GetMessageW,
        GetWindowDisplayAffinity, GetWindowRect, GetWindowThreadProcessId, HHOOK, IsIconic,
        IsWindow, IsWindowVisible, LWA_ALPHA, MSG, PM_NOREMOVE, PM_REMOVE, PeekMessageW,
        PostThreadMessageW, SW_SHOWNOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
        SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_CALLWNDPROC, WINDOWPOS, WM_QUIT,
        WM_SHOWWINDOW, WM_WINDOWPOSCHANGING, WS_DISABLED, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    // (windows-sys keeps this behind its Gdi feature)
    #[allow(clippy::upper_case_acronyms)]
    #[repr(C)]
    struct WNDCLASSW {
        style: u32,
        proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
        class_extra: i32,
        window_extra: i32,
        instance: *mut core::ffi::c_void,
        icon: *mut core::ffi::c_void,
        cursor: *mut core::ffi::c_void,
        background: *mut core::ffi::c_void,
        menu: *const u16,
        name: *const u16,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(class: *const WNDCLASSW) -> u16;
        fn SetWinEventHook(
            from: u32,
            to: u32,
            module: *mut core::ffi::c_void,
            f: unsafe extern "system" fn(*mut core::ffi::c_void, u32, HWND, i32, i32, u32, u32),
            pid: u32,
            thread: u32,
            flags: u32,
        ) -> *mut core::ffi::c_void;
        fn UnhookWinEvent(hook: *mut core::ffi::c_void) -> i32;
    }

    /// Windows taken out here, to be let back
    static TAKEN: Mutex<Vec<isize>> = Mutex::new(Vec::new());
    /// The thread that hears of new windows
    static WATCH: AtomicU32 = AtomicU32::new(0);

    thread_local! {
        static MAIN: Cell<isize> = const { Cell::new(0) };
    }

    fn taken() -> std::sync::MutexGuard<'static, Vec<isize>> {
        TAKEN.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take(h: HWND) {
        // (test pictures only, as in stream_privacy)
        #[cfg(debug_assertions)]
        if std::env::var_os("ZRZUR_CAST_PICTURES").is_some() {
            return;
        }
        // SAFETY: plain questions about a window; one that is gone is refused
        unsafe {
            let mut now = 0u32;
            if !super::on()
                || h.is_null()
                || GetAncestor(h, GA_ROOT) != h
                || is_wipe(h)
                || GetWindowDisplayAffinity(h, &mut now) == 0
                || now != 0
            {
                return;
            }
        }
        if crate::overlay::win::capture_hwnd(h as isize, false) {
            wipe(h as isize);
            let mut all = taken();
            // (long streams) menus and dialogs of before are gone
            if all.len() >= 32 {
                // SAFETY: as above
                all.retain(|h| unsafe { IsWindow(*h as HWND) } != 0);
            }
            all.push(h as isize);
            drop(all);
            // turned off meanwhile
            if !super::on() {
                crate::overlay::win::capture_hwnd(h as isize, true);
            }
        }
    }

    /// "ZrzurWipe", ends with 0
    const WIPE: [u16; 10] = [90, 114, 122, 117, 114, 87, 105, 112, 101, 0];
    /// How far a window's shadow reaches
    const SHADOW: i32 = 64;

    fn is_wipe(h: HWND) -> bool {
        let mut name = [0u16; 16];
        // SAFETY: the buffer's length goes with it
        let n = unsafe { GetClassNameW(h, name.as_mut_ptr(), name.len() as i32) };
        n as usize == WIPE.len() - 1 && name[..WIPE.len()] == WIPE
    }

    /// A window nobody can see (1/255 of black, clicks go through) that the
    /// capture does see comes and goes over the place: two changes for sure
    pub fn wipe(hwnd: isize) {
        // SAFETY: plain questions about a window; one that is gone is refused
        let area = unsafe {
            let mut r: RECT = std::mem::zeroed();
            if IsWindowVisible(hwnd as HWND) == 0
                || IsIconic(hwnd as HWND) != 0
                || GetWindowRect(hwnd as HWND, &mut r) == 0
            {
                return;
            }
            r
        };
        let started = std::thread::Builder::new()
            .name("wipe".into())
            .spawn(move || {
                // SAFETY: a window of this thread, made, shown and destroyed here
                unsafe {
                    static ONCE: std::sync::Once = std::sync::Once::new();
                    ONCE.call_once(|| {
                        let mut class: WNDCLASSW = std::mem::zeroed();
                        class.proc = Some(DefWindowProcW);
                        // COLOR_WINDOWTEXT + 1
                        class.background = 9usize as _;
                        class.name = WIPE.as_ptr();
                        RegisterClassW(&class);
                    });
                    let (w, tall) = (
                        area.right - area.left + 2 * SHADOW,
                        area.bottom - area.top + 2 * SHADOW,
                    );
                    let h = CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TRANSPARENT
                            | WS_EX_NOACTIVATE
                            | WS_EX_TOOLWINDOW
                            | WS_EX_TOPMOST,
                        WIPE.as_ptr(),
                        std::ptr::null(),
                        WS_POPUP | WS_DISABLED,
                        area.left - SHADOW,
                        area.top - SHADOW,
                        w,
                        tall,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                    if h.is_null() {
                        return;
                    }
                    SetLayeredWindowAttributes(h, 0, 1, LWA_ALPHA);
                    ShowWindow(h, SW_SHOWNOACTIVATE);
                    let end = std::time::Instant::now() + std::time::Duration::from_millis(120);
                    let mut m: MSG = std::mem::zeroed();
                    while std::time::Instant::now() < end {
                        while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                            DispatchMessageW(&m);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    DestroyWindow(h);
                }
            });
        if let Err(e) = started {
            log::warn!("[streamer mode] an older picture may stay in a recording: {e}");
        }
    }

    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> i32 {
        let mut pid = 0;
        // SAFETY: a window handle the system just gave
        unsafe {
            GetWindowThreadProcessId(h, &mut pid);
            if pid == GetCurrentProcessId() {
                take(h);
            }
        }
        1
    }

    /// Before a message reaches a window of the hooked thread: one that is
    /// about to be shown is taken out first
    unsafe extern "system" fn before(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: the system's CWPSTRUCT for this call
        unsafe {
            if code >= 0 {
                let m = &*(l as *const CWPSTRUCT);
                let shows = match m.message {
                    WM_SHOWWINDOW => m.wParam != 0,
                    WM_WINDOWPOSCHANGING => {
                        (*(m.lParam as *const WINDOWPOS)).flags & SWP_SHOWWINDOW != 0
                    }
                    _ => false,
                };
                if shows {
                    take(m.hwnd);
                }
            }
            CallNextHookEx(std::ptr::null_mut(), code, w, l)
        }
    }

    unsafe extern "system" fn made(
        _: *mut core::ffi::c_void,
        _: u32,
        h: HWND,
        object: i32,
        child: i32,
        _: u32,
        _: u32,
    ) {
        // the window itself, not a part of it
        if object == 0 && child == 0 {
            take(h);
        }
    }

    pub fn thread() -> Option<isize> {
        // SAFETY: a hook on this thread only, with a function of this process
        let hook = unsafe {
            SetWindowsHookExW(
                WH_CALLWNDPROC,
                Some(before),
                std::ptr::null_mut(),
                GetCurrentThreadId(),
            )
        };
        (!hook.is_null()).then_some(hook as isize)
    }

    pub fn unhook(hook: isize) {
        // SAFETY: our own hook, once
        unsafe { UnhookWindowsHookEx(hook as HHOOK) };
    }

    pub fn start() {
        MAIN.with(|m| m.set(thread().unwrap_or(0)));
        let started = std::thread::Builder::new()
            .name("hide-all".into())
            .spawn(|| {
                // SAFETY: a message loop for the events of this process's windows
                unsafe {
                    let mut m: MSG = std::mem::zeroed();
                    // (the queue exists before anyone posts to it)
                    PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    let me = GetCurrentThreadId();
                    let older = WATCH.swap(me, Ordering::AcqRel);
                    if older != 0 {
                        PostThreadMessageW(older, WM_QUIT, 0, 0);
                    }
                    // EVENT_OBJECT_CREATE to EVENT_OBJECT_SHOW, out of context
                    let hook = SetWinEventHook(
                        0x8000,
                        0x8002,
                        std::ptr::null_mut(),
                        made,
                        GetCurrentProcessId(),
                        0,
                        0,
                    );
                    // turned off before this thread was ready
                    while super::on() && GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
                        DispatchMessageW(&m);
                    }
                    UnhookWinEvent(hook);
                    let _ = WATCH.compare_exchange(me, 0, Ordering::AcqRel, Ordering::Acquire);
                }
            });
        if let Err(e) = started {
            log::warn!("[streamer mode] new windows are not watched: {e}");
        }
        // SAFETY: `each` keeps nothing
        unsafe { EnumWindows(Some(each), 0) };
    }

    pub fn stop(own: &[isize]) {
        let watch = WATCH.swap(0, Ordering::AcqRel);
        if watch != 0 {
            // SAFETY: a thread of ours; one that ended refuses it
            unsafe { PostThreadMessageW(watch, WM_QUIT, 0, 0) };
        }
        let main = MAIN.with(|m| m.replace(0));
        if main != 0 {
            unhook(main);
        }
        let all = std::mem::take(&mut *taken());
        for h in all {
            if !own.contains(&h) {
                crate::overlay::win::capture_hwnd(h, true);
            }
        }
    }
}

/// macOS: `NSWindow.sharingType`. Captures of macOS 14 and older respect
/// it; from macOS 15 the system's newer capture sees the window all the
/// same, so nothing is promised there (`stream_privacy::supported`).
#[cfg(target_os = "macos")]
mod imp {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    /// NSWindowSharingNone, NSWindowSharingReadOnly
    fn all(out: bool) {
        // SAFETY: main thread (every caller draws or changes a setting)
        unsafe {
            let main: bool = msg_send![class!(NSThread), isMainThread];
            if !main {
                return;
            }
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let windows: *mut AnyObject = msg_send![app, windows];
            let n: usize = msg_send![windows, count];
            for i in 0..n {
                let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
                let _: () = msg_send![w, setSharingType: if out { 0usize } else { 1usize }];
            }
        }
    }

    pub fn start() {
        all(true);
    }
    pub fn stop(_: &[isize]) {
        all(false);
    }
    pub fn thread() -> Option<isize> {
        all(true);
        None
    }
    pub fn unhook(_: isize) {}
    pub fn wipe(_: isize) {}
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub fn start() {}
    pub fn stop(_: &[isize]) {}
    pub fn thread() -> Option<isize> {
        None
    }
    pub fn unhook(_: isize) {}
    pub fn wipe(_: isize) {}
}

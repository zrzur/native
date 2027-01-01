//! The Windows side of the game overlay (ported from the desktop app's
//! `src-tauri/src/overlay.rs` `mod native` and Zrzur Voice's overlay):
//! window styles (click-through, topmost, no taskbar button), what is in
//! front, the screen it is on, and the overlay key (`RegisterHotKey`).
//!
//! Nothing is injected into games: the overlay is a window of its own, so
//! borderless and windowed games show it; exclusive full screen covers it.
//!
//! A few functions are declared here rather than turning on more
//! `windows-sys` features (that would rebuild every crate using it).

/// A screen area in physical pixels
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// What is in front right now
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Front {
    /// A window of another app covers its whole screen (a game)
    pub full_screen: bool,
    /// Another app's window is in front (any app)
    pub other: bool,
    /// Zrzur itself (or the overlay) is in front
    pub ours: bool,
    /// The window in front (to give the keyboard back to)
    pub hwnd: isize,
    /// Its screen
    pub area: Option<Area>,
    /// The program it belongs to
    pub pid: u32,
}

/// The overlay key: a virtual key and its modifiers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBind {
    pub vk: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// The keys the overlay can open with (the web's `OVERLAY_KEYS`, Discord's
/// first): saved value, label
pub const KEYS: [(&str, &str); 6] = [
    ("Shift+Backquote", "Shift+`"),
    ("Ctrl+Backquote", "Ctrl+`"),
    ("Alt+Backquote", "Alt+`"),
    ("Shift+F1", "Shift+F1"),
    ("Ctrl+Shift+KeyO", "Ctrl+Shift+O"),
    ("Alt+KeyZ", "Alt+Z"),
];

/// How a saved key reads ("Shift+`"); unknown keys read as the default
pub fn key_label(saved: &str) -> &'static str {
    KEYS.iter()
        .find(|(k, _)| *k == saved)
        .map(|(_, l)| *l)
        .unwrap_or(KEYS[0].1)
}

impl KeyBind {
    /// `"Ctrl+Shift+KeyO"` → the key; only the keys of [`KEYS`]
    pub fn parse(text: &str) -> Option<Self> {
        if !KEYS.iter().any(|(k, _)| *k == text) {
            return None;
        }
        let parts: Vec<&str> = text.split('+').collect();
        let (last, mods) = parts.split_last()?;
        let mut bind = KeyBind {
            vk: 0,
            ctrl: false,
            shift: false,
            alt: false,
        };
        for m in mods {
            match *m {
                "Ctrl" => bind.ctrl = true,
                "Shift" => bind.shift = true,
                "Alt" => bind.alt = true,
                _ => return None,
            }
        }
        bind.vk = match *last {
            // the key left of 1, by its place on the keyboard (scan 0x29)
            "Backquote" => backquote_vk(),
            "F1" => 0x70,
            "KeyO" => 0x4F,
            "KeyZ" => 0x5A,
            _ => 0,
        };
        (bind.vk != 0).then_some(bind)
    }
}

#[cfg(windows)]
fn backquote_vk() -> u32 {
    const MAPVK_VSC_TO_VK_EX: u32 = 3;
    unsafe { ffi::MapVirtualKeyW(0x29, MAPVK_VSC_TO_VK_EX) }
}

#[cfg(not(windows))]
fn backquote_vk() -> u32 {
    0xC0
}

#[cfg(windows)]
mod ffi {
    use std::ffi::c_void;
    #[repr(C)]
    pub struct MonitorInfo {
        pub cb_size: u32,
        pub rc_monitor: windows_sys::Win32::Foundation::RECT,
        pub rc_work: windows_sys::Win32::Foundation::RECT,
        pub flags: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn MapVirtualKeyW(code: u32, map_type: u32) -> u32;
        pub fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, vk: u32) -> i32;
        pub fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
        pub fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        pub fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
        pub fn ClientToScreen(
            hwnd: *mut c_void,
            p: *mut windows_sys::Win32::Foundation::POINT,
        ) -> i32;
        pub fn SetWindowRgn(hwnd: *mut c_void, rgn: *mut c_void, redraw: i32) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        pub fn CreateRectRgn(l: i32, t: i32, r: i32, b: i32) -> *mut c_void;
        pub fn CombineRgn(dest: *mut c_void, a: *mut c_void, b: *mut c_void, mode: i32) -> i32;
        pub fn DeleteObject(obj: *mut c_void) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        pub fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            attr: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }
}

#[cfg(windows)]
mod imp {
    use super::{Area, Front, KeyBind, ffi};
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    type Hwnd = *mut c_void;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const MOD_ALT: u32 = 1;
    const MOD_CONTROL: u32 = 2;
    const MOD_SHIFT: u32 = 4;
    const MOD_NOREPEAT: u32 = 0x4000;

    fn h(hwnd: isize) -> Hwnd {
        hwnd as Hwnd
    }

    fn monitor_area(hwnd: Hwnd) -> Option<Area> {
        unsafe {
            let monitor = ffi::MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if monitor.is_null() {
                return None;
            }
            let mut info: ffi::MonitorInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<ffi::MonitorInfo>() as u32;
            if ffi::GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            let m = info.rc_monitor;
            Some(Area {
                x: m.left,
                y: m.top,
                w: m.right - m.left,
                h: m.bottom - m.top,
            })
        }
    }

    /// The screen a window is on

    // Every call that makes Windows send messages to the overlay (moving,
    // showing, styles, focus) runs on one worker thread of its own, in
    // order. Called on the UI thread, Windows would hand the window's
    // move/resize/input to GPUI while GPUI is busy updating the app
    // ("RefCell already borrowed"); from another thread the messages wait
    // until the UI thread is free.
    /// The styles at once (they send no move or size), the frame change
    /// on the worker: the window must be layered before its first picture
    pub fn setup(hwnd: isize, layered: bool) {
        setup_now(hwnd, layered);
        super::later(move || unsafe {
            SetWindowPos(
                h(hwnd),
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
            );
        });
    }
    pub fn place(hwnd: isize, area: Area) {
        super::later(move || place_now(hwnd, area));
    }
    pub fn show(hwnd: isize, on: bool) {
        super::later(move || show_now(hwnd, on));
    }
    // Opening and closing run on the UI thread itself, from a spawned task
    // (no update going on there): the keyboard can only be taken from the
    // window's own thread, and the order matters.
    pub fn interactive(hwnd: isize, on: bool) {
        interactive_now(hwnd, on);
    }
    pub fn region(hwnd: isize, rects: Option<&[(i32, i32, i32, i32)]>) {
        let rects = rects.map(|r| r.to_vec());
        super::later(move || region_now(hwnd, rects.as_deref()));
    }
    pub fn take_focus(hwnd: isize) {
        take_focus_now(hwnd);
    }
    pub fn give_back(game: isize) {
        give_back_now(game);
    }

    pub fn area_of(hwnd: isize) -> Option<Area> {
        if hwnd == 0 || unsafe { IsWindow(h(hwnd)) } == 0 {
            return None;
        }
        monitor_area(h(hwnd))
    }

    /// The overlay window: no border, no round corners, not in the taskbar
    /// or Alt-Tab, above every other window, clicks go through, never takes
    /// the keyboard. `layered`: Windows hit-tests through see-through
    /// windows only when they are layered.
    fn setup_now(hwnd: isize, layered: bool) {
        let hwnd = h(hwnd);
        unsafe {
            const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
            const DWMWA_BORDER_COLOR: u32 = 34;
            const DWMWCP_DONOTROUND: u32 = 1;
            const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
            for (attr, value) in [
                (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND),
                (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
            ] {
                ffi::DwmSetWindowAttribute(hwnd, attr, &value as *const u32 as *const c_void, 4);
            }
            // no frame at all: GPUI's popup has a caption and a sizing border,
            // and Windows took 8 px off three sides of the drawing for them
            // and drew a light line along the top of the screen
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let frame = (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
                as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame);
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let mut want =
                (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize;
            want &= !(WS_EX_APPWINDOW as isize);
            if layered {
                want |= WS_EX_LAYERED as isize;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex & !(WS_EX_APPWINDOW as isize)) | want);
            if layered {
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            }
            // (secfix) message toasts and the chat over a game never end up
            // in a screen share or a recording of the monitor (Windows 10
            // 2004+; older systems ignore it)
            // (development builds: `ZRZUR_OVERLAY_CAPTURE=1` for test pictures)
            if !(cfg!(debug_assertions) && std::env::var_os("ZRZUR_OVERLAY_CAPTURE").is_some()) {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
        }
    }

    /// Over the whole of `area`, above the game. Posted
    /// (`SWP_ASYNCWINDOWPOS`): GPUI's window may be borrowed right now.
    fn place_now(hwnd: isize, area: Area) {
        unsafe {
            SetWindowPos(
                h(hwnd),
                HWND_TOPMOST,
                area.x,
                area.y,
                area.w,
                area.h,
                SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    fn show_now(hwnd: isize, on: bool) {
        unsafe {
            if on {
                ShowWindow(h(hwnd), SW_SHOWNOACTIVATE);
                SetWindowPos(
                    h(hwnd),
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
            } else {
                ShowWindow(h(hwnd), SW_HIDE);
            }
        }
    }

    /// Open (true): clicks and the keyboard come here. Closed: every click
    /// goes through to the game.
    fn interactive_now(hwnd: isize, on: bool) {
        let hwnd = h(hwnd);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let through = (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) as isize;
            let want = if on { ex & !through } else { ex | through };
            if want != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            }
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    /// Only these parts of the window (physical pixels, window-relative)
    /// take part at all; `None`: the whole window
    fn region_now(hwnd: isize, rects: Option<&[(i32, i32, i32, i32)]>) {
        unsafe {
            let Some(rects) = rects else {
                ffi::SetWindowRgn(h(hwnd), std::ptr::null_mut(), 1);
                return;
            };
            let all = ffi::CreateRectRgn(0, 0, 0, 0);
            for (x, y, w, hh) in rects {
                let r = ffi::CreateRectRgn(*x, *y, x + w, y + hh);
                ffi::CombineRgn(all, all, r, 2 /* RGN_OR */);
                ffi::DeleteObject(r);
            }
            // the window owns the region from now on
            ffi::SetWindowRgn(h(hwnd), all, 1);
        }
    }

    /// Take the keyboard from the game (allowed: the key's thread called
    /// `AllowSetForegroundWindow`)
    fn take_focus_now(hwnd: isize) {
        let hwnd = h(hwnd);
        unsafe {
            if GetForegroundWindow() == hwnd {
                return;
            }
            let fg = GetForegroundWindow();
            let other = GetWindowThreadProcessId(fg, std::ptr::null_mut());
            let me = GetCurrentThreadId();
            let attached = other != 0 && other != me && AttachThreadInput(me, other, 1) != 0;
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            if attached {
                AttachThreadInput(me, other, 0);
            }
        }
    }

    /// The keyboard back to the game
    fn give_back_now(game: isize) {
        if game == 0 {
            return;
        }
        unsafe {
            if IsWindow(h(game)) != 0 {
                SetForegroundWindow(h(game));
            }
        }
    }

    /// Closed, with the pointer over a message: only the clicks come here
    /// (never the keyboard). The pointer elsewhere: they go to the game.
    pub fn clicks(hwnd: isize, on: bool) {
        let hwnd = h(hwnd);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT as isize;
            let want = if on { ex & !through } else { ex | through };
            if want != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            }
        }
    }

    /// Where the mouse pointer is; `None` while it is hidden (a game that
    /// looks around with the mouse hides it)
    pub fn pointer() -> Option<(i32, i32)> {
        unsafe {
            let mut c: CURSORINFO = std::mem::zeroed();
            c.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
            (GetCursorInfo(&mut c) != 0 && c.flags & CURSOR_SHOWING != 0)
                .then_some((c.ptScreenPos.x, c.ptScreenPos.y))
        }
    }

    /// The inside of a window (a game played in one), without its frame
    pub fn inside_of(hwnd: isize) -> Option<Area> {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if hwnd == 0 || GetClientRect(h(hwnd), &mut r) == 0 {
                return None;
            }
            let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            ffi::ClientToScreen(h(hwnd), &mut p);
            Some(Area {
                x: p.x,
                y: p.y,
                w: r.right,
                h: r.bottom,
            })
        }
    }

    /// The window still exists
    pub fn alive(hwnd: isize) -> bool {
        hwnd != 0 && unsafe { IsWindow(h(hwnd)) != 0 }
    }

    /// The picture of a program file, 64 px, BGRA, not multiplied by its
    /// alpha. `None`: no picture, or an old one without see-through parts.
    pub fn program_icon(path: &str) -> Option<(u32, Vec<u8>)> {
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            DI_NORMAL, DestroyIcon, DrawIconEx, HICON, PrivateExtractIconsW,
        };
        const SIDE: i32 = 64;
        let mut file = [0u16; 260];
        let wide: Vec<u16> = path.encode_utf16().collect();
        if wide.len() >= file.len() {
            return None;
        }
        file[..wide.len()].copy_from_slice(&wide);
        unsafe {
            let mut icons = [HICON::default()];
            let n = PrivateExtractIconsW(&file, 0, SIDE, SIDE, Some(&mut icons), None, 0);
            if n == 0 || n == u32::MAX || icons[0].is_invalid() {
                return None;
            }
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: SIDE,
                    biHeight: -SIDE,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let mut out = None;
            if let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(dc, HGDIOBJ(bmp.0));
                if DrawIconEx(dc, 0, 0, icons[0], SIDE, SIDE, 0, None, DI_NORMAL).is_ok()
                    && !bits.is_null()
                {
                    let mut px =
                        std::slice::from_raw_parts(bits as *const u8, (SIDE * SIDE * 4) as usize)
                            .to_vec();
                    if px.chunks_exact(4).any(|p| p[3] != 0) {
                        for p in px.chunks_exact_mut(4) {
                            let a = p[3] as u32;
                            if a > 0 && a < 255 {
                                for c in &mut p[..3] {
                                    *c = (*c as u32 * 255 / a).min(255) as u8;
                                }
                            }
                        }
                        out = Some((SIDE as u32, px));
                    }
                }
                SelectObject(dc, old);
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
            let _ = DeleteDC(dc);
            let _ = DestroyIcon(icons[0]);
            out
        }
    }

    /// Visible and not minimised
    pub fn visible(hwnd: isize) -> bool {
        hwnd != 0 && unsafe { IsWindowVisible(h(hwnd)) != 0 && IsIconic(h(hwnd)) == 0 }
    }

    pub fn front() -> Front {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || fg == GetShellWindow() || fg == GetDesktopWindow() {
                return Front::default();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            if pid == GetCurrentProcessId() {
                return Front {
                    ours: true,
                    hwnd: fg as isize,
                    area: monitor_area(fg),
                    ..Default::default()
                };
            }
            // the desktop behind the icons, the taskbar
            let mut class = [0u16; 32];
            let n = GetClassNameW(fg, class.as_mut_ptr(), class.len() as i32);
            let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
            if matches!(
                class.as_str(),
                "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return Front::default();
            }
            let Some(area) = monitor_area(fg) else {
                return Front::default();
            };
            let mut r: RECT = std::mem::zeroed();
            // a maximised app with a title bar (a browser, this chat app)
            // also covers the screen when the taskbar hides itself: not a game
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            let app_window = IsZoomed(fg) != 0 && style & WS_CAPTION == WS_CAPTION;
            let full_screen = !app_window
                && GetWindowRect(fg, &mut r) != 0
                && r.left <= area.x
                && r.top <= area.y
                && r.right >= area.x + area.w
                && r.bottom >= area.y + area.h;
            Front {
                full_screen,
                other: true,
                ours: false,
                hwnd: fg as isize,
                area: Some(area),
                pid,
            }
        }
    }

    /// The overlay key, held for the whole system on a thread of its own.
    /// Dropped: the key is let go.
    pub struct HotKey {
        thread: u32,
        join: Option<std::thread::JoinHandle<()>>,
    }

    impl HotKey {
        pub fn start(key: KeyBind, on_press: impl Fn() + Send + 'static) -> Option<HotKey> {
            let mut mods = MOD_NOREPEAT;
            if key.ctrl {
                mods |= MOD_CONTROL;
            }
            if key.shift {
                mods |= MOD_SHIFT;
            }
            if key.alt {
                mods |= MOD_ALT;
            }
            let (tx, rx) = std::sync::mpsc::channel::<Option<u32>>();
            let join = std::thread::Builder::new()
                .name("overlay-key".into())
                .spawn(move || unsafe {
                    // the key belongs to this thread's message queue
                    if ffi::RegisterHotKey(std::ptr::null_mut(), 1, mods, key.vk) == 0 {
                        log::info!("overlay: the key is taken by another app");
                        let _ = tx.send(None);
                        return;
                    }
                    let _ = tx.send(Some(GetCurrentThreadId()));
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        if msg.message == WM_HOTKEY {
                            // this thread got the key: it may let the
                            // overlay come forward over the game
                            AllowSetForegroundWindow(ASFW_ANY);
                            on_press();
                        }
                    }
                    ffi::UnregisterHotKey(std::ptr::null_mut(), 1);
                })
                .ok()?;
            let thread = rx.recv().ok().flatten()?;
            Some(HotKey {
                thread,
                join: Some(join),
            })
        }

        /// Let go now: when this returns the key can be taken again
        pub fn end(mut self) {
            let join = self.join.take();
            drop(self);
            if let Some(j) = join {
                let _ = j.join();
            }
        }
    }

    impl Drop for HotKey {
        fn drop(&mut self) {
            unsafe {
                PostThreadMessageW(self.thread, WM_QUIT, 0, 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Area, Front, KeyBind};
    pub fn area_of(_hwnd: isize) -> Option<Area> {
        None
    }
    pub fn setup(_hwnd: isize, _layered: bool) {}
    pub fn place(_hwnd: isize, _area: Area) {}
    pub fn show(_hwnd: isize, _on: bool) {}
    pub fn interactive(_hwnd: isize, _on: bool) {}
    pub fn region(_hwnd: isize, _rects: Option<&[(i32, i32, i32, i32)]>) {}
    pub fn take_focus(_hwnd: isize) {}
    pub fn give_back(_game: isize) {}
    pub fn clicks(_hwnd: isize, _on: bool) {}
    pub fn pointer() -> Option<(i32, i32)> {
        None
    }
    pub fn inside_of(_hwnd: isize) -> Option<Area> {
        None
    }
    pub fn alive(_hwnd: isize) -> bool {
        false
    }
    pub fn program_icon(_path: &str) -> Option<(u32, Vec<u8>)> {
        None
    }
    pub fn visible(_hwnd: isize) -> bool {
        false
    }
    pub fn front() -> Front {
        Front::default()
    }
    pub struct HotKey;
    impl HotKey {
        pub fn start(_key: KeyBind, _on_press: impl Fn() + Send + 'static) -> Option<HotKey> {
            None
        }
        pub fn end(self) {}
    }
}

pub use imp::*;

/// Run `f` on the overlay's Win32 worker thread (in call order). Also for
/// the main window's hide/show from the tray (desktop/tray.rs).
pub fn later(f: impl FnOnce() + Send + 'static) {
    use std::sync::Mutex;
    use std::sync::mpsc::{Sender, channel};
    type Job = Box<dyn FnOnce() + Send>;
    static WORKER: Mutex<Option<Sender<Job>>> = Mutex::new(None);
    let mut w = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if w.is_none() {
        let (tx, rx) = channel::<Job>();
        let spawned = std::thread::Builder::new()
            .name("overlay-win32".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job();
                }
            });
        if spawned.is_err() {
            drop(w);
            f();
            return;
        }
        *w = Some(tx);
    }
    if let Some(tx) = w.as_ref() {
        let _ = tx.send(Box::new(f));
    }
}

/// The native window handle of a GPUI window (0 when unknown)
pub fn hwnd_of(window: &gpui::Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        #[cfg(windows)]
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Lets the window `hwnd` into screen shares and recordings (`allow`) or
/// keeps it out (Windows 10 2004+; what is behind it shows instead). False:
/// the system did not do it. Who decides: `ui/stream_privacy.rs`.
pub fn capture_hwnd(hwnd: isize, allow: bool) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
        };
        // SAFETY: a top-level window handle of this process; a stale one is refused by the call
        unsafe {
            // older: a black window in the capture, nothing of what is on it
            let out = if crate::ui::stream_privacy::supported() {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_MONITOR
            };
            SetWindowDisplayAffinity(hwnd as _, if allow { WDA_NONE } else { out }) != 0
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, allow);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_and_named() {
        let k = KeyBind::parse("Ctrl+Shift+KeyO").unwrap();
        assert!(k.ctrl && k.shift && !k.alt && k.vk == 0x4F);
        assert_eq!(key_label("Alt+KeyZ"), "Alt+Z");
        assert_eq!(key_label("nonsense"), "Shift+`");
        assert!(KeyBind::parse("Ctrl+KeyQ").is_none());
    }
}

/// `on`: the window draws its own corners and Windows draws no line around
/// it (Zrzur Voice's arrow at the edge); else round again as [`round_corners`]
pub fn own_shape(hwnd: isize, on: bool) {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        const CORNERS: u32 = 33;
        const BORDER: u32 = 34;
        let (corners, border): (u32, u32) = if on {
            (1, 0xFFFF_FFFE)
        } else {
            (2, 0xFFFF_FFFF)
        };
        if hwnd != 0 {
            for (attr, value) in [(CORNERS, corners), (BORDER, border)] {
                ffi::DwmSetWindowAttribute(
                    hwnd as *mut c_void,
                    attr,
                    &value as *const u32 as *const c_void,
                    4,
                );
            }
            // no system frame meanwhile: it showed as a light line in the
            // see-through corners. Its own frame comes back afterwards
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION,
                WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
            };
            static FRAME: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
            let all = (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
                as isize;
            let style = GetWindowLongPtrW(hwnd as _, GWL_STYLE);
            let next = if on {
                if style & all != 0 {
                    FRAME.store(style & all, std::sync::atomic::Ordering::Relaxed);
                }
                style & !all
            } else {
                style | FRAME.swap(0, std::sync::atomic::Ordering::Relaxed)
            };
            if next != style {
                SetWindowLongPtrW(hwnd as _, GWL_STYLE, next);
                SetWindowPos(
                    hwnd as _,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (hwnd, on);
}

/// (lane detailA) The main window's corners: round on Windows 11, as the
/// system's own windows (`DWMWA_WINDOW_CORNER_PREFERENCE` = `DWMWCP_ROUND`).
/// The window manager clips the whole window, so every edge follows the
/// curve; a maximised window is drawn square by Windows itself. Older
/// Windows ignore the attribute.
pub fn round_corners(hwnd: isize) {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWCP_ROUND: u32 = 2;
        if hwnd != 0 {
            ffi::DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &DWMWCP_ROUND as *const u32 as *const c_void,
                4,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

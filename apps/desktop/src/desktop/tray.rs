//! The tray icon next to the clock (the Tauri app's `tray.rs` and
//! `badge.rs`): click it to open Zrzur; its menu has Open Zrzur, Mute,
//! Deafen and Exit; its tooltip and a red dot on the icon show the unread
//! count (the web's `Sidebar.tsx` badge: unread conversations, friend
//! requests and mentions in servers). With "Keep running when the window is
//! closed", closing the window hides it here instead of quitting.
//!
//! Windows: `Shell_NotifyIconW` on a thread of its own with a message-only
//! window; the menu is `TrackPopupMenu`. Nothing is drawn per frame: the
//! icon changes only when the count does.

use std::sync::Mutex;

use futures::StreamExt as _;
use gpui::{AnyWindowHandle, App, AsyncApp, Entity};
use zrzur_i18n::t;

use crate::state::AppState;

/// What the tray thread shows (set from the app, read on the thread)
#[derive(Clone, Default)]
struct Shown {
    unread: usize,
    open: String,
    mute: String,
    deafen: String,
    exit: String,
    /// streamer mode is on: said in the tooltip
    streaming: Option<String>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// What the person picked in the tray
#[derive(Clone, Copy, Debug)]
enum Cmd {
    Open,
    Mute,
    Deafen,
    Exit,
}

/// The unread count of the badge (`Sidebar.tsx` `badgeCount`): unread
/// conversations and mentions in server channels, muted ones left out
/// (`isMuted` for conversations, `isChannelMuted` for server channels, as
/// the web does), plus incoming friend requests
pub(crate) fn badge_count(s: &AppState) -> usize {
    use zrzur_core::models::{Channel, RelationshipStatus};
    use zrzur_logic::state::notification_options::ChannelRef;
    let store = &s.store;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let stores = crate::logic::stores().lock();
    let mutes = &stores.notifications;
    let conversations = store
        .channels
        .iter()
        .filter(|(id, c)| {
            let kind = match c {
                Channel::DirectMessage { active: true, .. } => "DirectMessage",
                Channel::Group { .. } => "Group",
                _ => return false,
            };
            let ch = ChannelRef {
                id: id.as_str(),
                channel_type: kind,
                server_id: None,
                parent_id: None,
            };
            store.is_unread(id) && !mutes.is_muted_channel(&ch, now)
        })
        .count();
    let requests = store
        .users
        .values()
        .filter(|u| matches!(u.relationship, RelationshipStatus::Incoming))
        .count();
    let mentions: usize = store
        .channels
        .iter()
        .filter(|(id, c)| {
            matches!(c, Channel::TextChannel { .. }) && !mutes.is_channel_muted(id, now)
        })
        .map(|(id, _)| store.mention_count(id))
        .sum();
    conversations + requests + mentions
}

/// (all of Zrzur hidden from viewers: the icon beside the clock is in their
/// picture, so it looks as always and says nothing)
fn labels(unread: usize) -> Shown {
    Shown {
        unread,
        open: t("Open Zrzur").into_owned(),
        mute: t("Mute").into_owned(),
        deafen: t("Deafen").into_owned(),
        exit: t("Exit").into_owned(),
        streaming: crate::ui::voice::streamer::on().then(|| t("Streamer mode").into_owned()),
    }
}

/// Streamer mode went on or off: the tooltip says so
pub fn refresh() {
    if let Some(s) = SHOWN.lock().unwrap().as_mut() {
        *s = labels(s.unread);
    }
    imp::refresh();
}

/// (lane xplat) Where the tray exists: Windows (`Shell_NotifyIconW`) and
/// Linux (StatusNotifierItem over D-Bus: KDE, GNOME with the AppIndicator
/// extension, Xfce, Cinnamon…). A Mac has the Dock and the menu bar instead
/// (`desktop/mac.rs`).
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));

/// Into the tray: hidden on Windows; minimised elsewhere (GPUI has no
/// "hide this window" on Linux, and Wayland cannot bring back a hidden one)
fn hide_window(w: &mut gpui::Window) {
    #[cfg(windows)]
    imp::hide(crate::overlay::win::hwnd_of(w));
    #[cfg(not(windows))]
    w.minimize_window();
}

/// After the main window opened (main.rs): the icon, the close-to-tray
/// rule, the badge, and "Start in the tray"
pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    if !SUPPORTED {
        return;
    }
    *SHOWN.lock().unwrap() = Some(labels(0));
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Cmd>();
    imp::spawn(tx);

    // closing hides the window while "Keep running when the window is
    // closed" is on (read at each close: the page can change it)
    let _ = window.update(cx, |_, w, cx| {
        crate::ui::frame::on_close(w, cx, |w, _| {
            if super::load().minimise_to_tray {
                hide_window(w);
                false
            } else {
                true
            }
        });
        if super::start_hidden() {
            hide_window(w);
        }
    });

    // the badge follows the app state (only a changed count reaches the icon)
    let mut last = usize::MAX;
    cx.observe(&state, move |state, cx| {
        let n = badge_count(state.read(cx));
        if n != last {
            last = n;
            if let Some(s) = SHOWN.lock().unwrap().as_mut() {
                *s = labels(n);
            }
            imp::refresh();
        }
    })
    .detach();

    let st = state.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(cmd) = rx.next().await {
            let _ = cx.update(|cx| match cmd {
                Cmd::Open => show(window, cx),
                Cmd::Mute => crate::voice::toggle_mute(&st, cx),
                Cmd::Deafen => crate::voice::toggle_deafen(&st, cx),
                Cmd::Exit => {
                    imp::remove();
                    cx.quit()
                }
            });
        }
    })
    .detach();
}

/// Development command `cast menu <x> <y>`: the icon's menu, there
#[cfg(debug_assertions)]
pub fn dev_menu(at: &str) {
    #[cfg(windows)]
    imp::dev_menu(at);
    let _ = at;
}

/// The window back from the tray, in front
pub fn show(window: AnyWindowHandle, cx: &mut App) {
    // shown and brought forward on the Win32 worker (tray.rs imp::show)
    #[cfg(windows)]
    let _ = window.update(cx, |_, w, _| imp::show(crate::overlay::win::hwnd_of(w)));
    crate::ui::stream_privacy::shown_again();
    // a Mac app hidden by its Close button comes back first
    #[cfg(target_os = "macos")]
    cx.activate(true);
    #[cfg(not(windows))]
    let _ = window.update(cx, |_, w, _| w.activate_window());
}

#[cfg(windows)]
mod imp {
    use super::{Cmd, SHOWN};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_TRAY: u32 = WM_APP + 1;
    const WM_REFRESH: u32 = WM_APP + 2;
    const ID_OPEN: usize = 1;
    const ID_MUTE: usize = 2;
    const ID_DEAFEN: usize = 3;
    const ID_EXIT: usize = 4;

    static HWND_TRAY: AtomicIsize = AtomicIsize::new(0);
    static TX: std::sync::OnceLock<futures::channel::mpsc::UnboundedSender<Cmd>> =
        std::sync::OnceLock::new();
    static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static ICONS: std::sync::Mutex<(isize, isize)> = std::sync::Mutex::new((0, 0));

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_ppm: i32,
        y_ppm: i32,
        clr_used: u32,
        clr_important: u32,
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateDIBSection(
            dc: *mut c_void,
            info: *const BitmapInfoHeader,
            usage: u32,
            bits: *mut *mut c_void,
            section: *mut c_void,
            offset: u32,
        ) -> *mut c_void;
        fn CreateBitmap(w: i32, h: i32, planes: u32, bits: u32, data: *const c_void)
        -> *mut c_void;
        fn DeleteObject(obj: *mut c_void) -> i32;
        fn GetDIBits(
            dc: *mut c_void,
            bmp: *mut c_void,
            start: u32,
            lines: u32,
            bits: *mut c_void,
            info: *mut BitmapInfoHeader,
            usage: u32,
        ) -> i32;
        fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
        fn DeleteDC(dc: *mut c_void) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    // (these need more `windows-sys` features than the app turns on)
    #[repr(C)]
    #[allow(non_snake_case)]
    struct ICONINFO {
        fIcon: i32,
        xHotspot: u32,
        yHotspot: u32,
        hbmMask: *mut c_void,
        hbmColor: *mut c_void,
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct WNDCLASSW {
        style: u32,
        lpfnWndProc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: *mut c_void,
        hIcon: *mut c_void,
        hCursor: *mut c_void,
        hbrBackground: *mut c_void,
        lpszMenuName: *const u16,
        lpszClassName: *const u16,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetIconInfo(icon: HICON, info: *mut ICONINFO) -> i32;
        fn CreateIconIndirect(info: *const ICONINFO) -> HICON;
        fn RegisterClassW(class: *const WNDCLASSW) -> u16;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The app's icon (resource 1, as GPUI loads it), small
    unsafe fn app_icon() -> HICON {
        unsafe {
            let cx = GetSystemMetrics(SM_CXSMICON);
            let cy = GetSystemMetrics(SM_CYSMICON);
            LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                1 as *const u16,
                IMAGE_ICON,
                cx,
                cy,
                LR_DEFAULTCOLOR,
            ) as HICON
        }
    }

    /// The icon with a pink dot at its bottom corner (unread)
    unsafe fn dotted(base: HICON) -> HICON {
        unsafe {
            let mut info: ICONINFO = std::mem::zeroed();
            if base.is_null() || GetIconInfo(base, &mut info) == 0 || info.hbmColor.is_null() {
                return base;
            }
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut head: BitmapInfoHeader = std::mem::zeroed();
            head.size = std::mem::size_of::<BitmapInfoHeader>() as u32;
            GetDIBits(
                dc,
                info.hbmColor as _,
                0,
                0,
                std::ptr::null_mut(),
                &mut head,
                0,
            );
            let (w, h) = (head.width, head.height.abs());
            let mut out = base;
            if w > 0 && h > 0 {
                head.height = -h;
                head.bit_count = 32;
                head.compression = 0;
                let mut px = vec![0u32; (w * h) as usize];
                if GetDIBits(
                    dc,
                    info.hbmColor as _,
                    0,
                    h as u32,
                    px.as_mut_ptr() as _,
                    &mut head,
                    0,
                ) != 0
                {
                    // (lane icons) the desktop app's dot (repos/desktop
                    // badge.rs `with_dot`): a ring cut clear around a pink
                    // (#E2195B) dot in the lower right, smooth edges
                    let s = w as f32;
                    let r = s * 0.22;
                    let c = s - r - s * 0.04;
                    let cover = |x: i32, y: i32, rad: f32| {
                        let mut n = 0;
                        for sy in 0..4 {
                            for sx in 0..4 {
                                let dx = x as f32 + (sx as f32 + 0.5) / 4.0 - c;
                                let dy = y as f32 + (sy as f32 + 0.5) / 4.0 - c;
                                if dx * dx + dy * dy <= rad * rad {
                                    n += 1;
                                }
                            }
                        }
                        n as f32 / 16.0
                    };
                    for y in 0..h {
                        for x in 0..w {
                            let i = (y * w + x) as usize;
                            let p = px[i];
                            let cut = cover(x, y, r + s * 0.06);
                            let mut a = ((p >> 24) & 0xFF) as f32 / 255.0 * (1.0 - cut);
                            let mut rgb = [
                                ((p >> 16) & 0xFF) as f32,
                                ((p >> 8) & 0xFF) as f32,
                                (p & 0xFF) as f32,
                            ];
                            let k = cover(x, y, r);
                            if k > 0.0 {
                                let out = k + a * (1.0 - k);
                                for (ch, src) in rgb.iter_mut().zip([226.0f32, 25.0, 91.0]) {
                                    *ch = (src * k + *ch * a * (1.0 - k)) / out.max(f32::EPSILON);
                                }
                                a = out;
                            }
                            px[i] = ((a * 255.0).round() as u32) << 24
                                | (rgb[0].round() as u32) << 16
                                | (rgb[1].round() as u32) << 8
                                | rgb[2].round() as u32;
                        }
                    }
                    let mut bits: *mut c_void = std::ptr::null_mut();
                    let color = CreateDIBSection(dc, &head, 0, &mut bits, std::ptr::null_mut(), 0);
                    if !color.is_null() && !bits.is_null() {
                        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
                        let mask = CreateBitmap(w, h, 1, 1, std::ptr::null());
                        let made = ICONINFO {
                            fIcon: 1,
                            xHotspot: 0,
                            yHotspot: 0,
                            hbmMask: mask,
                            hbmColor: color,
                        };
                        let icon = CreateIconIndirect(&made);
                        if !icon.is_null() {
                            out = icon;
                        }
                        DeleteObject(mask);
                        DeleteObject(color);
                    }
                }
            }
            DeleteDC(dc);
            DeleteObject(info.hbmColor as _);
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask as _);
            }
            out
        }
    }

    unsafe fn notify(hwnd: HWND, op: u32) {
        unsafe {
            let shown = SHOWN.lock().unwrap().clone().unwrap_or_default();
            let hidden = crate::ui::hide_all::on();
            let unread = if hidden { 0 } else { shown.unread };
            let (plain, dot) = *ICONS.lock().unwrap();
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = hwnd;
            data.uID = 1;
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = WM_TRAY;
            data.hIcon = (if unread > 0 && dot != 0 { dot } else { plain }) as HICON;
            // the count reads left to right in every language
            let tip = if unread > 0 {
                format!("Zrzur (\u{2066}{unread}\u{2069})")
            } else {
                "Zrzur".to_owned()
            };
            let tip = shown
                .streaming
                .iter()
                .filter(|_| !hidden)
                .fold(tip, |tip, s| format!("{tip}\n{s}"));
            for (i, c) in tip.encode_utf16().take(data.szTip.len() - 1).enumerate() {
                data.szTip[i] = c;
            }
            Shell_NotifyIconW(op, &data);
        }
    }

    unsafe fn menu(hwnd: HWND) {
        unsafe {
            // the words in the app's language now (it may have changed)
            let unread = SHOWN
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.unread)
                .unwrap_or(0);
            let shown = super::labels(unread);
            let m = CreatePopupMenu();
            for (id, label) in [
                (ID_OPEN, &shown.open),
                (ID_MUTE, &shown.mute),
                (ID_DEAFEN, &shown.deafen),
            ] {
                AppendMenuW(m, MF_STRING, id, wide(label).as_ptr());
            }
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(m, MF_STRING, ID_EXIT, wide(&shown.exit).as_ptr());
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            #[cfg(debug_assertions)]
            if let Some((x, y)) = DEV_AT.lock().unwrap().take() {
                (pt.x, pt.y) = (x, y);
            }
            // the menu closes when clicked elsewhere only if its window is in front
            SetForegroundWindow(hwnd);
            let rtl = zrzur_i18n::locale().is_rtl();
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | if rtl { TPM_LAYOUTRTL } else { 0 };
            // the menu is a window of its own
            let _out = crate::ui::hide_all::thread();
            let picked = TrackPopupMenu(m, flags, pt.x, pt.y, 0, hwnd, std::ptr::null()) as usize;
            DestroyMenu(m);
            let cmd = match picked {
                ID_OPEN => Some(Cmd::Open),
                ID_MUTE => Some(Cmd::Mute),
                ID_DEAFEN => Some(Cmd::Deafen),
                ID_EXIT => Some(Cmd::Exit),
                _ => None,
            };
            if let (Some(cmd), Some(tx)) = (cmd, TX.get()) {
                let _ = tx.unbounded_send(cmd);
            }
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_TRAY {
                match lp as u32 {
                    WM_LBUTTONUP => {
                        if let Some(tx) = TX.get() {
                            let _ = tx.unbounded_send(Cmd::Open);
                        }
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            if msg == WM_REFRESH {
                notify(hwnd, NIM_MODIFY);
                return 0;
            }
            // Explorer started again: the icon must be added again
            if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
                notify(hwnd, NIM_ADD);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    #[cfg(debug_assertions)]
    static DEV_AT: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);

    #[cfg(debug_assertions)]
    pub fn dev_menu(at: &str) {
        *DEV_AT.lock().unwrap() = at
            .split_once(' ')
            .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
        // SAFETY: a message to our own window
        unsafe {
            PostMessageW(
                HWND_TRAY.load(Ordering::Relaxed) as HWND,
                WM_TRAY,
                0,
                WM_RBUTTONUP as LPARAM,
            )
        };
    }

    pub fn spawn(tx: futures::channel::mpsc::UnboundedSender<Cmd>) {
        let _ = TX.set(tx);
        let _ = std::thread::Builder::new()
            .name("zrzur-tray".into())
            .spawn(|| unsafe {
                let class = wide("ZrzurNativeTray");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: GetModuleHandleW(std::ptr::null()) as _,
                    lpszClassName: class.as_ptr(),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
                TASKBAR_CREATED.store(
                    RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                    Ordering::Relaxed,
                );
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    wc.hInstance,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    log::warn!("tray: no window");
                    return;
                }
                let plain = app_icon();
                *ICONS.lock().unwrap() = (plain as isize, dotted(plain) as isize);
                HWND_TRAY.store(hwnd as isize, Ordering::Relaxed);
                notify(hwnd, NIM_ADD);
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            });
    }

    pub fn refresh() {
        let h = HWND_TRAY.load(Ordering::Relaxed);
        if h != 0 {
            unsafe { PostMessageW(h as HWND, WM_REFRESH, 0, 0) };
        }
    }

    pub fn remove() {
        let h = HWND_TRAY.load(Ordering::Relaxed);
        if h != 0 {
            unsafe { notify(h as HWND, NIM_DELETE) };
        }
    }

    /// Hidden from another thread: GPUI may be in the middle of an update
    /// (the close handler is), and ShowWindow sends the window messages
    pub fn hide(hwnd: isize) {
        if hwnd != 0 {
            crate::overlay::win::later(move || unsafe {
                ShowWindow(hwnd as HWND, SW_HIDE);
            });
        }
    }

    pub fn show(hwnd: isize) {
        if hwnd != 0 {
            crate::overlay::win::later(move || unsafe {
                if IsIconic(hwnd as HWND) != 0 {
                    ShowWindow(hwnd as HWND, SW_RESTORE);
                } else {
                    ShowWindow(hwnd as HWND, SW_SHOW);
                }
                SetForegroundWindow(hwnd as HWND);
            });
        }
    }
}

/// (lane xplat) Linux: a StatusNotifierItem (ksni, on its own thread);
/// the same menu, tooltip and red dot as on Windows
#[cfg(target_os = "linux")]
mod imp {
    use super::{Cmd, SHOWN};
    use futures::channel::mpsc::UnboundedSender;
    use ksni::blocking::{Handle, TrayMethods as _};
    use std::sync::{Mutex, OnceLock};

    const ICON_PNG: &[u8] = include_bytes!("../../../../packaging/icons/icon.png");

    struct Tray {
        tx: UnboundedSender<Cmd>,
    }

    static HANDLE: Mutex<Option<Handle<Tray>>> = Mutex::new(None);

    fn unread() -> usize {
        SHOWN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.unread)
            .unwrap_or(0)
    }

    /// 32 and 64 px, ARGB32 big-endian; with a red dot (#F23F42, dark
    /// ring) in the lower right when there is something unread
    fn icons(dot: bool) -> Vec<ksni::Icon> {
        static BASE: OnceLock<Option<image::RgbaImage>> = OnceLock::new();
        let Some(base) =
            BASE.get_or_init(|| image::load_from_memory(ICON_PNG).ok().map(|i| i.to_rgba8()))
        else {
            return Vec::new();
        };
        [32u32, 64]
            .iter()
            .map(|&n| {
                let mut img =
                    image::imageops::resize(base, n, n, image::imageops::FilterType::Triangle);
                if dot {
                    let (r, c) = (n as f32 * 0.22, n as f32 * 0.74);
                    for (x, y, px) in img.enumerate_pixels_mut() {
                        let d =
                            ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
                        if d <= r {
                            *px = image::Rgba([0xF2, 0x3F, 0x42, 0xFF]);
                        } else if d <= r + n as f32 / 16. {
                            *px = image::Rgba([0x0D, 0x0E, 0x16, 0xFF]);
                        }
                    }
                }
                let data = img
                    .pixels()
                    .flat_map(|p| [p[3], p[0], p[1], p[2]])
                    .collect();
                ksni::Icon {
                    width: n as i32,
                    height: n as i32,
                    data,
                }
            })
            .collect()
    }

    impl ksni::Tray for Tray {
        fn id(&self) -> String {
            crate::platform::identity::APP_ID.into()
        }
        fn title(&self) -> String {
            crate::platform::identity::NAME.into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            icons(unread() > 0)
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            let n = unread();
            let title = if n > 0 {
                format!("Zrzur (\u{2066}{n}\u{2069})")
            } else {
                "Zrzur".to_owned()
            };
            ksni::ToolTip {
                title,
                ..Default::default()
            }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.unbounded_send(Cmd::Open);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            let s = SHOWN
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_default();
            let item = |label: String, cmd: Cmd| -> ksni::MenuItem<Self> {
                StandardItem {
                    label,
                    activate: Box::new(move |t: &mut Self| drop(t.tx.unbounded_send(cmd))),
                    ..Default::default()
                }
                .into()
            };
            vec![
                item(s.open, Cmd::Open),
                ksni::MenuItem::Separator,
                item(s.mute, Cmd::Mute),
                item(s.deafen, Cmd::Deafen),
                ksni::MenuItem::Separator,
                item(s.exit, Cmd::Exit),
            ]
        }
    }

    pub fn spawn(tx: UnboundedSender<Cmd>) {
        match (Tray { tx }).spawn() {
            Ok(h) => *HANDLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(h),
            // no tray host (plain GNOME without the extension): no icon
            Err(e) => log::info!("tray: not shown ({e})"),
        }
    }

    pub fn refresh() {
        if let Some(h) = HANDLE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            h.update(|_| {});
        }
    }

    pub fn remove() {
        if let Some(h) = HANDLE.lock().unwrap_or_else(|e| e.into_inner()).take() {
            drop(h.shutdown());
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::Cmd;
    pub fn spawn(_tx: futures::channel::mpsc::UnboundedSender<Cmd>) {}
    pub fn refresh() {}
    pub fn remove() {}
}

//! The taskbar button, as Discord's: it flashes when a notification comes
//! while the window is in the background, and carries a red badge with the
//! unread count (the web's `Sidebar.tsx` `badgeCount`, the same number as
//! the tray icon: unread conversations, friend requests and mentions in
//! servers, muted ones left out; desktop/tray.rs `badge_count`).
//!
//! Windows: `FlashWindowEx` and `ITaskbarList3::SetOverlayIcon`; the badge
//! is drawn here (a red circle with the number, 9+ past nine).

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use gpui::{AnyWindowHandle, App, Entity};

use crate::state::AppState;

/// The main window (HWND), once it is open
static HWND: AtomicIsize = AtomicIsize::new(0);

/// (lane toggles) Settings › Desktop: the flash and the badge, each on by default
static FLASH: AtomicBool = AtomicBool::new(true);
static BADGE: AtomicBool = AtomicBool::new(true);

/// (lane toggles) The flash on or off.
pub fn set_flash(on: bool) {
    FLASH.store(on, Ordering::Relaxed);
}

/// (lane toggles) The badge on or off; off takes it away at once (the
/// next change of the app state), on shows the count again.
pub fn set_badge(on: bool, cx: &mut App) {
    BADGE.store(on, Ordering::Relaxed);
    if !on {
        imp::badge(HWND.load(Ordering::Relaxed), 0);
    }
    cx.refresh_windows();
}

pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    let c = crate::desktop::current();
    FLASH.store(c.taskbar_flash, Ordering::Relaxed);
    BADGE.store(c.taskbar_badge, Ordering::Relaxed);
    if let Ok(h) = window.update(cx, |_, w, _| crate::overlay::win::hwnd_of(w)) {
        HWND.store(h, Ordering::Relaxed);
    }
    let mut last = usize::MAX;
    cx.observe(&state, move |state, cx| {
        // (lane toggles) the badge off: none, and the count is not worked out
        if !BADGE.load(Ordering::Relaxed) {
            if last != 0 {
                last = 0;
                imp::badge(HWND.load(Ordering::Relaxed), 0);
            }
            return;
        }
        let n = crate::desktop::tray::badge_count(state.read(cx));
        if n != last {
            last = n;
            imp::badge(HWND.load(Ordering::Relaxed), n);
        }
    })
    .detach();
}

/// Flashes the taskbar button until the window comes forward (only while
/// it is in the background).
pub fn flash() {
    if !FLASH.load(Ordering::Relaxed) {
        return;
    }
    imp::flash(HWND.load(Ordering::Relaxed));
}

/// Development command `parity-badge <n>`
#[cfg(debug_assertions)]
pub fn dev_badge(n: usize) {
    imp::badge(HWND.load(Ordering::Relaxed), n);
}

/// The badge's text: the count, "9+" past nine
pub fn badge_text(n: usize) -> String {
    if n > 9 { "9+".to_owned() } else { n.to_string() }
}

/// 3x5 pixel figures for the badge: 0-9 and "+"
const GLYPHS: [[u8; 5]; 11] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
    [0b000, 0b010, 0b111, 0b010, 0b000],
];

/// The badge picture, `side` x `side` RGBA: a red circle (the web's
/// `--z-danger`-like badge red) with the count in white
pub fn badge_rgba(n: usize, side: u32) -> Vec<u8> {
    let s = side as f32;
    let mut px = vec![0u8; (side * side * 4) as usize];
    let (cx, cy, r) = (s / 2., s / 2., s / 2.);
    for y in 0..side {
        for x in 0..side {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let a = (r - d + 0.5).clamp(0., 1.);
            let i = ((y * side + x) * 4) as usize;
            px[i] = 0xF2;
            px[i + 1] = 0x3F;
            px[i + 2] = 0x43;
            px[i + 3] = (a * 255.) as u8;
        }
    }
    let text = badge_text(n);
    let glyphs: Vec<&[u8; 5]> = text
        .chars()
        .map(|c| match c {
            '+' => &GLYPHS[10],
            c => &GLYPHS[c.to_digit(10).unwrap_or(0) as usize],
        })
        .collect();
    // each figure 3x5 cells, one cell apart
    let cell = (side / if glyphs.len() > 1 { 11 } else { 8 }).max(1);
    let width = (glyphs.len() as u32 * 4 - 1) * cell;
    let (x0, y0) = ((side.saturating_sub(width)) / 2, (side.saturating_sub(5 * cell)) / 2);
    for (g, glyph) in glyphs.iter().enumerate() {
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..3u32 {
                if bits & (0b100 >> col) == 0 {
                    continue;
                }
                for dy in 0..cell {
                    for dx in 0..cell {
                        let x = x0 + (g as u32 * 4 + col) * cell + dx;
                        let y = y0 + row as u32 * cell + dy;
                        if x < side && y < side {
                            let i = ((y * side + x) * 4) as usize;
                            px[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                        }
                    }
                }
            }
        }
    }
    px
}

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, DestroyIcon, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetForegroundWindow, HICON,
        LR_DEFAULTCOLOR,
    };
    use windows::core::PCWSTR;

    thread_local! {
        /// The taskbar list and the icon on it now (main thread only)
        static TASKBAR: RefCell<Option<(ITaskbarList3, Option<HICON>)>> = const { RefCell::new(None) };
    }

    fn hwnd(h: isize) -> HWND {
        HWND(h as *mut core::ffi::c_void)
    }

    pub fn flash(h: isize) {
        if h == 0 {
            return;
        }
        unsafe {
            if GetForegroundWindow() == hwnd(h) {
                return;
            }
            let info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: hwnd(h),
                dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
                uCount: 0,
                dwTimeout: 0,
            };
            let _ = FlashWindowEx(&info);
        }
    }

    fn icon(n: usize) -> Option<HICON> {
        let side = 32;
        let rgba = super::badge_rgba(n, side);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgba, side, side, image::ExtendedColorType::Rgba8)
            .ok()?;
        // a PNG is a valid icon resource since Windows Vista
        unsafe { CreateIconFromResourceEx(&png, true, 0x0003_0000, side as i32, side as i32, LR_DEFAULTCOLOR).ok() }
    }

    use image::ImageEncoder as _;

    pub fn badge(h: isize, n: usize) {
        if h == 0 {
            return;
        }
        TASKBAR.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                let list: Option<ITaskbarList3> = unsafe { CoCreateInstance(&TaskbarList, None::<&windows::core::IUnknown>, CLSCTX_INPROC_SERVER).ok() };
                let Some(list) = list else { return };
                if unsafe { list.HrInit() }.is_err() {
                    return;
                }
                *slot = Some((list, None));
            }
            let Some((list, current)) = slot.as_mut() else { return };
            let next = if n == 0 { None } else { icon(n) };
            let label: Vec<u16> = super::badge_text(n).encode_utf16().chain(std::iter::once(0)).collect();
            let shown = unsafe { list.SetOverlayIcon(hwnd(h), next.unwrap_or_default(), PCWSTR(label.as_ptr())) };
            if shown.is_err() {
                log::warn!("taskbar badge not set: {shown:?}");
            }
            if let Some(old) = std::mem::replace(current, next) {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
        });
    }
}

/// (lane xplat) Linux: the launcher count of the Unity LauncherEntry API
/// (GNOME Dash to Dock / Ubuntu Dock, KDE's task manager), sent with
/// `gdbus` (GLib); the entry is the installed `.desktop` file. No flash:
/// the notification itself already asks for attention there.
#[cfg(target_os = "linux")]
mod imp {
    pub fn flash(_: isize) {}
    pub fn badge(_: isize, n: usize) {
        let props = format!("{{'count': <int64 {n}>, 'count-visible': <{}>}}", n > 0);
        let app = format!("application://{}.desktop", crate::platform::identity::APP_ID);
        std::thread::spawn(move || {
            let _ = std::process::Command::new("gdbus")
                .args(["emit", "--session", "--object-path", "/cc/zrzur/ZrzurNative", "--signal"])
                .args(["com.canonical.Unity.LauncherEntry.Update", &app, &props])
                .output();
        });
    }
}

/// (lane xplat) macOS: the Dock icon's badge (`NSDockTile.badgeLabel`)
/// and a bounce (`requestUserAttention`), on the main thread only. Not yet
/// run on a Mac.
#[cfg(target_os = "macos")]
mod imp {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    fn main_thread() -> bool {
        unsafe { msg_send![class!(NSThread), isMainThread] }
    }

    pub fn flash(_: isize) {
        if !main_thread() {
            return;
        }
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            // NSInformationalRequest: one bounce
            let _: isize = msg_send![app, requestUserAttention: 10isize];
        }
    }

    pub fn badge(_: isize, n: usize) {
        if !main_thread() {
            return;
        }
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let tile: *mut AnyObject = msg_send![app, dockTile];
            if n > 0 {
                let label = NSString::from_str(&super::badge_text(n));
                let _: () = msg_send![tile, setBadgeLabel: &*label];
            } else {
                let _: () = msg_send![tile, setBadgeLabel: std::ptr::null::<NSString>()];
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    pub fn flash(_: isize) {}
    pub fn badge(_: isize, _: usize) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_text_and_picture() {
        assert_eq!(badge_text(3), "3");
        assert_eq!(badge_text(12), "9+");
        let px = badge_rgba(5, 32);
        assert_eq!(px.len(), 32 * 32 * 4);
        // the centre is white (a figure), a corner transparent
        assert_eq!(px[3], 0);
    }
}

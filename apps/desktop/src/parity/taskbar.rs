//! The taskbar button, as Discord's: it flashes when a notification comes
//! while the window is in the background, and carries a red badge with the
//! unread count (the web's `Sidebar.tsx` `badgeCount`, the same number as
//! the tray icon: unread conversations, friend requests and mentions in
//! servers, muted ones left out; desktop/tray.rs `badge_count`).
//!
//! Windows: `FlashWindowEx` and `ITaskbarList3::SetOverlayIcon`; the badge
//! is drawn here (a red circle with the number, 9+ past nine).

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};

use gpui::{AnyWindowHandle, App, Entity};

use crate::state::AppState;

/// The main window (HWND), once it is open
static HWND: AtomicIsize = AtomicIsize::new(0);

/// (lane toggles) Settings › Desktop: the flash and the badge, each on by default
static FLASH: AtomicBool = AtomicBool::new(true);
static BADGE: AtomicBool = AtomicBool::new(true);
/// The count now, shown or not
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// Streamer mode hides all of Zrzur: no count and no flash on the taskbar,
/// which is in every recording of a whole screen
pub fn hide(on: bool) {
    let h = HWND.load(Ordering::Relaxed);
    if on {
        imp::stop_flash(h);
    }
    imp::badge(h, if on { 0 } else { COUNT.load(Ordering::Relaxed) });
}

/// The button of a window of ours, there or not. Back only where it was
/// taken away here: a window in the tray has none.
pub fn button(h: isize, on: bool) {
    static AWAY: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());
    {
        let mut away = AWAY.lock().unwrap_or_else(|e| e.into_inner());
        let was = away.contains(&h);
        match on {
            true if !was => return,
            true => away.retain(|x| *x != h),
            // again is right: Windows gives it back when the window is shown
            false if !was => away.push(h),
            false => {}
        }
    }
    imp::button(h, on);
}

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
            COUNT.store(0, Ordering::Relaxed);
            if last != 0 {
                last = 0;
                imp::badge(HWND.load(Ordering::Relaxed), 0);
            }
            return;
        }
        let n = crate::desktop::tray::badge_count(state.read(cx));
        if n != last {
            last = n;
            COUNT.store(n, Ordering::Relaxed);
            if !crate::ui::hide_all::on() {
                imp::badge(HWND.load(Ordering::Relaxed), n);
            }
        }
    })
    .detach();
}

/// Flashes the taskbar button until the window comes forward (only while
/// it is in the background).
pub fn flash() {
    if !FLASH.load(Ordering::Relaxed) || crate::ui::hide_all::on() {
        return;
    }
    imp::flash(HWND.load(Ordering::Relaxed));
}

/// (fixU) Stops the flash (a call that rang stopped ringing)
pub fn stop_flash() {
    imp::stop_flash(HWND.load(Ordering::Relaxed));
}

/// Development command `parity-badge <n>`
#[cfg(debug_assertions)]
pub fn dev_badge(n: usize) {
    imp::badge(HWND.load(Ordering::Relaxed), n);
}

/// The badge's text: the count, "9+" past nine
pub fn badge_text(n: usize) -> String {
    if n > 9 {
        "9+".to_owned()
    } else {
        n.to_string()
    }
}

/// (lane icons) The desktop app's badge (repos/desktop `src-tauri/src/badge.rs`):
/// Zrzur's pink with a thin white edge, 5 x 7 figures, drawn at the size
/// the taskbar shows it.
const PINK: [u8; 3] = [0xE2, 0x19, 0x5B];

/// 5 x 7 figures and a plus, one row a byte (the low 5 bits, left = 0x10)
const GLYPHS: [[u8; 7]; 11] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
];

/// How much of the pixel at (x, y) lies inside the circle, sampled 4 x 4
fn coverage(x: u32, y: u32, cx: f32, cy: f32, r: f32) -> f32 {
    let mut inside = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let px = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
            let py = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
            if px * px + py * py <= r * r {
                inside += 1;
            }
        }
    }
    inside as f32 / 16.0
}

/// Lays `src` (straight alpha) over the pixel at `i`
fn blend(rgba: &mut [u8], i: usize, src: [u8; 3], alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let da = rgba[i + 3] as f32 / 255.0;
    let out_a = alpha + da * (1.0 - alpha);
    for c in 0..3 {
        let s = src[c] as f32 / 255.0;
        let d = rgba[i + c] as f32 / 255.0;
        let v = (s * alpha + d * da * (1.0 - alpha)) / out_a.max(f32::EPSILON);
        rgba[i + c] = (v * 255.0).round() as u8;
    }
    rgba[i + 3] = (out_a * 255.0).round() as u8;
}

/// The badge picture, `side` x `side` RGBA: a pink circle with a white
/// edge and the count in white
pub fn badge_rgba(n: usize, side: u32) -> Vec<u8> {
    let size = side;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            blend(&mut rgba, i, [0xFF, 0xFF, 0xFF], coverage(x, y, c, c, c));
            blend(&mut rgba, i, PINK, coverage(x, y, c, c, c - 1.0));
        }
    }
    let glyphs: Vec<usize> = badge_text(n)
        .chars()
        .map(|ch| ch.to_digit(10).map(|d| d as usize).unwrap_or(10))
        .collect();
    // as large as fits: one figure 7 rows tall in about 60 % of the circle
    let scale = ((size as f32 * 0.6) / 7.0).floor().max(1.0) as u32;
    let scale = if glyphs.len() > 1 {
        (((size as f32 * 0.78) / 11.0).floor().max(1.0) as u32).min(scale)
    } else {
        scale
    };
    let width = glyphs.len() as u32 * 5 * scale + (glyphs.len() as u32).saturating_sub(1) * scale;
    let left = size.saturating_sub(width).div_ceil(2);
    let top = size.saturating_sub(7 * scale).div_ceil(2);
    for (k, g) in glyphs.iter().enumerate() {
        let x0 = left + k as u32 * 6 * scale;
        for (row, bits) in GLYPHS[*g].iter().enumerate() {
            for col in 0..5u32 {
                if bits & (0x10 >> col) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let (x, y) = (x0 + col * scale + dx, top + row as u32 * scale + dy);
                        if x < size && y < size {
                            let i = ((y * size + x) * 4) as usize;
                            rgba[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                        }
                    }
                }
            }
        }
    }
    rgba
}

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, DestroyIcon, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO,
        FlashWindowEx, GetForegroundWindow, HICON, LR_DEFAULTCOLOR,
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

    pub fn stop_flash(h: isize) {
        if h == 0 {
            return;
        }
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: hwnd(h),
            dwFlags: windows::Win32::UI::WindowsAndMessaging::FLASHW_STOP,
            uCount: 0,
            dwTimeout: 0,
        };
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }

    fn icon(n: usize) -> Option<HICON> {
        // (lane icons) at the size the taskbar shows it (the small icon
        // size: drawn larger, Windows shrank the figures away)
        let side = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON,
            )
        }
        .clamp(16, 64) as u32;
        let rgba = super::badge_rgba(n, side);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgba, side, side, image::ExtendedColorType::Rgba8)
            .ok()?;
        // a PNG is a valid icon resource since Windows Vista
        unsafe {
            CreateIconFromResourceEx(
                &png,
                true,
                0x0003_0000,
                side as i32,
                side as i32,
                LR_DEFAULTCOLOR,
            )
            .ok()
        }
    }

    use image::ImageEncoder as _;

    fn with_list(f: impl FnOnce(&ITaskbarList3, &mut Option<HICON>)) {
        TASKBAR.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                let list: Option<ITaskbarList3> = unsafe {
                    CoCreateInstance(
                        &TaskbarList,
                        None::<&windows::core::IUnknown>,
                        CLSCTX_INPROC_SERVER,
                    )
                    .ok()
                };
                let Some(list) = list else { return };
                if unsafe { list.HrInit() }.is_err() {
                    return;
                }
                *slot = Some((list, None));
            }
            if let Some((list, current)) = slot.as_mut() {
                f(list, current);
            }
        });
    }

    pub fn button(h: isize, on: bool) {
        if h == 0 {
            return;
        }
        with_list(|list, _| {
            let done = unsafe {
                if on {
                    list.AddTab(hwnd(h))
                } else {
                    list.DeleteTab(hwnd(h))
                }
            };
            if let Err(e) = done {
                log::warn!("taskbar button: {e}");
            }
        });
    }

    pub fn badge(h: isize, n: usize) {
        if h == 0 {
            return;
        }
        with_list(|list, current| {
            let next = if n == 0 { None } else { icon(n) };
            let label: Vec<u16> = super::badge_text(n)
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let shown = unsafe {
                list.SetOverlayIcon(hwnd(h), next.unwrap_or_default(), PCWSTR(label.as_ptr()))
            };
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
    pub fn stop_flash(_: isize) {}
    pub fn button(_: isize, _: bool) {}
    pub fn badge(_: isize, n: usize) {
        let props = format!("{{'count': <int64 {n}>, 'count-visible': <{}>}}", n > 0);
        let app = format!(
            "application://{}.desktop",
            crate::platform::identity::APP_ID
        );
        std::thread::spawn(move || {
            let _ = std::process::Command::new("gdbus")
                .args([
                    "emit",
                    "--session",
                    "--object-path",
                    "/cc/zrzur/ZrzurNative",
                    "--signal",
                ])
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

    pub fn stop_flash(_: isize) {}
    pub fn button(_: isize, _: bool) {}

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
    pub fn stop_flash(_: isize) {}
    pub fn button(_: isize, _: bool) {}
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

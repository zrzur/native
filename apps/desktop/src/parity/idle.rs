//! Idle by itself, as Discord's desktop app: after ten minutes without a
//! key or mouse anywhere on the computer, an Online status becomes Idle;
//! the first input afterwards makes it Online again. Only a status the
//! person left at Online changes, and only back from an Idle set here: a
//! chosen Idle, Focus, Do not disturb or Invisible is never touched. The
//! change goes through the same request as the status menu (the web's
//! `presencePatch`: only the presence, the status text stays).
//!
//! The web has no such rule (a browser cannot see input outside its tab).

use std::time::Duration;

use gpui::{App, AsyncApp, Entity};
use zrzur_core::models as v0;

use crate::state::AppState;

/// Minutes without input before Idle (Discord's)
pub const AFTER: Duration = Duration::from_secs(10 * 60);
/// How often the time since the last input is read
const EVERY: Duration = Duration::from_secs(15);

/// What to do now: `Some(true)` set Idle, `Some(false)` set Online
pub fn decide(
    presence: Option<&v0::Presence>,
    idle_for: Duration,
    set_by_us: bool,
) -> Option<bool> {
    let online = matches!(presence, None | Some(v0::Presence::Online));
    if online && idle_for >= AFTER {
        return Some(true);
    }
    if set_by_us && matches!(presence, Some(v0::Presence::Idle)) && idle_for < EVERY {
        return Some(false);
    }
    None
}

/// The app state and the loop while it runs (lane toggles: dropping the
/// loop stops it; nothing is read while it is off)
struct Watch {
    state: Entity<AppState>,
    #[allow(dead_code)]
    task: Option<gpui::Task<()>>,
}
impl gpui::Global for Watch {}

pub fn start(state: Entity<AppState>, cx: &mut App) {
    cx.set_global(Watch { state, task: None });
    set_enabled(crate::desktop::current().auto_idle, cx);
}

/// (lane toggles) Settings › Desktop: on starts the look every 15 s, off
/// drops it at once.
pub fn set_enabled(on: bool, cx: &mut App) {
    let Some(state) = cx.try_global::<Watch>().map(|w| w.state.clone()) else {
        return;
    };
    if !on {
        cx.global_mut::<Watch>().task = None;
        return;
    }
    if cx.global::<Watch>().task.is_some() {
        return;
    }
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        let mut set_by_us = false;
        loop {
            cx.background_executor().timer(EVERY).await;
            let Some(idle_for) = imp::idle_for() else {
                continue;
            };
            let (presence, api) = cx.update(|cx| {
                let s = state.read(cx);
                let presence = s
                    .store
                    .me()
                    .and_then(|u| u.status.as_ref())
                    .and_then(|st| st.presence.clone());
                (presence, s.api.clone())
            });
            let Some(api) = api else { continue };
            // signed out, or someone else changed it meanwhile
            if set_by_us && !matches!(presence, Some(v0::Presence::Idle)) {
                set_by_us = false;
            }
            let Some(go_idle) = decide(presence.as_ref(), idle_for, set_by_us) else {
                continue;
            };
            let patch = zrzur_logic::common::status_write::presence_patch(if go_idle {
                "Idle"
            } else {
                "Online"
            });
            let Ok(data) =
                serde_json::to_value(&patch).and_then(serde_json::from_value::<v0::DataEditUser>)
            else {
                continue;
            };
            let result = crate::runtime::run(async move { api.edit_me(&data).await }).await;
            if let Ok(Ok(user)) = result {
                set_by_us = go_idle;
                state.update(cx, |s, cx| {
                    s.store.upsert_user(user);
                    cx.notify();
                });
            }
        }
    });
    cx.global_mut::<Watch>().task = Some(task);
}

/// Time since the last key or mouse input anywhere on the computer (lane
/// core: the desktop's `zrzur_core::platform::IdleSource`, platform/services.rs)
pub fn idle_for() -> Option<Duration> {
    imp::idle_for()
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    /// Time since the last key or mouse input on this session
    pub fn idle_for() -> Option<Duration> {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        unsafe {
            if !GetLastInputInfo(&mut info).as_bool() {
                return None;
            }
            Some(Duration::from_millis(
                GetTickCount().wrapping_sub(info.dwTime) as u64,
            ))
        }
    }
}

/// (lane xplat) Linux: the desktop's own idle clock over D-Bus (`gdbus`,
/// part of GLib): GNOME's Mutter IdleMonitor, else the ScreenSaver
/// service of KDE and others. Neither (a bare X11/Wayland session): no
/// automatic Idle, as before.
#[cfg(target_os = "linux")]
mod imp {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    const WAYS: [[&str; 3]; 2] = [
        [
            "org.gnome.Mutter.IdleMonitor",
            "/org/gnome/Mutter/IdleMonitor/Core",
            "org.gnome.Mutter.IdleMonitor.GetIdletime",
        ],
        [
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
            "org.freedesktop.ScreenSaver.GetSessionIdleTime",
        ],
    ];
    /// The way that answered (0 none found yet, WAYS.len()+1 none at all)
    static WAY: AtomicUsize = AtomicUsize::new(0);

    fn ask(way: &[&str; 3]) -> Option<Duration> {
        let out = std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--timeout",
                "1",
                "--dest",
                way[0],
                "--object-path",
                way[1],
                "--method",
                way[2],
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        // "(uint64 1234,)": milliseconds
        let text = String::from_utf8_lossy(&out.stdout);
        let ms: u64 = text
            .split(|c: char| !c.is_ascii_digit())
            .filter(|w| !w.is_empty())
            .nth(1)?
            .parse()
            .ok()?;
        Some(Duration::from_millis(ms))
    }

    pub fn idle_for() -> Option<Duration> {
        match WAY.load(Ordering::Relaxed) {
            0 => {
                for (i, w) in WAYS.iter().enumerate() {
                    if let Some(d) = ask(w) {
                        WAY.store(i + 1, Ordering::Relaxed);
                        return Some(d);
                    }
                }
                WAY.store(WAYS.len() + 1, Ordering::Relaxed);
                None
            }
            n if n <= WAYS.len() => ask(&WAYS[n - 1]),
            _ => None,
        }
    }
}

/// (lane xplat) macOS: Core Graphics' seconds since the last input event
/// of the session. Not yet run on a Mac.
#[cfg(target_os = "macos")]
mod imp {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    /// kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType
    const COMBINED_SESSION: i32 = 0;
    const ANY_INPUT: u32 = !0;

    pub fn idle_for() -> Option<std::time::Duration> {
        let s = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, ANY_INPUT) };
        (s.is_finite() && s >= 0.).then(|| std::time::Duration::from_secs_f64(s))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    pub fn idle_for() -> Option<std::time::Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_rules() {
        let ten = AFTER;
        assert_eq!(decide(Some(&v0::Presence::Online), ten, false), Some(true));
        assert_eq!(decide(None, ten, false), Some(true));
        assert_eq!(
            decide(Some(&v0::Presence::Online), Duration::from_secs(60), false),
            None
        );
        // chosen statuses stay
        assert_eq!(decide(Some(&v0::Presence::Busy), ten, false), None);
        assert_eq!(
            decide(Some(&v0::Presence::Idle), Duration::from_secs(1), false),
            None
        );
        // back from an Idle set here
        assert_eq!(
            decide(Some(&v0::Presence::Idle), Duration::from_secs(1), true),
            Some(false)
        );
        assert_eq!(decide(Some(&v0::Presence::Idle), ten, true), None);
    }
}

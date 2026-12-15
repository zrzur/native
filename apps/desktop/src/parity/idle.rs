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
pub fn decide(presence: Option<&v0::Presence>, idle_for: Duration, set_by_us: bool) -> Option<bool> {
    let online = matches!(presence, None | Some(v0::Presence::Online));
    if online && idle_for >= AFTER {
        return Some(true);
    }
    if set_by_us && matches!(presence, Some(v0::Presence::Idle)) && idle_for < EVERY {
        return Some(false);
    }
    None
}

pub fn start(state: Entity<AppState>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut set_by_us = false;
        loop {
            cx.background_executor().timer(EVERY).await;
            let Some(idle_for) = imp::idle_for() else { continue };
            let (presence, api) = cx.update(|cx| {
                let s = state.read(cx);
                let presence = s.store.me().and_then(|u| u.status.as_ref()).and_then(|st| st.presence.clone());
                (presence, s.api.clone())
            });
            let Some(api) = api else { continue };
            // signed out, or someone else changed it meanwhile
            if set_by_us && !matches!(presence, Some(v0::Presence::Idle)) {
                set_by_us = false;
            }
            let Some(go_idle) = decide(presence.as_ref(), idle_for, set_by_us) else { continue };
            let patch = zrzur_logic::common::status_write::presence_patch(if go_idle { "Idle" } else { "Online" });
            let Ok(data) = serde_json::to_value(&patch).and_then(serde_json::from_value::<v0::DataEditUser>) else { continue };
            let result = crate::runtime::run(async move { api.edit_me(&data).await }).await;
            if let Ok(Ok(user)) = result {
                set_by_us = go_idle;
                state.update(cx, |s, cx| {
                    s.store.upsert_user(user);
                    cx.notify();
                });
            }
        }
    })
    .detach();
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    /// Time since the last key or mouse input on this session
    pub fn idle_for() -> Option<Duration> {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        unsafe {
            if !GetLastInputInfo(&mut info).as_bool() {
                return None;
            }
            Some(Duration::from_millis(GetTickCount().wrapping_sub(info.dwTime) as u64))
        }
    }
}

#[cfg(not(windows))]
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
        assert_eq!(decide(Some(&v0::Presence::Online), Duration::from_secs(60), false), None);
        // chosen statuses stay
        assert_eq!(decide(Some(&v0::Presence::Busy), ten, false), None);
        assert_eq!(decide(Some(&v0::Presence::Idle), Duration::from_secs(1), false), None);
        // back from an Idle set here
        assert_eq!(decide(Some(&v0::Presence::Idle), Duration::from_secs(1), true), Some(false));
        assert_eq!(decide(Some(&v0::Presence::Idle), ten, true), None);
    }
}

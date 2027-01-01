//! (G-039) Slowmode in the composer, as the web's `CompositionInfo.tsx`:
//! the channel lets a member send one message every N seconds. After a send
//! the server says how long to wait (`UserSlowmodes`, `retry_after`
//! seconds; `Channel.setUserSlowmode` keeps it with the time it arrived);
//! the line above the message box counts it down, people with Bypass
//! Slowmode see "Slowmode immune", everyone else "Slowmode is enabled.".

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::App;
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_core::types::EventV1;

thread_local! {
    /// The wait the server gave, by channel, and when it arrived.
    static WAITS: std::cell::RefCell<HashMap<String, (u64, Instant)>> = Default::default();
}

/// `UserSlowmodes`: remember each channel's wait.
pub fn on_gateway(e: &EventV1, cx: &mut App) {
    if let EventV1::UserSlowmodes { slowmodes } = e {
        crate::wake::started();
        let now = Instant::now();
        WAITS.with(|w| {
            let mut w = w.borrow_mut();
            for s in slowmodes {
                w.insert(s.channel_id.clone(), (s.retry_after, now));
            }
        });
        cx.refresh_windows();
    }
}

/// Seconds still to wait (0 when free): 100 ms of slack, as the web.
pub fn seconds_left(retry_after: u64, received: Instant, now: Instant) -> u64 {
    let target = received + Duration::from_millis(100) + Duration::from_secs(retry_after);
    let left = target.saturating_duration_since(now);
    // a part of a second counts as a whole one
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

/// Seconds `channel` still has to wait.
pub fn left(channel: &str) -> u64 {
    let now = Instant::now();
    WAITS.with(|w| {
        w.borrow()
            .get(channel)
            .map(|(retry, at)| seconds_left(*retry, *at, now))
            .unwrap_or(0)
    })
}

/// A wait is running in `channel` (or just ended): the view redraws once a
/// second. Waits over a while ago are forgotten.
pub fn ticking(channel: &str) -> bool {
    let now = Instant::now();
    WAITS.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|_, (retry, at)| now < *at + Duration::from_secs(*retry + 2));
        w.contains_key(channel)
    })
}

/// The channel's rule in seconds (0: off).
pub fn every(store: &zrzur_core::Store, channel: &str) -> u64 {
    match store.channels.get(channel) {
        Some(v0::Channel::TextChannel { slowmode, .. }) => slowmode.unwrap_or(0),
        _ => 0,
    }
}

/// The message box may not send yet: slowmode, not immune, a wait running.
pub fn blocked(store: &zrzur_core::Store, channel: &str) -> bool {
    every(store, channel) > 0
        && !can(store, channel, Permission::BypassSlowmode)
        && left(channel) > 0
}

/// `durationFormat(…, { style: "digital" })`: `m:ss`, or `h:mm:ss`; Latin
/// digits, as the web's counter.
pub fn digital(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The channel's rule in words ("1 minute, 30 seconds"): each unit as the
/// channel settings write it.
pub fn wait_words(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(crate::ui::settings::server::channel::duration::duration(
            h * 3600,
        ));
    }
    if m > 0 {
        parts.push(crate::ui::settings::server::channel::duration::duration(
            m * 60,
        ));
    }
    if s > 0 || parts.is_empty() {
        parts.push(crate::ui::settings::server::channel::duration::duration(s));
    }
    parts.join(if zrzur_i18n::locale().code() == "ar" {
        "، "
    } else {
        ", "
    })
}

/// What the line above the box says, and its tooltip; `None` without slowmode.
pub fn label(store: &zrzur_core::Store, channel: &str) -> Option<(String, String)> {
    let every = every(store, channel);
    if every == 0 {
        return None;
    }
    let text = if can(store, channel, Permission::BypassSlowmode) {
        zrzur_i18n::t("Slowmode immune").into_owned()
    } else {
        match left(channel) {
            0 => zrzur_i18n::t("Slowmode is enabled.").into_owned(),
            n => digital(n),
        }
    };
    let tip = crate::ui::tf(
        "Members can send one message every {0}.",
        &[crate::ui::arg(wait_words(every))],
    );
    Some((text, tip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_with_the_web_slack() {
        let at = Instant::now();
        assert_eq!(seconds_left(10, at, at), 11);
        assert_eq!(seconds_left(10, at, at + Duration::from_millis(100)), 10);
        assert_eq!(seconds_left(10, at, at + Duration::from_millis(9_200)), 1);
        assert_eq!(seconds_left(10, at, at + Duration::from_secs(11)), 0);
    }

    #[test]
    fn digital_time() {
        assert_eq!(digital(5), "0:05");
        assert_eq!(digital(90), "1:30");
        assert_eq!(digital(3725), "1:02:05");
    }

    #[test]
    fn wait_in_words() {
        assert_eq!(wait_words(90), "1 minute, 30 seconds");
        assert_eq!(wait_words(3600), "1 hour");
        assert_eq!(wait_words(5), "5 seconds");
    }
}

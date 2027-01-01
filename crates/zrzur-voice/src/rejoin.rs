//! When a call whose connection dropped joins the same room again, and
//! what a failed join says (the web's `rtc/rejoinPolicy.ts` and
//! `rtc/messages.ts`). As on Discord, a call that lost the network keeps
//! trying for ten minutes and goes back into the room it was in; leaving,
//! being removed or joining from another device is never undone.

use std::time::{Duration, Instant};

/// Waits between the first rejoin attempts after a drop
pub const REJOIN_DELAYS: [Duration; 5] = [
    Duration::from_millis(1000),
    Duration::from_millis(2000),
    Duration::from_millis(4000),
    Duration::from_millis(8000),
    Duration::from_millis(15000),
];

/// The wait between later attempts
pub const REJOIN_EVERY: Duration = Duration::from_millis(15000);

/// How long a dropped call keeps trying before it shows Rejoin instead
pub const REJOIN_GIVE_UP: Duration = Duration::from_secs(10 * 60);

/// A move event may come shortly after LiveKit removed you from the old room
pub const MOVE_AFTER_REMOVAL: Duration = Duration::from_secs(15);

/// The wait after failed attempt `retry` (0 is the first)
pub fn rejoin_delay(retry: u32) -> Duration {
    REJOIN_DELAYS
        .get(retry as usize)
        .copied()
        .unwrap_or(REJOIN_EVERY)
}

/// Whether a dropped call still tries, `since` the drop
pub fn keeps_trying(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) < REJOIN_GIVE_UP
}

/// Whether a room that ended with LiveKit's `reason` (its `Debug` name,
/// e.g. `SignalClose`) ended because the connection was lost, not because
/// you left, were removed or joined somewhere else. No reason is a lost
/// connection too.
pub fn lost_connection(reason: &str) -> bool {
    matches!(
        reason.trim(),
        "" | "UnknownReason"
            | "ServerShutdown"
            | "StateMismatch"
            | "JoinFailure"
            | "Migration"
            | "SignalClose"
            | "ConnectionTimeout"
            | "MediaFailure"
    )
}

/// A refusal from the server: a rejoin that got it does not try again
pub fn refused(kind: &str) -> bool {
    kind == "AlreadyConnected" || kind == "VoiceRejoinRefused" || kind.starts_with("E2eeCall")
}

/// The error's type from a failed join's text: the server's type
/// (`CannotJoinCall (403)` → `CannotJoinCall`), `Network` when the server
/// was not reached, a bare type name as it is, else empty (unknown)
pub fn error_kind(text: &str) -> String {
    let text = text.trim();
    let ident = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if text.starts_with("network:") || text == "the voice server did not answer" {
        return "Network".into();
    }
    if let Some((kind, rest)) = text.split_once(" (")
        && ident(kind)
        && rest
            .trim_end_matches(')')
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        return kind.to_owned();
    }
    if ident(text) {
        return text.to_owned();
    }
    String::new()
}

/// The English message (the catalogues' msgid) for a failed join or a
/// voice action, by its type (`useVoiceError`); unknown ones get the
/// general "Voice connection failed"
pub fn error_key(kind: &str) -> &'static str {
    match kind {
        "RateLimited" => "Too many actions. Wait a moment and try again.",
        "CannotJoinCall" => "This voice channel is full.",
        "MissingPermission" => "You don't have permission.",
        "NotAVoiceChannel" | "UnknownChannel" => "That voice channel is no longer available.",
        "NotFriends" => "You can call once they accept your message.",
        "AlreadyConnected" => "You joined voice from another tab or device.",
        "VoiceRejoinRefused" => "You were disconnected from voice.",
        "E2eeCallLocked" => "This call is end-to-end encrypted. Unlock encryption to join it.",
        "E2eeCallNotReady" => {
            "The call's encryption is not ready on this device yet. Unlock encryption and try again."
        }
        "E2eeRequired" => {
            "This chat is end-to-end encrypted, but the call was offered without encryption, so you did not join."
        }
        "CallServerNotSecure" => "The call server's address is not secure, so you did not join.",
        "MoveFailed" => {
            "You were moved to another voice channel, but it couldn't be opened. Join it again yourself."
        }
        "CameraFailed" => "Camera unavailable",
        "ScreenShareFailed" => "No screen can be shared right now.",
        "NotFoundError" => "No media device was found. Check your device settings.",
        _ => "Voice connection failed. Check your connection and try again.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_back_off_then_stay() {
        assert_eq!(rejoin_delay(0), Duration::from_secs(1));
        assert_eq!(rejoin_delay(3), Duration::from_secs(8));
        assert_eq!(rejoin_delay(4), Duration::from_secs(15));
        assert_eq!(rejoin_delay(40), REJOIN_EVERY);
        let t = Instant::now();
        assert!(keeps_trying(t, t + Duration::from_secs(599)));
        assert!(!keeps_trying(t, t + REJOIN_GIVE_UP));
    }

    #[test]
    fn which_ends_are_a_lost_connection() {
        for r in [
            "",
            "UnknownReason",
            "SignalClose",
            "ConnectionTimeout",
            "MediaFailure",
            "ServerShutdown",
        ] {
            assert!(lost_connection(r), "{r}");
        }
        for r in [
            "ClientInitiated",
            "DuplicateIdentity",
            "ParticipantRemoved",
            "RoomDeleted",
            "RoomClosed",
        ] {
            assert!(!lost_connection(r), "{r}");
        }
        assert!(
            refused("AlreadyConnected")
                && refused("VoiceRejoinRefused")
                && refused("E2eeCallLocked")
        );
        assert!(!refused("Network") && !refused("RateLimited"));
    }

    #[test]
    fn error_kinds_and_messages() {
        assert_eq!(error_kind("CannotJoinCall (403)"), "CannotJoinCall");
        assert_eq!(error_kind("network: dns error"), "Network");
        assert_eq!(error_kind("the voice server did not answer"), "Network");
        assert_eq!(error_kind("E2eeCallNotReady"), "E2eeCallNotReady");
        assert_eq!(error_kind("HTTP 502: <html>"), "");
        assert_eq!(error_kind("engine: signal failure (ws)"), "");
        assert_eq!(error_key("CannotJoinCall"), "This voice channel is full.");
        assert_eq!(
            error_key(""),
            "Voice connection failed. Check your connection and try again."
        );
        assert_eq!(error_key("Network"), error_key("whatever"));
    }
}

// Vendored from zrzur/backend `crates/core/database/src/events/server.rs` at 40862b9a (AGPL-3.0-or-later, the database crate's licence).
use serde::{Deserialize, Serialize};

use super::events::Ping;

#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
#[allow(clippy::large_enum_variant)]
pub enum ClientMessage {
    Authenticate {
        token: String,
        /// Bots: the gateway intents to receive (`v0::GatewayIntents`);
        /// the free ones when left out
        #[serde(default)]
        intents: Option<u64>,
        /// Keep this session for a short time after a drop, so it can be
        /// resumed with `Resume`; `Ready` then carries `session_id`
        #[serde(default)]
        resumable: bool,
    },
    /// Continue a dropped resumable session: the events after `seq` that
    /// the client may still see are sent again, then `Resumed`. Answered
    /// with `InvalidSession { resumable: false }` when that is not possible.
    Resume {
        token: String,
        session_id: String,
        seq: u64,
    },
    BeginTyping {
        channel: String,
    },
    EndTyping {
        channel: String,
    },
    Subscribe {
        server_id: String,
    },
    /// Zrzur: still in the activity of this chat, said every 25 s. There is
    /// no call that shows it; without it the seat is free after 75 s
    ActivityHere {
        channel: String,
        session: String,
    },
    Ping {
        data: Ping,
        responded: Option<()>,
    },
    /// Set what you are doing right now, or clear it with `activity: null`.
    /// People only, from their own session; `source` is `Rpc` (an app over
    /// the desktop's local RPC) or `Desktop` (a program the desktop saw
    /// running). Refused with an `ActivityRefused` event, and the
    /// connection goes on: `FeatureDisabled`, `IsBot`, `RateLimited`,
    /// `FailedValidation` or `ProfileTextFiltered`.
    /// Ignored while the person does not share their activity.
    SetActivity {
        source: revolt_models::v0::ActivitySource,
        #[serde(default)]
        activity: Option<revolt_models::v0::DataActivity>,
    },
}

/// Zrzur: by hand, so a logged message never shows the session token
impl std::fmt::Debug for ClientMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientMessage::Authenticate {
                intents, resumable, ..
            } => f
                .debug_struct("Authenticate")
                .field("token", &"<redacted>")
                .field("intents", intents)
                .field("resumable", resumable)
                .finish(),
            ClientMessage::Resume {
                session_id, seq, ..
            } => f
                .debug_struct("Resume")
                .field("token", &"<redacted>")
                .field("session_id", session_id)
                .field("seq", seq)
                .finish(),
            ClientMessage::BeginTyping { channel } => f
                .debug_struct("BeginTyping")
                .field("channel", channel)
                .finish(),
            ClientMessage::EndTyping { channel } => f
                .debug_struct("EndTyping")
                .field("channel", channel)
                .finish(),
            ClientMessage::ActivityHere { channel, session } => f
                .debug_struct("ActivityHere")
                .field("channel", channel)
                .field("session", session)
                .finish(),
            ClientMessage::Subscribe { server_id } => f
                .debug_struct("Subscribe")
                .field("server_id", server_id)
                .finish(),
            ClientMessage::Ping { data, responded } => f
                .debug_struct("Ping")
                .field("data", data)
                .field("responded", responded)
                .finish(),
            ClientMessage::SetActivity { source, activity } => f
                .debug_struct("SetActivity")
                .field("source", source)
                .field("activity", activity)
                .finish(),
        }
    }
}

#[cfg(test)]
mod redact_tests {
    use super::*;

    #[test]
    fn still_in_an_activity_as_the_server_reads_it() {
        let m = ClientMessage::ActivityHere {
            channel: "C".into(),
            session: "S".into(),
        };
        assert_eq!(
            serde_json::to_value(&m).unwrap(),
            serde_json::json!({"type": "ActivityHere", "channel": "C", "session": "S"})
        );
    }

    #[test]
    fn debug_hides_the_token() {
        let m = ClientMessage::Authenticate {
            token: "secret-token".into(),
            intents: None,
            resumable: true,
        };
        assert!(!format!("{m:?}").contains("secret-token"));
        let m = ClientMessage::Resume {
            token: "secret-token".into(),
            session_id: "s".into(),
            seq: 1,
        };
        assert!(!format!("{m:?}").contains("secret-token"));
    }
}

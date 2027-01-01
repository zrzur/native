//! Wire types shared with the Zrzur server.
//!
//! The REST models and the permission maths are the backend's own crates
//! (`revolt-models`, `revolt-permissions`), pinned to a backend commit, so the
//! client can never drift from what the server sends. The events protocol
//! (`EventV1`, `ClientMessage`) lives in the backend's database crate, which a
//! client cannot depend on; those two enums are vendored here.

mod client_message;
pub mod discord_move;
pub mod embed_progress;
mod events;
pub mod role_name_style;
pub mod room_activity;
pub mod room_app;
pub mod thread_extra;

pub use client_message::ClientMessage;
pub use events::*;
pub use revolt_models::v0 as models;
pub use revolt_permissions as permissions;
pub use revolt_result::{Error as ApiError, ErrorType as ApiErrorType};

/// Reads one events-socket frame. Frames are `{...event, "seq": n}`.
///
/// Unknown or malformed events (a newer server) are reported as `Err` with
/// the event's `type`, so the caller can log and go on instead of dropping
/// the connection.
pub fn parse_frame(text: &str) -> Result<(EventV1, Option<u64>), FrameError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| FrameError::Json(e.to_string()))?;
    // a bot's live progress bar: a field the pinned models do not know yet
    // (an edit without it clears it: frames with embeds are looked at too)
    if text.contains("\"progress\"") || text.contains("\"embeds\"") {
        embed_progress::note_value(&value);
    }
    let seq = value.get("seq").and_then(|s| s.as_u64());
    let kind = value
        .get("type")
        .and_then(|t| t.as_str())
        .unwrap_or("?")
        .to_owned();
    // role name styles (proposal 0052): fields the pinned models do not know yet
    if role_name_style::frame_matters(&kind) {
        role_name_style::note_value(&value);
        // (0067) and the switch for activities
        room_activity::note_value(&value);
    }
    // activities of bots (proposal 0067): the server's switch
    if room_app::frame_matters(&kind) && text.contains("\"room_apps\"") {
        room_app::note_value(&value);
    }
    // private threads and the quiet time of threads
    if thread_extra::frame_matters(&kind) {
        thread_extra::note_value(&value);
    }
    match serde_json::from_value::<EventV1>(value) {
        Ok(event) => Ok((event, seq)),
        Err(e) => Err(FrameError::Unknown {
            kind,
            error: e.to_string(),
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    Json(String),
    Unknown { kind: String, error: String },
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::Json(e) => write!(f, "bad frame: {e}"),
            FrameError::Unknown { kind, error } => write!(f, "event {kind}: {error}"),
        }
    }
}

impl std::error::Error for FrameError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_simple_events() {
        let (e, seq) = parse_frame(r#"{"type":"Authenticated","seq":3}"#).unwrap();
        assert!(matches!(e, EventV1::Authenticated));
        assert_eq!(seq, Some(3));
        let (e, _) = parse_frame(r#"{"type":"ChannelStartTyping","id":"C","user":"U"}"#).unwrap();
        assert!(matches!(e, EventV1::ChannelStartTyping { .. }));
    }

    #[test]
    fn unknown_events_are_soft_errors() {
        match parse_frame(r#"{"type":"FromTheFuture","x":1}"#) {
            Err(FrameError::Unknown { kind, .. }) => assert_eq!(kind, "FromTheFuture"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn client_messages_serialise_like_the_server_expects() {
        let m = ClientMessage::Authenticate {
            token: "t".into(),
            intents: None,
            resumable: true,
        };
        let v: serde_json::Value = serde_json::to_value(&m).unwrap();
        assert_eq!(v["type"], "Authenticate");
        assert_eq!(v["resumable"], true);
    }
}

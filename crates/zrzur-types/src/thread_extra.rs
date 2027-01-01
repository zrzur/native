//! Private threads and the quiet time of threads: fields the pinned backend
//! models do not know yet. Read from the raw JSON and kept by channel, like
//! [`crate::role_name_style`]. An old server sends none of it.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

/// Minutes a thread may be quiet before it is archived, unless the channel or
/// the thread says otherwise
pub const DEFAULT_QUIET: u32 = 3 * 24 * 60;
/// What can be chosen: an hour, a day, three days, a week
pub const QUIET: [u32; 4] = [60, 24 * 60, DEFAULT_QUIET, 7 * 24 * 60];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadExtra {
    /// Only the people added (and moderators) see it
    pub private: bool,
    /// Of a thread
    pub quiet: Option<u32>,
    /// Of a channel, for the threads made in it
    pub default_quiet: Option<u32>,
    /// Forum post kept at the top of its forum
    pub pinned: bool,
    /// Announcement channel: others can follow it
    pub announcement: bool,
}

static REGISTRY: LazyLock<Mutex<HashMap<String, ThreadExtra>>> = LazyLock::new(Default::default);

fn minutes(v: Option<&Value>) -> Option<u32> {
    v.and_then(Value::as_u64)
        .and_then(|m| u32::try_from(m).ok())
}

/// Notes one channel. `whole`: all of it was sent, so what is missing is not
/// set; else only what is there changed.
fn note_channel(id: &str, c: &Value, whole: bool) {
    let Ok(mut r) = REGISTRY.lock() else { return };
    let mut extra = if whole {
        ThreadExtra::default()
    } else {
        r.get(id).copied().unwrap_or_default()
    };
    if let Some(thread) = c.get("thread").filter(|t| t.is_object()) {
        extra.private = thread
            .get("private")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        extra.quiet = minutes(thread.get("auto_archive_minutes"));
        extra.pinned = thread
            .get("pinned")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    if let Some(quiet) = minutes(c.get("default_auto_archive_minutes")) {
        extra.default_quiet = Some(quiet);
    }
    if let Some(news) = c.get("announcement").and_then(Value::as_bool) {
        extra.announcement = news;
    }
    if extra == ThreadExtra::default() {
        r.remove(id);
    } else {
        r.insert(id.to_owned(), extra);
    }
}

/// Looks through an answer or an event for channels
pub fn note_value(v: &Value) {
    match v {
        Value::Object(o) => {
            if o.contains_key("channel_type") {
                if let Some(id) = o.get("_id").and_then(Value::as_str) {
                    note_channel(id, v, true);
                }
                return;
            }
            let id = o.get("id").and_then(Value::as_str);
            match (o.get("type").and_then(Value::as_str), id) {
                (Some("ChannelUpdate"), Some(id)) => {
                    if let Some(data) = o.get("data") {
                        note_channel(id, data, false);
                    }
                }
                (Some("ChannelDelete"), Some(id)) => {
                    if let Ok(mut r) = REGISTRY.lock() {
                        r.remove(id);
                    }
                }
                _ => {
                    for key in ["channels", "channel", "posts", "v"] {
                        if let Some(v) = o.get(key) {
                            note_value(v);
                        }
                    }
                }
            }
        }
        Value::Array(a) => a.iter().for_each(note_value),
        _ => {}
    }
}

/// Which events can say something about it
pub fn frame_matters(kind: &str) -> bool {
    matches!(
        kind,
        "Ready" | "ChannelCreate" | "ChannelUpdate" | "ChannelDelete" | "ServerCreate" | "Bulk"
    )
}

/// A REST answer's bytes: looked through only when they hold a channel
pub fn note_bytes(bytes: &[u8]) {
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    if has(b"\"channel_type\"")
        && (has(b"\"auto_archive_minutes\"")
            || has(b"\"default_auto_archive_minutes\"")
            || has(b"\"private\"")
            || has(b"\"pinned\""))
        && let Ok(v) = serde_json::from_slice::<Value>(bytes)
    {
        note_value(&v);
    }
}

pub fn of(channel: &str) -> ThreadExtra {
    REGISTRY
        .lock()
        .ok()
        .and_then(|r| r.get(channel).copied())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn channels_threads_and_changes() {
        note_value(&json!({ "type": "Ready", "channels": [
            { "channel_type": "TextChannel", "_id": "te-c", "default_auto_archive_minutes": 60 },
            { "channel_type": "TextChannel", "_id": "te-t", "thread": { "private": true, "auto_archive_minutes": 1440 } },
            { "channel_type": "TextChannel", "_id": "te-old", "thread": { "archived": false } },
        ] }));
        assert_eq!(
            of("te-c"),
            ThreadExtra {
                default_quiet: Some(60),
                ..Default::default()
            }
        );
        assert_eq!(
            of("te-t"),
            ThreadExtra {
                private: true,
                quiet: Some(1440),
                ..Default::default()
            }
        );
        assert_eq!(of("te-old"), ThreadExtra::default());
        // a change of something else keeps it
        note_value(
            &json!({ "type": "ChannelUpdate", "id": "te-t", "data": { "name": "x" }, "clear": [] }),
        );
        assert!(of("te-t").private);
        note_value(
            &json!({ "type": "ChannelUpdate", "id": "te-t", "data": { "thread": { "private": true, "auto_archive_minutes": 60 } } }),
        );
        assert_eq!(of("te-t").quiet, Some(60));
        note_value(&json!({ "type": "Bulk", "v": [{ "type": "ChannelDelete", "id": "te-t" }] }));
        assert_eq!(of("te-t"), ThreadExtra::default());
        note_bytes(br#"[{"channel_type":"TextChannel","_id":"te-r","thread":{"private":true}}]"#);
        assert!(of("te-r").private);
        note_value(
            &json!({ "type": "ChannelUpdate", "id": "te-n", "data": { "announcement": true } }),
        );
        assert!(of("te-n").announcement);
        // the posts of a forum
        note_bytes(br#"{"posts":[{"channel_type":"TextChannel","_id":"te-p","thread":{"pinned":true}}],"first_messages":[]}"#);
        assert!(of("te-p").pinned);
        note_value(
            &json!({ "type": "ChannelUpdate", "id": "te-p", "data": { "thread": { "archived": false } } }),
        );
        assert!(!of("te-p").pinned);
    }
}

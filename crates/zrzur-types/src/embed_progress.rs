//! A bot embed's live progress bar (proposal 0050): the bot sends once
//!
//! ```json
//! "progress": { "started_at": "2026-12-18T20:00:00Z", "duration_ms": 219000, "paused_at": null }
//! ```
//!
//! and every client moves the bar itself, no message edits. The pinned
//! backend models do not carry the field yet, so it is read here from the
//! raw JSON (events socket frames and REST answers that contain it) and kept
//! by message id and embed index. Absent or invalid: nothing is kept, the
//! card draws as before. Additive: old clients ignore the field.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

/// The longest bar accepted: one day (the proposal's validation limit).
pub const MAX_DURATION_MS: u64 = 24 * 60 * 60 * 1000;
/// How many embeds are remembered (oldest forgotten first).
const KEEP: usize = 4096;

/// One embed's live progress, in Unix milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub started_at: i64,
    pub duration_ms: u64,
    pub paused_at: Option<i64>,
}

/// Where the bar stands at `now` (Unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    pub elapsed_ms: u64,
    pub duration_ms: u64,
    pub paused: bool,
    /// it reached its end: no more ticks
    pub ended: bool,
}

impl At {
    pub fn ratio(&self) -> f32 {
        if self.duration_ms == 0 {
            0.
        } else {
            (self.elapsed_ms as f64 / self.duration_ms as f64).clamp(0., 1.) as f32
        }
    }
    /// It still moves: the client redraws it once a second.
    pub fn running(&self) -> bool {
        !self.paused && !self.ended
    }
}

impl Progress {
    /// Reads the JSON object a bot sent; `None` when anything is off.
    pub fn from_json(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let started_at = time_ms(o.get("started_at")?)?;
        let duration_ms = o
            .get("duration_ms")?
            .as_u64()
            .filter(|d| (1..=MAX_DURATION_MS).contains(d))?;
        let paused_at = match o.get("paused_at") {
            None | Some(Value::Null) => None,
            Some(t) => Some(time_ms(t)?),
        };
        Some(Self {
            started_at,
            duration_ms,
            paused_at,
        })
    }

    pub fn at(&self, now_ms: i64) -> At {
        let to = self.paused_at.unwrap_or(now_ms);
        let elapsed = (to - self.started_at).max(0) as u64;
        let elapsed_ms = elapsed.min(self.duration_ms);
        At {
            elapsed_ms,
            duration_ms: self.duration_ms,
            paused: self.paused_at.is_some(),
            ended: elapsed >= self.duration_ms,
        }
    }
}

/// ISO 8601 text or Unix milliseconds.
fn time_ms(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().filter(|t| *t > 0),
        Value::String(s) => {
            let t = iso8601_timestamp::Timestamp::parse(s.trim())?;
            let ms = t
                .duration_since(iso8601_timestamp::Timestamp::UNIX_EPOCH)
                .whole_milliseconds();
            i64::try_from(ms).ok().filter(|t| *t > 0)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Registry {
    by_message: HashMap<String, Vec<(usize, Progress)>>,
    order: VecDeque<String>,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);

/// Records the embeds of one message (replacing what was kept for it).
fn record(id: &str, embeds: &[Value]) {
    let found: Vec<(usize, Progress)> = embeds
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            e.get("progress")
                .and_then(Progress::from_json)
                .map(|p| (i, p))
        })
        .collect();
    let Ok(mut r) = REGISTRY.lock() else { return };
    if found.is_empty() {
        if r.by_message.remove(id).is_some() {
            r.order.retain(|m| m != id);
        }
        return;
    }
    if r.by_message.insert(id.to_owned(), found).is_none() {
        r.order.push_back(id.to_owned());
        while r.order.len() > KEEP {
            if let Some(old) = r.order.pop_front() {
                r.by_message.remove(&old);
            }
        }
    }
}

/// Looks through any JSON (an events frame, a REST answer) for messages
/// and their embeds: `{"_id", "embeds"}` objects and `MessageUpdate`
/// events (`{"id", "data": {"embeds"}}`).
pub fn note_value(v: &Value) {
    match v {
        Value::Object(o) => {
            if let (Some(Value::String(id)), Some(Value::Array(embeds))) =
                (o.get("_id"), o.get("embeds"))
            {
                record(id, embeds);
            }
            if o.get("type").and_then(Value::as_str) == Some("MessageUpdate")
                && let (Some(Value::String(id)), Some(Value::Array(embeds))) =
                    (o.get("id"), o.get("data").and_then(|d| d.get("embeds")))
            {
                record(id, embeds);
            }
            for child in o.values() {
                if child.is_object() || child.is_array() {
                    note_value(child);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(note_value),
        _ => {}
    }
}

/// A REST answer's bytes: looked through only when they hold the field.
pub fn note_bytes(bytes: &[u8]) {
    if bytes.windows(10).any(|w| w == b"\"progress\"")
        && let Ok(v) = serde_json::from_slice::<Value>(bytes)
    {
        note_value(&v);
    }
}

/// The live progress of a message's embed (`index` in its `embeds`).
pub fn get(message: &str, index: usize) -> Option<Progress> {
    let r = REGISTRY.lock().ok()?;
    r.by_message
        .get(message)?
        .iter()
        .find(|(i, _)| *i == index)
        .map(|(_, p)| *p)
}

/// Sets one directly (the desktop's local demo card; tests).
pub fn set(message: &str, index: usize, progress: Progress) {
    let Ok(mut r) = REGISTRY.lock() else { return };
    let list = r.by_message.entry(message.to_owned()).or_default();
    list.retain(|(i, _)| *i != index);
    list.push((index, progress));
    if !r.order.iter().any(|m| m == message) {
        r.order.push_back(message.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_iso_and_milliseconds() {
        let p = Progress::from_json(
            &json!({ "started_at": "2026-12-18T20:00:00Z", "duration_ms": 219000 }),
        )
        .unwrap();
        assert_eq!(p.started_at, 1_797_624_000_000);
        assert_eq!(p.duration_ms, 219_000);
        assert_eq!(p.paused_at, None);
        let p = Progress::from_json(
            &json!({ "started_at": 1000, "duration_ms": 5000, "paused_at": 3000 }),
        )
        .unwrap();
        assert_eq!(
            p,
            Progress {
                started_at: 1000,
                duration_ms: 5000,
                paused_at: Some(3000)
            }
        );
        // explicit null: running
        assert!(
            Progress::from_json(
                &json!({ "started_at": 1000, "duration_ms": 5000, "paused_at": null })
            )
            .unwrap()
            .paused_at
            .is_none()
        );
    }

    #[test]
    fn refuses_what_is_off() {
        assert!(Progress::from_json(&json!({ "duration_ms": 5000 })).is_none());
        assert!(Progress::from_json(&json!({ "started_at": 1000, "duration_ms": 0 })).is_none());
        assert!(
            Progress::from_json(&json!({ "started_at": 1000, "duration_ms": MAX_DURATION_MS + 1 }))
                .is_none()
        );
        assert!(
            Progress::from_json(&json!({ "started_at": "yesterday", "duration_ms": 5000 }))
                .is_none()
        );
        assert!(
            Progress::from_json(
                &json!({ "started_at": 1000, "duration_ms": 5000, "paused_at": "x" })
            )
            .is_none()
        );
        assert!(Progress::from_json(&json!("0:44 / 3:39")).is_none());
    }

    #[test]
    fn where_it_stands() {
        let p = Progress {
            started_at: 10_000,
            duration_ms: 200_000,
            paused_at: None,
        };
        let at = p.at(54_000);
        assert_eq!(at.elapsed_ms, 44_000);
        assert!(at.running());
        assert!((at.ratio() - 0.22).abs() < 1e-6);
        // before the start: zero; after the end: full and stopped
        assert_eq!(p.at(0).elapsed_ms, 0);
        let end = p.at(500_000);
        assert_eq!(end.elapsed_ms, 200_000);
        assert!(end.ended && !end.running());
        // paused: frozen at the pause, whatever the time
        let paused = Progress {
            paused_at: Some(30_000),
            ..p
        };
        assert_eq!(paused.at(999_999).elapsed_ms, 20_000);
        assert!(paused.at(999_999).paused && !paused.at(999_999).running());
    }

    #[test]
    fn found_in_frames_and_answers_and_replaced_on_edit() {
        let msg = json!({
            "type": "Message", "_id": "M1", "channel": "C",
            "embeds": [
                { "type": "Text", "title": "Now playing" },
                { "type": "Text", "progress": { "started_at": 1000, "duration_ms": 5000 } }
            ]
        });
        note_value(&msg);
        assert_eq!(get("M1", 1).map(|p| p.duration_ms), Some(5000));
        assert_eq!(get("M1", 0), None);
        // an edit pauses it
        note_value(
            &json!({ "type": "MessageUpdate", "id": "M1", "channel": "C", "data": { "embeds": [
            { "type": "Text", "progress": { "started_at": 1000, "duration_ms": 5000, "paused_at": 2000 } }
        ] } }),
        );
        assert_eq!(get("M1", 0).and_then(|p| p.paused_at), Some(2000));
        assert_eq!(get("M1", 1), None);
        // an edit without it: gone
        note_value(
            &json!({ "type": "MessageUpdate", "id": "M1", "data": { "embeds": [ { "type": "Text" } ] } }),
        );
        assert_eq!(get("M1", 0), None);
        // a fetched page of messages (REST)
        note_bytes(br#"{"messages":[{"_id":"M2","embeds":[{"type":"Text","progress":{"started_at":"2026-12-18T20:00:00Z","duration_ms":1000}}]}]}"#);
        assert!(get("M2", 0).is_some());
        // an edit of other fields only (no embeds) keeps it
        note_value(&json!({ "type": "MessageUpdate", "id": "M2", "data": { "content": "x" } }));
        assert!(get("M2", 0).is_some());
    }
}

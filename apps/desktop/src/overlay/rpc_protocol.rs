//! (lane overlay) Ported from the Tauri desktop app's
//! `src-tauri/src/activity/protocol.rs` (Zrzur's own code), unchanged but
//! for the activity types, which follow here from its `detection.rs`.

//! The local presence protocol many games already speak (was `frames.ts`
//! and `rpcProtocol.ts`): an 8-byte header (opcode, then payload length,
//! both unsigned 32-bit little endian), then that many bytes of UTF-8 JSON;
//! the handshake, `SET_ACTIVITY`, ping and close. Pure: it takes bytes and
//! gives back frames to send and what changed.
//!
//! Written from the protocol as games use it; no code from any other app.
//! Privacy: an app learns nothing about the person. The `READY` answer
//! carries a placeholder user (some game libraries refuse an answer without
//! one), never the account's id, name or picture.

use serde_json::{json, Map, Value};

use serde::{Deserialize, Serialize};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

/// Largest payload accepted (an activity is well under 2 KiB)
pub const MAX_PAYLOAD: usize = 64 * 1024;
/// Most bytes kept waiting for the rest of a frame
const MAX_BUFFERED: usize = MAX_PAYLOAD + 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub op: u32,
    pub data: Value,
}

/// Why a connection is closed
#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    TooLarge,
    BadOpcode,
    BadJson,
    BadPayload,
}

pub fn encode_frame(op: u32, data: &Value) -> Vec<u8> {
    let body = if data.is_null() {
        b"{}".to_vec()
    } else {
        serde_json::to_vec(data).unwrap_or_else(|_| b"{}".to_vec())
    };
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Collects bytes from a socket and hands out whole frames. Anything that
/// is not the protocol (an unknown opcode, a payload over `MAX_PAYLOAD`,
/// text that is not a JSON object) is an error: the caller closes the
/// connection then; nothing is kept.
#[derive(Default)]
pub struct FrameReader {
    buffer: Vec<u8>,
}

impl FrameReader {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Frame>, FrameError> {
        if self.buffer.len() + chunk.len() > MAX_BUFFERED {
            self.buffer.clear();
            return Err(FrameError::TooLarge);
        }
        self.buffer.extend_from_slice(chunk);
        let mut frames = Vec::new();
        while self.buffer.len() >= 8 {
            let op = u32::from_le_bytes(self.buffer[0..4].try_into().unwrap());
            let length = u32::from_le_bytes(self.buffer[4..8].try_into().unwrap()) as usize;
            if op > OP_PONG {
                self.buffer.clear();
                return Err(FrameError::BadOpcode);
            }
            if length > MAX_PAYLOAD {
                self.buffer.clear();
                return Err(FrameError::TooLarge);
            }
            if self.buffer.len() < 8 + length {
                break;
            }
            let body: Vec<u8> = self.buffer.drain(..8 + length).skip(8).collect();
            let data: Value = match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(_) => {
                    self.buffer.clear();
                    return Err(FrameError::BadJson);
                }
            };
            if !data.is_object() {
                self.buffer.clear();
                return Err(FrameError::BadPayload);
            }
            frames.push(Frame { op, data });
        }
        Ok(frames)
    }

    /// Bytes waiting for the rest of a frame
    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.buffer.len()
    }
}

/* The server's text rule */

/// Unicode format characters (category Cf), as the server removes them
fn is_format(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2
        | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// The server's rule for shown text (backend `util::activity::hidden_char`):
/// control characters and line or paragraph separators become spaces,
/// format characters (bidi overrides and isolates, zero-width spaces, the
/// byte order mark, tags) go; the zero-width joiner and non-joiner stay.
pub fn clean_text(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                Some(' ')
            } else if is_format(c) && c != '\u{200C}' && c != '\u{200D}' {
                None
            } else {
                Some(c)
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

const TEXT_MAX: usize = 128;
const LABEL_MAX: usize = 32;
const URL_MAX: usize = 512;

pub fn text(value: Option<&Value>, max: usize) -> Option<String> {
    let clean = clean_text(value?.as_str()?);
    if clean.is_empty() {
        return None;
    }
    Some(
        clean
            .chars()
            .take(max)
            .collect::<String>()
            .trim()
            .to_string(),
    )
}

fn https_url(value: Option<&Value>) -> Option<String> {
    let url = value?.as_str()?.trim();
    if url.len() > URL_MAX || !url.starts_with("https://") {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    (parsed.scheme() == "https"
        && parsed.host_str().is_some_and(|h| !h.is_empty())
        && parsed.username().is_empty())
    .then(|| url.to_string())
}

/// Milliseconds since 1970 as an ISO time, as JavaScript writes it
/// (`2026-11-25T10:00:00.000Z`)
pub fn iso_time(ms: i64) -> Option<String> {
    // JavaScript dates end at ±8.64e15 ms
    if !(0..=8_640_000_000_000_000).contains(&ms) {
        return None;
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    // days to a civil date (H. Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    if y > 9999 {
        return None;
    }
    Some(format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    ))
}

pub fn now_iso() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    iso_time(ms).unwrap_or_default()
}

/// Seconds or milliseconds since 1970 (games send both) to an ISO time
pub fn time_of(value: Option<&Value>) -> Option<String> {
    let v = value?.as_f64()?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    let ms = if v < 1e12 { v * 1000.0 } else { v };
    iso_time(ms.floor() as i64)
}

/// The numbers games send for the kind of activity
fn type_of(number: i64) -> Option<&'static str> {
    Some(match number {
        0 => "Playing",
        1 => "Streaming",
        2 => "Listening",
        3 => "Watching",
        5 => "Competing",
        _ => return None,
    })
}

/// Turn an activity as games send it into Zrzur's shape. Picture keys that
/// are not `https://` addresses mean pictures uploaded to another service:
/// they are left out. The name comes from the app or, when missing, from
/// what the desktop knows about the program (the caller fills it).
pub fn to_data_activity(raw: &Value) -> Option<DataActivity> {
    let a = raw.as_object()?;
    let empty = Map::new();
    let timestamps = a
        .get("timestamps")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let assets = a.get("assets").and_then(Value::as_object).unwrap_or(&empty);
    let buttons: Vec<Button> = a
        .get("buttons")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|b| {
                    let b = b.as_object()?;
                    Some(Button {
                        label: text(b.get("label"), LABEL_MAX)?,
                        url: https_url(b.get("url"))?,
                    })
                })
                .take(2)
                .collect()
        })
        .unwrap_or_default();
    // a number as games send it, or Zrzur's own name (our extensions say
    // "Using" for an editor or a browser)
    let kind = match a.get("type") {
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|f| f.fract() == 0.0)
            .and_then(|f| type_of(f as i64)),
        Some(Value::String(s)) => [
            "Playing",
            "Streaming",
            "Listening",
            "Watching",
            "Competing",
            "Using",
        ]
        .into_iter()
        .find(|k| k == s),
        _ => None,
    }
    .unwrap_or("Playing");
    let start = time_of(timestamps.get("start"));
    let end =
        time_of(timestamps.get("end")).filter(|end| start.as_ref().is_none_or(|start| end > start));
    Some(DataActivity {
        kind: kind.into(),
        name: text(a.get("name"), TEXT_MAX),
        details: text(a.get("details"), TEXT_MAX),
        state: text(a.get("state"), TEXT_MAX),
        started_at: start,
        ends_at: end,
        application_id: None,
        large_image: https_url(assets.get("large_image")),
        large_text: text(assets.get("large_text"), TEXT_MAX),
        small_image: https_url(assets.get("small_image")),
        small_text: text(assets.get("small_text"), TEXT_MAX),
        buttons,
    })
}

/// Ids only Zrzur's own parts may use
pub const RESERVED_CLIENT_IDS: [&str; 2] = ["zrzur", "zrzur-browser-extension"];

/// A client id: what the app calls itself; short and plain
fn client_id_of(value: Option<&Value>) -> Option<String> {
    let id = match value? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let plain = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    (plain && !RESERVED_CLIENT_IDS.contains(&id.to_lowercase().as_str())).then_some(id)
}

/// What the connection did
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Ready {
        client_id: String,
    },
    /// `activity: None`: the app cleared its activity
    Activity {
        client_id: String,
        pid: Option<u32>,
        activity: Option<Box<DataActivity>>,
    },
    Close,
}

#[derive(Debug, Default)]
pub struct Step {
    pub send: Vec<Frame>,
    pub changes: Vec<Change>,
    pub close: bool,
}

fn closing(code: u32, message: &str) -> Step {
    Step {
        send: vec![Frame {
            op: OP_CLOSE,
            data: json!({ "code": code, "message": message }),
        }],
        changes: vec![Change::Close],
        close: true,
    }
}

/// A placeholder: apps never learn who is signed in
fn placeholder_user() -> Value {
    json!({
        "id": "0", "username": "zrzur", "discriminator": "0", "global_name": null,
        "avatar": null, "bot": false, "flags": 0, "premium_type": 0
    })
}

/// The state of one connection
#[derive(Default)]
pub struct Connection {
    pub client_id: Option<String>,
    /// On the common-name pipe, games expect a fuller `READY` answer (a
    /// placeholder user and empty hosts), kept only there for interop;
    /// Zrzur's own pipe answers with the version alone.
    compat: bool,
}

impl Connection {
    pub fn new(compat: bool) -> Self {
        Connection {
            client_id: None,
            compat,
        }
    }

    pub fn receive(&mut self, frame: &Frame) -> Step {
        let data = &frame.data;
        let Some(client_id) = self.client_id.clone() else {
            if frame.op != OP_HANDSHAKE {
                return closing(1003, "handshake first");
            }
            let id = client_id_of(data.get("client_id"));
            let version = match data.get("v") {
                None | Some(Value::Null) => Some(1.0),
                Some(Value::Number(n)) => n.as_f64(),
                Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
                _ => None,
            };
            let (Some(id), Some(1.0)) = (id, version) else {
                return closing(4000, "invalid client id or version");
            };
            self.client_id = Some(id.clone());
            let ready = if self.compat {
                json!({
                    "v": 1,
                    "config": { "cdn_host": "", "api_endpoint": "", "environment": "production" },
                    "user": placeholder_user(),
                })
            } else {
                json!({ "v": 1 })
            };
            return Step {
                send: vec![Frame {
                    op: OP_FRAME,
                    data: json!({ "cmd": "DISPATCH", "evt": "READY", "nonce": null, "data": ready }),
                }],
                changes: vec![Change::Ready { client_id: id }],
                close: false,
            };
        };
        match frame.op {
            OP_PING => Step {
                send: vec![Frame {
                    op: OP_PONG,
                    data: data.clone(),
                }],
                ..Default::default()
            },
            OP_CLOSE => Step {
                changes: vec![Change::Close],
                close: true,
                ..Default::default()
            },
            OP_HANDSHAKE => closing(1003, "already shook hands"),
            OP_FRAME => {
                let nonce = data.get("nonce").cloned().unwrap_or(Value::Null);
                if data.get("cmd").and_then(Value::as_str) != Some("SET_ACTIVITY") {
                    let cmd = data
                        .get("cmd")
                        .and_then(Value::as_str)
                        .map(|c| Value::from(c.chars().take(32).collect::<String>()))
                        .unwrap_or(Value::Null);
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": cmd, "evt": "ERROR", "nonce": nonce,
                                "data": { "code": 4000, "message": "only SET_ACTIVITY is supported" } }),
                        }],
                        ..Default::default()
                    };
                }
                let args = data.get("args").cloned().unwrap_or(json!({}));
                let pid = args
                    .get("pid")
                    .and_then(Value::as_f64)
                    .filter(|p| p.fract() == 0.0 && *p > 0.0 && *p <= u32::MAX as f64)
                    .map(|p| p as u32);
                let raw = args.get("activity").cloned().unwrap_or(Value::Null);
                if raw.is_null() {
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce, "data": null }),
                        }],
                        changes: vec![Change::Activity {
                            client_id,
                            pid,
                            activity: None,
                        }],
                        close: false,
                    };
                }
                let Some(activity) = to_data_activity(&raw) else {
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": nonce,
                                "data": { "code": 4000, "message": "activity is not an object" } }),
                        }],
                        ..Default::default()
                    };
                };
                Step {
                    send: vec![Frame {
                        op: OP_FRAME,
                        data: json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce, "data": raw }),
                    }],
                    changes: vec![Change::Activity {
                        client_id,
                        pid,
                        activity: Some(Box::new(activity)),
                    }],
                    close: false,
                }
            }
            _ => Step {
                changes: vec![Change::Close],
                close: true,
                ..Default::default()
            },
        }
    }
}


#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct DataActivity {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Button {
    pub label: String,
    pub url: String,
}

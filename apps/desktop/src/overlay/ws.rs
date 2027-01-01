//! Ported from the Tauri desktop app (`src-tauri/src/activity/websocket.rs`,
//! as it is), with the server (`mod.rs` `start_extension_server`) at the end
//! on plain threads.
//!
//! The smallest WebSocket server the browser extension needs (RFC 6455;
//! was `websocket.ts` and `sites.ts`): the opening handshake, text frames
//! from the client (always masked), text frames back, ping/pong and close.
//! Written here so no library is added. Pure, so the tests check it.
//!
//! Who may connect:
//! - only the loopback address (the server listens on 127.0.0.1 alone);
//! - only a browser extension: the `Origin` header must be
//!   `chrome-extension://<id>` or `moz-extension://<id>`, never a web page,
//!   never a wildcard, never missing;
//! - after pairing, only the origin that was paired (`pairedOrigins`).

use std::collections::HashMap;

use super::rpc_protocol::{DataActivity, clean_text, now_iso};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Largest message accepted from the extension
pub const MAX_MESSAGE: usize = 16 * 1024;
/// Largest handshake request
pub const MAX_HANDSHAKE: usize = 8 * 1024;

/// Whether an origin is a browser extension at all
pub fn is_extension_origin(origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return false };
    let Some(id) = origin
        .strip_prefix("chrome-extension://")
        .or_else(|| origin.strip_prefix("moz-extension://"))
    else {
        return false;
    };
    (8..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether this origin may talk: an extension origin, and either one of the
/// paired origins (exact match) or a new one while a pairing code is shown
pub fn origin_allowed(origin: Option<&str>, paired: &[String], pairing: bool) -> bool {
    if !is_extension_origin(origin) {
        return false;
    }
    paired.iter().any(|p| Some(p.as_str()) == origin) || pairing
}

/// A six-digit pairing code, shown in Zrzur's settings. Its randomness is
/// the system's (the keys std draws for each hasher); a code lives five
/// minutes and is dropped after five wrong tries.
pub fn new_pairing_code() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    format!("{:06}", h.finish() % 1_000_000)
}

/// Compare a code without telling by the time taken how close it was
pub fn code_matches(expected: Option<&str>, given: Option<&str>) -> bool {
    let (Some(e), Some(g)) = (expected, given) else {
        return false;
    };
    if e.is_empty() || e.len() != g.len() {
        return false;
    }
    e.bytes()
        .zip(g.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

#[derive(Debug, PartialEq)]
pub enum Handshake {
    Ok { origin: String, response: String },
    Refused { status: u16, response: String },
}

fn refuse(status: u16, reason: &str) -> Handshake {
    Handshake::Refused {
        status,
        response: format!(
            "HTTP/1.1 {status} {reason}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        ),
    }
}

/// Read the opening request (without its closing blank line) and answer it
pub fn handshake(request: &str, allow: impl Fn(Option<&str>) -> bool) -> Handshake {
    if request.len() > MAX_HANDSHAKE {
        return refuse(431, "Request Header Fields Too Large");
    }
    let mut lines = request.split("\r\n");
    if lines.next() != Some("GET / HTTP/1.1") {
        return refuse(400, "Bad Request");
    }
    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        let Some(at) = line.find(':').filter(|at| *at > 0) else {
            continue;
        };
        let name = line[..at].trim().to_lowercase();
        // no repeated headers
        if headers
            .insert(name, line[at + 1..].trim().to_string())
            .is_some()
        {
            return refuse(400, "Bad Request");
        }
    }
    let h = |k: &str| headers.get(k).map(String::as_str);
    if h("upgrade").map(str::to_lowercase).as_deref() != Some("websocket") {
        return refuse(400, "Bad Request");
    }
    let connection_upgrade = h("connection").is_some_and(|c| {
        c.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w.eq_ignore_ascii_case("upgrade"))
    });
    if !connection_upgrade {
        return refuse(400, "Bad Request");
    }
    if h("sec-websocket-version") != Some("13") {
        return refuse(426, "Upgrade Required");
    }
    let key = h("sec-websocket-key").unwrap_or("");
    let key_ok = key.len() == 24
        && key.ends_with("==")
        && key[..22]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/');
    if !key_ok {
        return refuse(400, "Bad Request");
    }
    // the browser always sends the extension's origin; nothing else comes in
    let origin = h("origin");
    if !allow(origin) {
        return refuse(403, "Forbidden");
    }
    let host = h("host").unwrap_or("");
    let host_ok = ["127.0.0.1:", "localhost:"].iter().any(|p| {
        host.strip_prefix(p).is_some_and(|port| {
            (2..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit())
        })
    });
    if !host_ok {
        return refuse(403, "Forbidden");
    }
    let accept = base64(&sha1(format!("{key}{GUID}").as_bytes()));
    Handshake::Ok {
        origin: origin.unwrap_or_default().to_string(),
        response: format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        ),
    }
}

#[derive(Debug, PartialEq)]
pub enum Message {
    Text(String),
    Ping(Vec<u8>),
    Close,
}

/// A close code and why
#[derive(Debug, PartialEq)]
pub struct WsError(pub u16);

/// Reads client frames; refuses unmasked, oversized and binary input
#[derive(Default)]
pub struct WsReader {
    buffer: Vec<u8>,
    parts: Vec<u8>,
    in_message: bool,
}

impl WsReader {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Message>, WsError> {
        if self.buffer.len() + chunk.len() > MAX_MESSAGE + 14 {
            return Err(WsError(1009));
        }
        self.buffer.extend_from_slice(chunk);
        let mut out = Vec::new();
        loop {
            if self.buffer.len() < 2 {
                break;
            }
            let (b0, b1) = (self.buffer[0], self.buffer[1]);
            let fin = b0 & 0x80 != 0;
            if b0 & 0x70 != 0 {
                return Err(WsError(1002));
            }
            let opcode = b0 & 0x0f;
            if b1 & 0x80 == 0 {
                return Err(WsError(1002));
            }
            let mut length = (b1 & 0x7f) as usize;
            let mut offset = 2;
            if length == 126 {
                if self.buffer.len() < 4 {
                    break;
                }
                length = u16::from_be_bytes([self.buffer[2], self.buffer[3]]) as usize;
                offset = 4;
            } else if length == 127 {
                return Err(WsError(1009));
            }
            if length > MAX_MESSAGE {
                return Err(WsError(1009));
            }
            if self.buffer.len() < offset + 4 + length {
                break;
            }
            let mask = [
                self.buffer[offset],
                self.buffer[offset + 1],
                self.buffer[offset + 2],
                self.buffer[offset + 3],
            ];
            let payload: Vec<u8> = self.buffer[offset + 4..offset + 4 + length]
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ mask[i % 4])
                .collect();
            self.buffer.drain(..offset + 4 + length);
            match opcode {
                0x0 | 0x1 => {
                    if opcode == 0x1 && self.in_message {
                        return Err(WsError(1002));
                    }
                    if opcode == 0x0 && !self.in_message {
                        return Err(WsError(1002));
                    }
                    self.in_message = true;
                    self.parts.extend(payload);
                    if self.parts.len() > MAX_MESSAGE {
                        return Err(WsError(1009));
                    }
                    if fin {
                        let text = String::from_utf8_lossy(&self.parts).into_owned();
                        self.parts.clear();
                        self.in_message = false;
                        out.push(Message::Text(text));
                    }
                }
                0x8 => {
                    out.push(Message::Close);
                    return Ok(out);
                }
                0x9 => {
                    if !fin || length > 125 {
                        return Err(WsError(1002));
                    }
                    out.push(Message::Ping(payload));
                }
                0xa => {}
                _ => return Err(WsError(1003)),
            }
        }
        Ok(out)
    }
}

/// A frame from the server (never masked)
pub fn encode_ws(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut out = if len < 126 {
        vec![0x80 | opcode, len as u8]
    } else {
        vec![0x80 | opcode, 126, (len >> 8) as u8, len as u8]
    };
    out.extend_from_slice(payload);
    out
}

pub fn text_frame(value: &serde_json::Value) -> Vec<u8> {
    encode_ws(0x1, value.to_string().as_bytes())
}

pub fn close_frame(code: u16) -> Vec<u8> {
    encode_ws(0x8, &code.to_be_bytes())
}

/* What the extension may report: one site (a domain, never an address or
a title), the name to show and the kind */

const SITE_KINDS: [&str; 5] = ["Watching", "Listening", "Using", "Playing", "Streaming"];

/// A plain domain: letters, digits, dots and dashes, no path, no port
pub fn clean_domain(value: Option<&str>) -> Option<String> {
    let lower = value?.trim().to_lowercase();
    let domain = lower.strip_prefix("www.").unwrap_or(&lower);
    let parts: Vec<&str> = domain.split('.').collect();
    let ok = domain.len() <= 253
        && parts.len() >= 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && !p.starts_with('-')
                && !p.ends_with('-')
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    ok.then(|| domain.to_string())
}

/// The activity for a site, or `None` to clear
pub fn site_activity(
    site: Option<&str>,
    name: Option<&str>,
    kind: Option<&str>,
) -> Option<DataActivity> {
    let domain = clean_domain(site)?;
    let clean = name.map(clean_text).unwrap_or_default();
    let shown = if clean.is_empty() {
        domain
    } else {
        clean
            .chars()
            .take(64)
            .collect::<String>()
            .trim()
            .to_string()
    };
    let kind = kind.filter(|k| SITE_KINDS.contains(k)).unwrap_or("Using");
    Some(DataActivity {
        kind: kind.into(),
        name: Some(shown),
        started_at: Some(now_iso()),
        ..Default::default()
    })
}

/* SHA-1 and base64 for the accept key alone (RFC 3174, RFC 4648) */

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/* The server (was `mod.rs` start_extension_server / serve_extension /
extension_message): 127.0.0.1 only, one thread per connection */

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use serde_json::{Map, Value, json};

use super::rpc::Event;

/// Ports tried for the extension, in order
pub const EXTENSION_PORTS: [u16; 3] = [48653, 48654, 48655];
/// The extension's app id and the name it is shown with
pub const EXTENSION_ID: &str = "zrzur-browser-extension";
pub const EXTENSION_NAME: &str = "Zrzur browser extension";
/// How long a pairing code lasts, and how many wrong tries it takes
pub const PAIRING_FOR: Duration = Duration::from_secs(5 * 60);
const PAIRING_TRIES: u32 = 5;
/// Paired browsers kept
const MAX_PAIRED: usize = 4;

/// Pairing state shared by the app and the connections
#[derive(Default)]
pub struct Pairing {
    pub code: Option<(String, Instant)>,
    pub misses: u32,
    /// Origins paired with a code (saved in `activity.json`)
    pub paired: Vec<String>,
}

impl Pairing {
    /// The code shown now, if it has not run out
    pub fn code(&self) -> Option<String> {
        self.code
            .as_ref()
            .filter(|(_, until)| Instant::now() < *until)
            .map(|(c, _)| c.clone())
    }
}

pub type Shared = Arc<Mutex<Pairing>>;

fn lock(p: &Shared) -> std::sync::MutexGuard<'_, Pairing> {
    p.lock().unwrap_or_else(|e| e.into_inner())
}

/// The listening socket; stops when dropped
pub struct ExtServer {
    stop: Arc<AtomicBool>,
    pub port: u16,
}

impl Drop for ExtServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // wake the waiting accept so it sees the flag
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(200),
        );
    }
}

impl ExtServer {
    pub fn start(pairing: Shared, tx: UnboundedSender<Event>) -> Option<ExtServer> {
        // loopback only: nothing on the network can reach it
        let (listener, port) = EXTENSION_PORTS
            .iter()
            .find_map(|p| TcpListener::bind(("127.0.0.1", *p)).ok().map(|l| (l, *p)))?;
        log::info!("activity: the browser extension can connect on 127.0.0.1:{port}");
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let open = Arc::new(AtomicUsize::new(0));
        // connection ids apart from the pipe's
        static NEXT: AtomicU64 = AtomicU64::new(1 << 40);
        std::thread::Builder::new()
            .name("activity-ext".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop2.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    if open.load(Ordering::Relaxed) >= 8 {
                        continue;
                    }
                    open.fetch_add(1, Ordering::Relaxed);
                    let (tx, pairing, open2, stop3) =
                        (tx.clone(), pairing.clone(), open.clone(), stop2.clone());
                    let conn = NEXT.fetch_add(1, Ordering::Relaxed);
                    let _ = std::thread::Builder::new()
                        .name("activity-ext-conn".into())
                        .spawn(move || {
                            serve(stream, conn, &pairing, &tx, &stop3);
                            let _ = tx.unbounded_send(Event::Closed { conn });
                            open2.fetch_sub(1, Ordering::Relaxed);
                        });
                }
            })
            .ok()?;
        Some(ExtServer { stop, port })
    }
}

fn serve(
    mut stream: TcpStream,
    conn: u64,
    pairing: &Shared,
    tx: &UnboundedSender<Event>,
    stop: &AtomicBool,
) {
    let mut buf = vec![0u8; 8192];
    // the opening request, within 30 seconds
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut request: Vec<u8> = Vec::new();
    let head_end = loop {
        let n = match stream.read(&mut buf) {
            Ok(n) if n > 0 => n,
            _ => return,
        };
        request.extend_from_slice(&buf[..n]);
        if request.len() > MAX_HANDSHAKE {
            return;
        }
        if let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
    };
    // the request's bytes as they are (latin1), as the browser sent them
    let head: String = request[..head_end].iter().map(|b| *b as char).collect();
    let answer = {
        let p = lock(pairing);
        let (code, paired) = (p.code().is_some(), p.paired.clone());
        handshake(&head, |o| origin_allowed(o, &paired, code))
    };
    let origin = match answer {
        Handshake::Refused { response, .. } => {
            let _ = stream.write_all(response.as_bytes());
            return;
        }
        Handshake::Ok { origin, response } => {
            if stream.write_all(response.as_bytes()).is_err() {
                return;
            }
            origin
        }
    };
    let paired = lock(pairing).paired.contains(&origin);
    if stream
        .write_all(&text_frame(&json!({ "type": "ready", "paired": paired })))
        .is_err()
    {
        return;
    }
    // wake now and then to see whether the server stopped
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reader = WsReader::default();
    let mut pending = request[head_end + 4..].to_vec();
    while !stop.load(Ordering::Relaxed) {
        let chunk = if pending.is_empty() {
            match stream.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => buf[..n].to_vec(),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(_) => return,
            }
        } else {
            std::mem::take(&mut pending)
        };
        let messages = match reader.push(&chunk) {
            Ok(m) => m,
            Err(e) => {
                let _ = stream.write_all(&close_frame(e.0));
                return;
            }
        };
        for message in messages {
            let reply = match message {
                Message::Close => {
                    let _ = stream.write_all(&close_frame(1000));
                    return;
                }
                Message::Ping(data) => {
                    if stream.write_all(&encode_ws(0xa, &data)).is_err() {
                        return;
                    }
                    continue;
                }
                Message::Text(text) => {
                    let Ok(Value::Object(data)) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    message_in(conn, &origin, &data, pairing, tx)
                }
            };
            if let Some(reply) = reply {
                if stream.write_all(&text_frame(&reply)).is_err() {
                    return;
                }
            }
        }
    }
    let _ = stream.write_all(&close_frame(1001));
}

/// One message from the extension: pairing, then the site it reports
fn message_in(
    conn: u64,
    origin: &str,
    data: &Map<String, Value>,
    pairing: &Shared,
    tx: &UnboundedSender<Event>,
) -> Option<Value> {
    let kind = data.get("type").and_then(Value::as_str);
    let mut p = lock(pairing);
    if kind == Some("pair") {
        let code = p.code();
        let given = data.get("code").and_then(Value::as_str);
        if code.is_some() && code_matches(code.as_deref(), given) {
            p.paired.retain(|o| o != origin);
            p.paired.push(origin.to_string());
            let skip = p.paired.len().saturating_sub(MAX_PAIRED);
            p.paired.drain(..skip);
            p.code = None;
            // paired on purpose with a code: shown without asking again
            let _ = tx.unbounded_send(Event::Paired {
                origins: p.paired.clone(),
            });
            return Some(json!({ "type": "paired" }));
        }
        // a code cannot be guessed: a few wrong tries and it is gone
        p.misses += 1;
        if p.misses >= PAIRING_TRIES && p.code.take().is_some() {
            let _ = tx.unbounded_send(Event::PairingOver);
        }
        return Some(json!({ "type": "pairFailed" }));
    }
    if !p.paired.iter().any(|o| o == origin) {
        return Some(json!({ "type": "notPaired" }));
    }
    drop(p);
    if kind == Some("site") {
        let s = |k: &str| data.get(k).and_then(Value::as_str);
        let activity = site_activity(s("site"), s("name"), s("kind")).map(Box::new);
        let _ = tx.unbounded_send(Event::Activity {
            conn,
            client_id: EXTENSION_ID.into(),
            pid: None,
            activity,
        });
    }
    None
}

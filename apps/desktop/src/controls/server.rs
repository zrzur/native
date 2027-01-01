//! The door for controllers: a WebSocket on 127.0.0.1 only, spoken as
//! docs/CALL-CONTROL.md says. Framing and handshake are the browser
//! extension's (`overlay/ws.rs`). One thread waits per connection and costs
//! nothing while nobody presses a key.
//!
//! Who may connect: a program of this computer, never a web page (a browser
//! always sends an `Origin`, and any `Origin` is refused). Who may do
//! something: a program the person allowed in the app.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::{Action, Now, To, Why};
use crate::overlay::ws::{
    Handshake, MAX_HANDSHAKE, Message, WsReader, close_frame, encode_ws, handshake, text_frame,
};

/// Tried in this order
pub const PORTS: [u16; 3] = [48663, 48664, 48665];
const MOST: usize = 4;
const HELLO_WITHIN: Duration = Duration::from_secs(10);
/// How long the person has for an answer
pub const ASK_FOR: Duration = Duration::from_secs(120);
const MAX_TEXT: usize = 4096;
const MAX_NAME: usize = 40;
const A_SECOND: usize = 10;

#[derive(Debug, PartialEq)]
pub enum Event {
    /// `known`: which permission it says it has, and its random number
    Hello {
        conn: u64,
        name: String,
        known: Option<(String, String)>,
    },
    /// It proved that it holds the token of this hash
    Proven {
        conn: u64,
        hash: String,
    },
    Do {
        conn: u64,
        action: Action,
        to: To,
        hold: bool,
    },
    Closed {
        conn: u64,
    },
}

/// 32 random bytes of the system as text
pub fn new_token() -> Option<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).ok()?;
    Some(b.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Which permission a hash is, told to whoever holds the port: worth nothing
pub fn id_of(hash: &str) -> String {
    self::hash(hash)[..16].to_owned()
}

/// HMAC-SHA256 with the token's hash as the key. The port is part of it, so
/// that nobody on another port can pass the words along.
fn proof(hash: &str, who: &str, port: u16, theirs: &str, ours: &str) -> String {
    let mut key = [0u8; 64];
    key[..hash.len().min(64)].copy_from_slice(&hash.as_bytes()[..hash.len().min(64)]);
    let inner = Sha256::new()
        .chain_update(key.map(|b| b ^ 0x36))
        .chain_update(format!("{who}:{port}:{theirs}:{ours}"))
        .finalize();
    let outer = Sha256::new()
        .chain_update(key.map(|b| b ^ 0x5c))
        .chain_update(inner)
        .finalize();
    outer.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// Both ways shut, and the thread that waits for the next word wakes up. On
/// Windows shutting alone leaves it waiting until the other side goes too, up
/// to two minutes, and so long its place is taken.
fn hang_up(stream: &TcpStream) {
    let _ = stream.shutdown(Shutdown::Both);
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket as _;
        // SAFETY: the socket is ours and open; nothing is written through the null
        unsafe {
            windows_sys::Win32::System::IO::CancelIoEx(
                stream.as_raw_socket() as _,
                std::ptr::null(),
            )
        };
    }
}

struct Conn {
    stream: TcpStream,
    /// The permission it says it has, and the proof it owes for that
    owes: Option<(String, String)>,
    /// The hash of its token once it is allowed; until then it hears nothing
    allowed: Option<String>,
}

impl Conn {
    fn send(&mut self, bytes: &[u8]) {
        if self.stream.write_all(bytes).is_err() {
            hang_up(&self.stream);
        }
    }

    fn close(&mut self) {
        let _ = self.stream.write_all(&close_frame(1000));
        hang_up(&self.stream);
    }
}

type Conns = Arc<Mutex<HashMap<u64, Conn>>>;

fn lock(c: &Conns) -> std::sync::MutexGuard<'_, HashMap<u64, Conn>> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

fn state_message(now: Now) -> Value {
    json!({
        "type": "state", "signedIn": now.signed_in, "inCall": now.in_call, "muted": now.muted,
        "deafened": now.deafened, "camera": now.camera, "sharing": now.sharing,
    })
}

/// Listens until dropped; dropping it cuts everybody off
pub struct Server {
    stop: Arc<AtomicBool>,
    conns: Conns,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for conn in lock(&self.conns).values_mut() {
            conn.close();
        }
        // wakes the waiting accept, so that it sees the flag
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(200),
        );
    }
}

impl Server {
    pub fn start(tx: UnboundedSender<Event>) -> Option<Server> {
        let listener = PORTS
            .iter()
            .find_map(|p| TcpListener::bind(("127.0.0.1", *p)).ok())?;
        Server::on(listener, tx)
    }

    fn on(listener: TcpListener, tx: UnboundedSender<Event>) -> Option<Server> {
        let port = listener.local_addr().ok()?.port();
        log::info!("controls: controllers can connect on 127.0.0.1:{port}");
        let stop = Arc::new(AtomicBool::new(false));
        let conns: Conns = Conns::default();
        let (stop2, conns2) = (stop.clone(), conns.clone());
        std::thread::Builder::new()
            .name("controls".into())
            .spawn(move || {
                static NEXT: AtomicU64 = AtomicU64::new(1);
                // those that only knock count too: they hold a thread
                let open = Arc::new(());
                for stream in listener.incoming() {
                    if stop2.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    if Arc::strong_count(&open) > MOST {
                        continue;
                    }
                    let (tx, conns, mine) = (tx.clone(), conns2.clone(), open.clone());
                    let id = NEXT.fetch_add(1, Ordering::Relaxed);
                    let _ = std::thread::Builder::new()
                        .name("controls-conn".into())
                        .spawn(move || {
                            serve(stream, id, &conns, &tx);
                            lock(&conns).remove(&id);
                            let _ = tx.unbounded_send(Event::Closed { conn: id });
                            drop(mine);
                        });
                }
            })
            .ok()?;
        Some(Server { stop, conns, port })
    }

    fn to(&self, conn: u64, value: &Value) {
        if let Some(c) = lock(&self.conns).get_mut(&conn) {
            c.send(&text_frame(value));
        }
    }

    pub fn ask(&self, conn: u64) {
        self.to(conn, &json!({ "type": "ask" }));
    }

    /// Zrzur shows that it knows the permission too, and asks for the proof
    pub fn prove(&self, conn: u64, hash: &str, theirs: &str) {
        let Some(ours) = new_token() else {
            return self.refuse(conn);
        };
        if let Some(c) = lock(&self.conns).get_mut(&conn) {
            c.owes = Some((
                hash.to_owned(),
                proof(hash, "controller", self.port, theirs, &ours),
            ));
            let mine = proof(hash, "zrzur", self.port, theirs, &ours);
            c.send(&text_frame(
                &json!({ "type": "prove", "nonce": ours, "proof": mine }),
            ));
        }
    }

    /// `token`: a new one, told this one time
    pub fn ready(&self, conn: u64, hash: &str, token: Option<&str>, now: Now) {
        let hello = match token {
            Some(token) => json!({ "type": "allowed", "token": token }),
            None => json!({ "type": "ready", "version": 1 }),
        };
        if let Some(c) = lock(&self.conns).get_mut(&conn) {
            c.allowed = Some(hash.to_owned());
            c.send(&text_frame(&hello));
            c.send(&text_frame(&state_message(now)));
        }
    }

    pub fn refuse(&self, conn: u64) {
        if let Some(c) = lock(&self.conns).get_mut(&conn) {
            c.send(&text_frame(&json!({ "type": "refused" })));
            c.close();
        }
    }

    pub fn tell(&self, now: Now) {
        let frame = text_frame(&state_message(now));
        for c in lock(&self.conns)
            .values_mut()
            .filter(|c| c.allowed.is_some())
        {
            c.send(&frame);
        }
    }

    pub fn answer(&self, conn: u64, action: Action, done: Result<(), Why>) {
        self.to(conn, &answer(action.name(), done));
    }

    /// The person took the permission back
    pub fn drop_token(&self, hash: &str) {
        for c in lock(&self.conns)
            .values_mut()
            .filter(|c| c.allowed.as_deref() == Some(hash))
        {
            // said, so that it does not come back at once and ask again
            c.send(&text_frame(&json!({ "type": "refused" })));
            c.close();
        }
    }
}

fn answer(action: &str, done: Result<(), Why>) -> Value {
    match done {
        Ok(()) => json!({ "type": "done", "action": action }),
        Err(why) => json!({ "type": "failed", "action": action, "why": why.name() }),
    }
}

/// The name as the person reads it: one line, nothing that turns the text round
fn clean_name(name: &str) -> String {
    let ok = |c: &char| {
        !c.is_control()
            && !matches!(*c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
    };
    name.chars()
        .filter(ok)
        .take(MAX_NAME)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn hello(conn: u64, text: &str) -> Option<Event> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v["type"] != "hello" || v["version"] != 1 {
        return None;
    }
    let name = clean_name(v["name"].as_str()?);
    let hex = |v: &Value, len: usize| {
        v.as_str()
            .filter(|t| t.len() == len && t.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned)
    };
    let known = hex(&v["id"], 16).zip(hex(&v["nonce"], 64));
    (!name.is_empty()).then_some(Event::Hello { conn, name, known })
}

/// `Err`: the answer to something that cannot be done
fn request(conn: u64, text: &str) -> Result<Event, Value> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let name = v["action"].as_str().unwrap_or("");
    let to = match v["to"].as_str() {
        None if v["to"].is_null() => Some(To::Toggle),
        Some("toggle") => Some(To::Toggle),
        Some("on") => Some(To::On),
        Some("off") => Some(To::Off),
        _ => None,
    };
    match (v["type"] == "do", Action::parse(name), to) {
        (true, Some(action), Some(to)) => Ok(Event::Do {
            conn,
            action,
            to,
            hold: v["hold"] == true,
        }),
        _ => Err(answer(&clean_name(name), Err(Why::Unknown))),
    }
}

fn serve(mut stream: TcpStream, id: u64, conns: &Conns, tx: &UnboundedSender<Event>) {
    let until = Instant::now() + HELLO_WITHIN;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_nodelay(true);
    let mut buf = [0u8; 2048];
    // a slow knocker gets the ten seconds once, not again with every byte
    let read = |stream: &mut TcpStream, buf: &mut [u8], limited: bool| -> Option<usize> {
        let left = limited.then(|| until.saturating_duration_since(Instant::now()));
        if left == Some(Duration::ZERO) {
            return None;
        }
        stream.set_read_timeout(left).ok()?;
        stream.read(buf).ok().filter(|n| *n > 0)
    };

    let mut request_bytes: Vec<u8> = Vec::new();
    let end = loop {
        let Some(n) = read(&mut stream, &mut buf, true) else {
            return;
        };
        request_bytes.extend_from_slice(&buf[..n]);
        if let Some(at) = request_bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if request_bytes.len() > MAX_HANDSHAKE {
            return;
        }
    };
    let head: String = request_bytes[..end].iter().map(|b| *b as char).collect();
    let response = match handshake(&head, |origin| origin.is_none()) {
        Handshake::Ok { response, .. } => response,
        Handshake::Refused { response, .. } => {
            let _ = stream.write_all(response.as_bytes());
            return;
        }
    };
    if stream.write_all(response.as_bytes()).is_err() {
        return;
    }
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    lock(conns).insert(
        id,
        Conn {
            stream: writer,
            owes: None,
            allowed: None,
        },
    );
    let send = |bytes: &[u8]| {
        if let Some(c) = lock(conns).get_mut(&id) {
            c.send(bytes);
        }
    };

    let mut reader = WsReader::default();
    let mut greeted = false;
    // one that owes a proof has the same ten seconds
    let mut proven = false;
    let mut recent: std::collections::VecDeque<Instant> = Default::default();
    let mut chunk = request_bytes[end + 4..].to_vec();
    loop {
        let messages = match reader.push(&chunk) {
            Ok(m) => m,
            Err(e) => return send(&close_frame(e.0)),
        };
        for message in messages {
            match message {
                Message::Close => return send(&close_frame(1000)),
                Message::Ping(p) => send(&encode_ws(0xA, &p)),
                Message::Text(t) if t.len() > MAX_TEXT => return send(&close_frame(1009)),
                Message::Text(t) if !greeted => {
                    let Some(event) = hello(id, &t) else {
                        return send(&close_frame(1008));
                    };
                    greeted = true;
                    let _ = tx.unbounded_send(event);
                }
                Message::Text(t) => {
                    // the proof: once, right or gone
                    // (a `let` of its own: the lock is free again before anything is sent)
                    let owes = lock(conns).get_mut(&id).and_then(|c| c.owes.take());
                    if let Some((hash, owed)) = owes {
                        let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
                        if v["type"] != "proof" || !same(v["proof"].as_str().unwrap_or(""), &owed) {
                            return send(&close_frame(1008));
                        }
                        proven = true;
                        let _ = tx.unbounded_send(Event::Proven { conn: id, hash });
                        continue;
                    }
                    // before the person said yes: not a word
                    if !lock(conns).get(&id).is_some_and(|c| c.allowed.is_some()) {
                        return send(&close_frame(1008));
                    }
                    let now = Instant::now();
                    while recent
                        .front()
                        .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1))
                    {
                        recent.pop_front();
                    }
                    match request(id, &t) {
                        // letting go of push to talk is never too fast
                        Ok(Event::Do { action, to, .. })
                            if recent.len() >= A_SECOND
                                && !(action == Action::Mute && to == To::On) =>
                        {
                            send(&text_frame(&answer(action.name(), Err(Why::TooFast))));
                        }
                        Ok(event) => {
                            recent.push_back(now);
                            let _ = tx.unbounded_send(event);
                        }
                        Err(value) => {
                            recent.push_back(now);
                            // nonsense without end is not answered without end
                            if recent.len() > A_SECOND * 5 {
                                return send(&close_frame(1008));
                            }
                            send(&text_frame(&value));
                        }
                    }
                }
            }
        }
        let owes = !proven && lock(conns).get(&id).is_some_and(|c| c.owes.is_some());
        let Some(n) = read(&mut stream, &mut buf, !greeted || owes) else {
            return;
        };
        chunk.clear();
        chunk.extend_from_slice(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::mpsc::{UnboundedReceiver, unbounded};

    struct Client(TcpStream);

    impl Client {
        fn knock(port: u16, extra: &str) -> (Client, String) {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            // (one too many is cut off, maybe before it said a word)
            let _ = write!(
                s,
                "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}\r\n"
            );
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
                head.push(b[0]);
            }
            (Client(s), String::from_utf8(head).unwrap())
        }

        fn say(&mut self, v: Value) {
            let text = v.to_string().into_bytes();
            let mut f = vec![0x81];
            if text.len() < 126 {
                f.push(0x80 | text.len() as u8);
            } else {
                f.extend([0x80 | 126, (text.len() >> 8) as u8, text.len() as u8]);
            }
            f.extend([0, 0, 0, 0]);
            f.extend(text);
            self.0.write_all(&f).unwrap();
        }

        /// `None`: closed
        fn hear(&mut self) -> Option<Value> {
            let mut h = [0u8; 2];
            self.0.read_exact(&mut h).ok()?;
            let mut len = h[1] as usize;
            if len == 126 {
                let mut l = [0u8; 2];
                self.0.read_exact(&mut l).ok()?;
                len = u16::from_be_bytes(l) as usize;
            }
            let mut body = vec![0u8; len];
            self.0.read_exact(&mut body).ok()?;
            (h[0] == 0x81).then(|| serde_json::from_slice(&body).unwrap())
        }
    }

    fn server() -> (Server, UnboundedReceiver<Event>) {
        let (tx, rx) = unbounded();
        (
            Server::on(TcpListener::bind("127.0.0.1:0").unwrap(), tx).unwrap(),
            rx,
        )
    }

    fn next(rx: &mut UnboundedReceiver<Event>) -> Event {
        // a door that hangs fails here instead of holding up every other test
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match rx.try_recv() {
                Ok(event) => return event,
                Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(2)),
                Err(_) => panic!("nothing came"),
            }
        }
    }

    const HELLO: &str = r#"{"type":"hello","version":1,"name":"Deck"}"#;

    fn greeted(server: &Server, rx: &mut UnboundedReceiver<Event>) -> (Client, u64) {
        let (mut c, _) = Client::knock(server.port, "");
        c.say(serde_json::from_str(HELLO).unwrap());
        let Event::Hello {
            conn,
            known: None,
            name,
        } = next(rx)
        else {
            panic!()
        };
        assert_eq!(name, "Deck");
        (c, conn)
    }

    #[test]
    fn a_web_page_is_refused() {
        let (s, _rx) = server();
        for origin in [
            "https://example.org",
            "null",
            "http://127.0.0.1",
            "chrome-extension://abcdefghijklmnop",
        ] {
            assert!(
                Client::knock(s.port, &format!("Origin: {origin}\r\n"))
                    .1
                    .starts_with("HTTP/1.1 403"),
                "{origin}"
            );
        }
        assert!(Client::knock(s.port, "").1.starts_with("HTTP/1.1 101"));
    }

    #[test]
    fn allowed_first_then_the_state_and_what_it_asks_for() {
        let (s, mut rx) = server();
        let (mut c, conn) = greeted(&s, &mut rx);
        s.ask(conn);
        assert_eq!(c.hear().unwrap()["type"], "ask");
        // nothing is told before the yes
        s.tell(Now {
            in_call: true,
            ..Now::default()
        });
        s.ready(conn, "h", Some("t"), Now::default());
        assert_eq!(
            c.hear().unwrap(),
            json!({ "type": "allowed", "token": "t" })
        );
        assert_eq!(c.hear().unwrap()["inCall"], false);
        s.tell(Now {
            muted: true,
            ..Now::default()
        });
        assert_eq!(c.hear().unwrap()["muted"], true);
        c.say(json!({ "type": "do", "action": "mute", "to": "off", "hold": true }));
        assert_eq!(
            next(&mut rx),
            Event::Do {
                conn,
                action: Action::Mute,
                to: To::Off,
                hold: true
            }
        );
        s.answer(conn, Action::Mute, Ok(()));
        assert_eq!(
            c.hear().unwrap(),
            json!({ "type": "done", "action": "mute" })
        );
        c.say(json!({ "type": "do", "action": "delete" }));
        assert_eq!(c.hear().unwrap()["why"], "unknown");
        // the permission taken back
        s.drop_token("other");
        s.drop_token("h");
        assert_eq!(c.hear().unwrap()["type"], "refused");
        assert_eq!(c.hear(), None);
        // its place is free at once, although it does not hang up itself
        let since = Instant::now();
        assert_eq!(next(&mut rx), Event::Closed { conn });
        assert!(since.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_known_controller_proves_it_and_so_does_the_app() {
        let (s, mut rx) = server();
        let token = new_token().unwrap();
        let hash = hash(&token);
        let nonce = "ab".repeat(32);
        let mut knock = |answer: &dyn Fn(&str) -> String| {
            let (mut c, _) = Client::knock(s.port, "");
            c.say(json!({ "type": "hello", "version": 1, "name": "Deck", "id": id_of(&hash), "nonce": nonce }));
            // the one before has gone
            let mut event = next(&mut rx);
            while matches!(event, Event::Closed { .. }) {
                event = next(&mut rx);
            }
            let Event::Hello {
                conn,
                known: Some((id, theirs)),
                ..
            } = event
            else {
                panic!()
            };
            assert_eq!((id, theirs.as_str()), (id_of(&hash), nonce.as_str()));
            s.prove(conn, &hash, &theirs);
            let m = c.hear().unwrap();
            let ours = m["nonce"].as_str().unwrap();
            assert_eq!(m["proof"], proof(&hash, "zrzur", s.port, &nonce, ours));
            c.say(json!({ "type": "proof", "proof": answer(ours) }));
            (next(&mut rx), conn)
        };
        let (event, conn) = knock(&|ours| proof(&hash, "controller", s.port, &nonce, ours));
        assert_eq!(
            event,
            Event::Proven {
                conn,
                hash: hash.clone()
            }
        );
        // the app's own words back, words made for another port, nothing
        for wrong in [
            &(|ours: &str| proof(&hash, "zrzur", s.port, &nonce, ours)) as &dyn Fn(&str) -> String,
            &|ours: &str| proof(&hash, "controller", s.port ^ 1, &nonce, ours),
            &|_: &str| String::new(),
        ] {
            let (event, conn) = knock(wrong);
            assert_eq!(event, Event::Closed { conn });
        }
    }

    /// Made with Python's `hmac`: any library gives a controller the same
    #[test]
    fn the_proof_is_what_the_plugins_make() {
        assert_eq!(
            proof(&hash("known"), "zrzur", 48663, "aa", "bb"),
            "764b34a90b5ce3989a9ad205e52f5d2ac4291d28a2329b9a894ee9171d56f98a"
        );
        assert_eq!(id_of(&hash("known")), "e56a01d2f06d4e31");
    }

    #[test]
    fn nothing_is_done_before_the_yes() {
        let (s, mut rx) = server();
        let (mut c, conn) = greeted(&s, &mut rx);
        c.say(json!({ "type": "do", "action": "leave" }));
        assert_eq!(c.hear(), None);
        assert_eq!(next(&mut rx), Event::Closed { conn });
    }

    #[test]
    fn too_many_presses_and_too_many_controllers() {
        let (s, mut rx) = server();
        let (mut c, conn) = greeted(&s, &mut rx);
        s.ready(conn, "h", None, Now::default());
        assert_eq!(c.hear().unwrap()["type"], "ready");
        assert_eq!(c.hear().unwrap()["type"], "state");
        for _ in 0..A_SECOND {
            c.say(json!({ "type": "do", "action": "deafen" }));
        }
        c.say(json!({ "type": "do", "action": "deafen" }));
        assert_eq!(c.hear().unwrap()["why"], "tooFast");
        // but the microphone can always be shut
        c.say(json!({ "type": "do", "action": "mute", "to": "on" }));
        for _ in 0..A_SECOND {
            assert!(matches!(
                next(&mut rx),
                Event::Do {
                    action: Action::Deafen,
                    ..
                }
            ));
        }
        assert!(matches!(
            next(&mut rx),
            Event::Do {
                action: Action::Mute,
                to: To::On,
                ..
            }
        ));
        let _more: Vec<_> = (0..MOST - 1).map(|_| greeted(&s, &mut rx)).collect();
        assert_eq!(Client::knock(s.port, "").1, "");
    }

    #[test]
    fn dropping_the_server_cuts_everybody_off() {
        let (s, mut rx) = server();
        let (mut c, _) = greeted(&s, &mut rx);
        let port = s.port;
        drop(s);
        assert_eq!(c.hear(), None);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }

    #[test]
    fn a_name_cannot_play_tricks() {
        assert_eq!(clean_name("  Stream\u{202E} Deck\n "), "Stream Deck");
        assert_eq!(clean_name(&"x".repeat(90)).len(), MAX_NAME);
        assert_eq!(
            hello(1, r#"{"type":"hello","version":1,"name":"\u200b"}"#),
            None
        );
        assert_eq!(
            hello(1, r#"{"type":"hello","version":2,"name":"Deck"}"#),
            None
        );
    }
}

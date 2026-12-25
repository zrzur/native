//! What an activity's page may ask the app: our drawing game's, or a bot's.
//! It speaks the message shape of Discord's Embedded App SDK, so a page made
//! with that library works unchanged (proposal 0067, 4.1). The page is not
//! trusted: every message is judged here. It learns the names and numbers of
//! the people in it, the language, and what the person allowed.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

const MAX_MESSAGE: usize = 64 << 10;
const BURST: f32 = 150.;
const PER_SECOND: f32 = 50.;
/// After an answer, the next question of a page waits this long
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// A page that keeps loading itself anew gets a token this often
const TOKEN_EVERY: Duration = Duration::from_secs(2);
/// One that asks for them sooner than this is told no
const TOKEN_ASKED: Duration = Duration::from_secs(5);
/// This many too many in one session: the page is closed.
const FLOOD: u32 = 2000;

#[derive(Debug, PartialEq)]
pub enum Do {
    Send(Value),
    /// the person decides, in the app's own box
    Link { nonce: String, url: String },
    /// a launch token is good once: get a fresh one, after `wait`, and give
    /// it to [`Bridge::fresh_token`] with the same `ask`
    Token { ask: u64, wait: Duration },
    /// the page wants to end
    Close,
}

/// Counts messages: so many at once, so many a second.
struct Pace {
    tokens: f32,
    last: Instant,
    over: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Self { tokens: BURST, last: Instant::now(), over: 0 }
    }
}

impl Pace {
    /// None: too fast (or too long), left out. `Err`: far too many.
    fn take(&mut self, length: usize) -> Result<bool, ()> {
        self.tokens = (self.tokens + self.last.elapsed().as_secs_f32() * PER_SECOND).min(BURST);
        self.last = Instant::now();
        if self.tokens < 1. || length > MAX_MESSAGE {
            // a huge one costs as much as many
            self.over += 1 + (length / MAX_MESSAGE).min(FLOOD as usize / 4) as u32;
            return if self.over > FLOOD { Err(()) } else { Ok(false) };
        }
        self.tokens -= 1.;
        Ok(true)
    }
}

/// Most messages of a page that wait for the app
const WAITING: usize = 256;

/// Stands between the engine and the app: a message is judged by its length
/// and pace before it is copied, and only so many may wait.
#[derive(Default)]
pub struct Gate {
    pace: Pace,
    waiting: Arc<AtomicUsize>,
    shut: bool,
}

/// A message on its way; it counts as waiting until it is dropped
#[derive(Debug)]
pub struct Letter {
    pub text: String,
    waiting: Arc<AtomicUsize>,
}

impl Drop for Letter {
    fn drop(&mut self) {
        self.waiting.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Gate {
    /// `length` in the engine's letters; `text` is asked only when it is
    /// taken. `Err`: far too much, said once; nothing comes in any more.
    pub fn pass(&mut self, length: usize, text: impl FnOnce() -> String) -> Result<Option<Letter>, ()> {
        if self.shut {
            return Ok(None);
        }
        let taken = self.pace.take(length);
        if taken.is_err() || self.waiting.load(Ordering::Relaxed) >= WAITING {
            self.shut = true;
            return Err(());
        }
        if taken == Ok(false) {
            return Ok(None);
        }
        self.waiting.fetch_add(1, Ordering::Relaxed);
        Ok(Some(Letter { text: text(), waiting: self.waiting.clone() }))
    }
}

/// Somebody in the activity, as the page knows them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// What a bot's page is given at the start, besides the person
#[derive(Clone, Default)]
pub struct Seat {
    pub launch_token: String,
    pub allowed: Vec<String>,
}

pub struct Bridge {
    app: String,
    me: Person,
    people: Vec<Person>,
    /// a bot's page; none: our own game
    seat: Option<Seat>,
    /// one question at a time, and not one after the other; a page that
    /// starts again does not reset it
    asking: bool,
    asked: Option<Instant>,
    /// the token of the start was given out
    token_used: bool,
    token_at: Option<Instant>,
    token_asked: Option<Instant>,
    /// what the page waits for: the number, and the question (none: its start)
    token_wait: Option<(u64, Option<String>)>,
    asks: u64,
    language: String,
    hello: bool,
    events: BTreeSet<String>,
}

fn user(p: &Person) -> Value {
    json!({"id": p.id, "username": p.name, "global_name": p.name, "discriminator": "0", "avatar": null, "flags": 0, "public_flags": 0, "bot": false})
}

/// An address a page may ask to open: http(s), a plain host, nothing hidden.
fn link(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    (url.len() <= 2048 && !host.is_empty() && !host.contains(['@', '\\', ' ', '%']) && url.chars().all(|c| c.is_ascii_graphic())).then(|| url.to_owned())
}

fn frame(cmd: &str, evt: Value, data: Value, nonce: Value) -> Value {
    json!([1, {"cmd": cmd, "evt": evt, "data": data, "nonce": nonce}])
}

impl Bridge {
    pub fn new(app: &str, me: Person, seat: Option<Seat>, language: &str) -> Self {
        Self { app: app.into(), me, people: vec![], seat, asking: false, asked: None, token_used: false, token_at: None, token_asked: None, token_wait: None, asks: 0, language: language.into(), hello: false, events: BTreeSet::new() }
    }

    fn participants(&self) -> Value {
        self.people.iter().map(user).collect()
    }

    /// Who is in it now, when that is new to a page that listens
    pub fn set_people(&mut self, people: Vec<Person>) -> Option<Value> {
        const EVENT: &str = "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE";
        if people == self.people {
            return None;
        }
        self.people = people;
        (self.hello && self.events.contains(EVENT)).then(|| frame("DISPATCH", EVENT.into(), json!({"participants": self.participants()}), Value::Null))
    }

    /// The person opened the link, or not
    pub fn link_answer(&mut self, nonce: &str, opened: bool) -> Value {
        self.asking = false;
        self.asked = Some(Instant::now());
        frame("OPEN_EXTERNAL_LINK", Value::Null, json!({"opened": opened}), nonce.into())
    }

    pub fn set_language(&mut self, language: &str) -> Option<Value> {
        if self.language == language {
            return None;
        }
        self.language = language.into();
        (self.hello && self.events.contains("ZRZUR_LANGUAGE_UPDATE"))
            .then(|| frame("DISPATCH", "ZRZUR_LANGUAGE_UPDATE".into(), json!({"language": language}), Value::Null))
    }

    /// One message, exactly as the page sent it.
    pub fn hear(&mut self, raw: &str) -> Option<Do> {
        let Ok(Value::Array(m)) = serde_json::from_str::<Value>(raw) else { return None };
        let (Some(op), Some(Value::Object(d))) = (m.first().and_then(Value::as_u64), m.get(1)) else { return None };
        match op {
            0 => Some(self.handshake(d)),
            1 if self.hello => self.command(d),
            2 => Some(Do::Close),
            _ => None,
        }
    }

    fn handshake(&mut self, d: &Map<String, Value>) -> Do {
        // a page that loaded itself anew starts from nothing
        self.hello = false;
        self.events.clear();
        self.token_wait = None;
        let text = |k: &str| d.get(k).and_then(Value::as_str);
        if d.get("v").and_then(Value::as_u64) != Some(1) || text("encoding") != Some("json") || text("client_id") != Some(self.app.as_str()) {
            return Do::Send(json!([2, {"code": 4001, "message": "Invalid client id"}]));
        }
        if self.seat.is_some() && std::mem::replace(&mut self.token_used, true) {
            return self.want_token(None);
        }
        Do::Send(self.ready())
    }

    fn want_token(&mut self, nonce: Option<String>) -> Do {
        self.asks += 1;
        self.token_wait = Some((self.asks, nonce));
        // counted from the time it will really be asked for
        let now = Instant::now();
        let at = self.token_at.map_or(now, |t| (t + TOKEN_EVERY).max(now));
        Do::Token { ask: self.asks, wait: at - now }
    }

    /// Does the page still wait for this one? Said right before it is
    /// fetched: a page that started again meanwhile has asked anew.
    pub fn token_wanted(&mut self, ask: u64) -> bool {
        let wanted = self.token_wait.as_ref().is_some_and(|w| w.0 == ask);
        if wanted {
            self.token_at = Some(Instant::now());
        }
        wanted
    }

    /// The fresh token, or none came
    pub fn fresh_token(&mut self, ask: u64, token: Option<String>) -> Option<Value> {
        let (_, nonce) = self.token_wait.take_if(|w| w.0 == ask)?;
        Some(match (nonce, token) {
            (None, Some(token)) => {
                self.seat.as_mut()?.launch_token = token;
                self.ready()
            }
            (None, None) => json!([2, {"code": 4000, "message": "No launch token"}]),
            (Some(nonce), Some(token)) => frame("ZRZUR_LAUNCH_TOKEN", Value::Null, json!({"launch_token": token}), nonce.into()),
            (Some(nonce), None) => frame("ZRZUR_LAUNCH_TOKEN", "ERROR".into(), json!({"code": 4000, "message": "Something went wrong"}), nonce.into()),
        })
    }

    fn ready(&mut self) -> Value {
        self.hello = true;
        let mut ours = json!({"language": self.language, "participants": self.participants()});
        if let Some(seat) = &self.seat {
            ours["launch_token"] = seat.launch_token.as_str().into();
            ours["permissions"] = json!(seat.allowed);
        }
        frame(
            "DISPATCH",
            "READY".into(),
            json!({"v": 1, "config": {}, "user": {"id": self.me.id, "username": self.me.name, "discriminator": "0"}, "zrzur": ours}),
            Value::Null,
        )
    }

    fn command(&mut self, d: &Map<String, Value>) -> Option<Do> {
        let text = |k: &str| d.get(k).and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 64);
        let (cmd, nonce) = (text("cmd")?, text("nonce")?);
        let error = |code: u32, message: &str| Some(Do::Send(frame(cmd, "ERROR".into(), json!({"code": code, "message": message}), nonce.into())));
        let ok = |data: Value| Some(Do::Send(frame(cmd, Value::Null, data, nonce.into())));
        match (cmd, text("evt")) {
            // the old name is what the library sent before 2.5
            ("GET_ACTIVITY_INSTANCE_CONNECTED_PARTICIPANTS" | "GET_INSTANCE_CONNECTED_PARTICIPANTS", _) => ok(json!({"participants": self.participants()})),
            ("GET_PLATFORM_BEHAVIORS", _) => ok(json!({"iosKeyboardResizesView": false})),
            ("USER_SETTINGS_GET_LOCALE", _) => ok(json!({"locale": self.language})),
            ("ENCOURAGE_HW_ACCELERATION", _) => ok(json!({"enabled": true})),
            ("SET_ORIENTATION_LOCK_STATE" | "CAPTURE_LOG", _) => ok(Value::Null),
            ("SET_CONFIG", _) => ok(json!({"use_interactive_pip": false})),
            ("OPEN_EXTERNAL_LINK", _) if self.seat.is_some() => match d.get("args").and_then(|a| a["url"].as_str()).and_then(link) {
                None => error(4000, "Invalid address"),
                Some(_) if self.asking || self.asked.is_some_and(|a| a.elapsed() < ASK_AGAIN) => error(4000, "Another question is open"),
                Some(url) => {
                    self.asking = true;
                    Some(Do::Link { nonce: nonce.into(), url })
                }
            },
            ("ZRZUR_LAUNCH_TOKEN", _) if self.seat.is_some() => {
                if self.token_wait.is_some() || self.token_asked.is_some_and(|a| a.elapsed() < TOKEN_ASKED) {
                    return error(4000, "One launch token every five seconds");
                }
                self.token_asked = Some(Instant::now());
                Some(self.want_token(Some(nonce.into())))
            }
            ("SUBSCRIBE" | "UNSUBSCRIBE", Some(evt @ ("ZRZUR_LANGUAGE_UPDATE" | "ACTIVITY_LAYOUT_MODE_UPDATE" | "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE"))) => {
                if cmd == "SUBSCRIBE" {
                    self.events.insert(evt.to_owned());
                } else {
                    self.events.remove(evt);
                }
                Some(Do::Send(frame(cmd, Value::Null, json!({"evt": evt}), nonce.into())))
            }
            ("SUBSCRIBE" | "UNSUBSCRIBE", _) => error(4004, "Invalid event"),
            _ => error(4002, "Invalid command"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = r#"[0,{"v":1,"encoding":"json","client_id":"draw","frame_id":"f"}]"#;

    fn cmd(b: &mut Bridge, cmd: &str, evt: Option<&str>) -> Option<Do> {
        b.hear(&json!([1, {"cmd": cmd, "args": {}, "evt": evt, "nonce": "n"}]).to_string())
    }

    fn lina() -> Person {
        Person { id: "1".into(), name: "Lina".into() }
    }

    #[test]
    fn a_page_of_a_bot() {
        let seat = Seat { launch_token: "T".into(), allowed: vec!["voice.read".into()] };
        let mut b = Bridge::new("draw", lina(), Some(seat), "ar");
        assert_eq!(b.set_people(vec![lina()]), None);
        let Some(Do::Send(v)) = b.hear(HELLO) else { panic!() };
        assert_eq!((&v[1]["data"]["zrzur"]["launch_token"], &v[1]["data"]["zrzur"]["permissions"][0]), (&json!("T"), &json!("voice.read")));
        cmd(&mut b, "SUBSCRIBE", Some("ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE"));
        let v = b.set_people(vec![lina(), Person { id: "2".into(), name: "Sam".into() }]).unwrap();
        assert_eq!(v[1]["data"]["participants"][1]["username"], "Sam");
        let mut open = |url: &str| b.hear(&json!([1, {"cmd": "OPEN_EXTERNAL_LINK", "args": {"url": url}, "nonce": "n"}]).to_string());
        assert!(matches!(open("https://a.example/x"), Some(Do::Link { .. })));
        assert!(matches!(open("https://b.example"), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "one question at a time");
        let Some(Do::Token { ask, .. }) = b.hear(HELLO) else { panic!("a token is good once") };
        assert!(b.token_wanted(ask) && b.fresh_token(ask, Some("U".into())).is_some());
        let again = |b: &mut Bridge| b.hear(&json!([1, {"cmd": "OPEN_EXTERNAL_LINK", "args": {"url": "https://c.example"}, "nonce": "n"}]).to_string());
        assert!(matches!(again(&mut b), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "a new start does not reset it");
        assert_eq!(b.link_answer("n", false)[1]["data"]["opened"], false);
        assert!(matches!(again(&mut b), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "not at once after the answer");
        b.asked = None;
        assert!(matches!(again(&mut b), Some(Do::Link { .. })));
        for l in ["javascript:alert(1)", "file:///c:/", "zrzur://invite", "https://", "https://zrzur.com@evil.example", "https://a\\b", "HTTPS://x"] {
            assert!(link(l).is_none(), "{l}");
        }
    }

    #[test]
    fn a_page_that_loads_itself_anew_gets_a_fresh_token() {
        let mut b = Bridge::new("draw", lina(), Some(Seat { launch_token: "T".into(), allowed: vec![] }), "ar");
        assert!(matches!(b.hear(HELLO), Some(Do::Send(_))));
        let Some(Do::Token { ask, wait }) = b.hear(HELLO) else { panic!() };
        assert!(wait.is_zero() && b.token_wanted(ask));
        assert_eq!(cmd(&mut b, "USER_SETTINGS_GET_LOCALE", None), None, "nothing before READY");
        // once more meanwhile: only the last start is answered, and not at once
        let Some(Do::Token { ask: last, wait }) = b.hear(HELLO) else { panic!() };
        assert!(wait > Duration::from_secs(1) && !b.token_wanted(ask) && b.token_wanted(last));
        assert_eq!(b.fresh_token(ask, Some("A".into())), None);
        let v = b.fresh_token(last, Some("B".into())).unwrap();
        assert_eq!((&v[1]["evt"], &v[1]["data"]["zrzur"]["launch_token"]), (&json!("READY"), &json!("B")));
        assert_eq!(b.fresh_token(last, Some("C".into())), None, "once");
        // asked for by the page itself, and none came
        let Some(Do::Token { ask, .. }) = cmd(&mut b, "ZRZUR_LAUNCH_TOKEN", None) else { panic!() };
        assert!(matches!(cmd(&mut b, "ZRZUR_LAUNCH_TOKEN", None), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"));
        assert_eq!(b.fresh_token(ask, None).unwrap()[1]["evt"], "ERROR");
        assert!(matches!(cmd(&mut b, "ZRZUR_LAUNCH_TOKEN", None), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "not so soon");
    }

    #[test]
    fn hello_first() {
        let mut b = Bridge::new("draw", lina(), None, "ar");
        assert_eq!(cmd(&mut b, "SUBSCRIBE", Some("ZRZUR_LANGUAGE_UPDATE")), None);
        assert!(matches!(b.hear(&HELLO.replace("draw", "other")), Some(Do::Send(v)) if v[0] == 2));
        assert!(matches!(b.hear(HELLO), Some(Do::Send(v)) if v[1]["data"]["user"]["username"] == "Lina"));
        assert_eq!(b.set_language("de"), None, "nobody listens yet");
        cmd(&mut b, "SUBSCRIBE", Some("ZRZUR_LANGUAGE_UPDATE"));
        assert_eq!(b.set_language("fr").unwrap()[1]["data"]["language"], "fr");
    }

    #[test]
    fn rubbish_and_what_is_not_offered() {
        let mut b = Bridge::new("draw", lina(), None, "ar");
        b.hear(HELLO);
        for r in ["", "null", "[]", "[1]", "[1,2]", "[1,{}]", "{\"a\":1}", "[9,{}]", "[1,{\"cmd\":5,\"nonce\":\"n\"}]", "[-1,{}]"] {
            assert_eq!(b.hear(r), None, "{r}");
        }
        assert_eq!(b.hear(&"[".repeat(60000)), None, "deep nesting");
        for c in ["AUTHORIZE", "OPEN_EXTERNAL_LINK", "GET_GUILDS", "START_PURCHASE"] {
            assert!(matches!(cmd(&mut b, c, None), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "{c}");
        }
        assert!(matches!(cmd(&mut b, "SUBSCRIBE", Some("SPEAKING_START")), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"));
    }

    #[test]
    fn a_flood_ends_the_page() {
        let mut g = Gate::default();
        assert!((0..3000).any(|_| g.pass(6, || "[1,{}]".into()).is_err()));
        assert!(g.pass(6, || unreachable!()).unwrap().is_none(), "nothing after it");
        // huge ones are never copied, and a few are enough
        let mut g = Gate::default();
        assert!((0..8).any(|_| g.pass(20 << 20, || unreachable!()).is_err()));
    }

    #[test]
    fn only_so_many_wait() {
        let mut g = Gate::default();
        let mut desk = vec![];
        let full = (0..2 * WAITING).any(|_| {
            g.pace = Pace::default();
            match g.pass(2, || "[]".into()) {
                Ok(m) => { desk.extend(m); false }
                Err(()) => true,
            }
        });
        assert!(full && desk.len() == WAITING);
        // read ones do not count
        let mut g = Gate::default();
        for _ in 0..2 * WAITING {
            g.pace = Pace::default();
            assert!(g.pass(2, || "[]".into()).is_ok());
        }
    }
}

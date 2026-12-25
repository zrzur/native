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
/// A fresh launch token at most this often
const TOKEN_AGAIN: Duration = Duration::from_secs(5);
/// What an activity may ask a person for
const PERMISSIONS: [&str; 3] = ["voice.read", "place.read", "presence.write"];
/// Signing in, and showing a token, at most this often
const SIGN_AGAIN: Duration = Duration::from_secs(1);
/// This many too many in one session: the page is closed.
const FLOOD: u32 = 2000;

#[derive(Debug, PartialEq)]
pub enum Do {
    Send(Value),
    /// the person decides, in the app's own box
    Link { nonce: String, url: String },
    /// a fresh launch token, not before `wait` is over; the answer goes to
    /// [`Bridge::token_answer`]
    Token { nonce: Option<String>, wait: Duration },
    /// the person decides, in the app's own box ([`Bridge::ask_answer`])
    Ask { nonce: String, permissions: Vec<String> },
    /// the app opens its own invite box; `answer` goes back at once, and
    /// [`Bridge::closed`] is told how it ended
    Invite { answer: Value },
    /// the page wants to know who the person is: the app asks the server, and
    /// the person where they did not allow it yet ([`Bridge::sign_in_answer`])
    SignIn { nonce: String, scopes: Vec<String>, challenge: Option<String> },
    /// whom this access token stands for ([`Bridge::token_checked`])
    Check { nonce: String, token: Hidden },
    /// the page wants to end
    Close,
}

/// A secret of the page: no log ever shows it
#[derive(PartialEq)]
pub struct Hidden(pub String);

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(hidden)")
    }
}

/// Whom an access token stands for, as the server says it
pub struct Known {
    pub token: Hidden,
    /// with `identify` only
    pub user: Option<Value>,
    pub scopes: Vec<String>,
    /// milliseconds since 1970
    pub until: i64,
    /// the activity's own name
    pub name: String,
}

/// A box of the app that a page may ask for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Box_ {
    Link,
    Permissions,
    Invite,
    SignIn,
}

/// How often each kind of [`Box_`] was refused
pub type Refused = [u8; 4];

/// So many times "no" to one kind of box, and it does not come again
const REFUSALS: u8 = 2;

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
    pub place: Place,
}

/// The room, told only to a page that may know it
#[derive(Clone, Default)]
pub struct Place {
    pub channel: String,
    pub server: String,
    pub name: String,
}

/// The launch token and what is asked about it
#[derive(Default)]
struct Token {
    /// a page has it: another start needs a fresh one
    used: bool,
    last: Option<Instant>,
    fetching: bool,
    /// a page that started anew waits for it
    hello: bool,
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
    /// the page is shown large and the person is in it; the app looks before
    /// each message ([`super::host::may_ask`]), the page has no say in it
    pub front: bool,
    /// how often each kind of box was refused in this session
    pub refused: Refused,
    token: Token,
    /// signing in, and checking a token: one on its way each, and when the
    /// last one was
    signing: (bool, Option<Instant>),
    checking: (bool, Option<Instant>),
    /// numbers of those who speak now and may be told
    speaking: BTreeSet<String>,
    /// shown in the small view, and what the page was told of that
    small: bool,
    small_told: bool,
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

/// What an activity may learn by signing in, from the names of Discord's
/// library; none: something else was asked for.
fn scopes(asked: &Value) -> Option<Vec<String>> {
    let mut out = BTreeSet::new();
    for s in asked.as_array().filter(|a| a.len() <= 32)? {
        match s.as_str()? {
            "identify" => _ = out.insert("identify"),
            "guilds" | "servers.read" => _ = out.insert("servers.read"),
            // allowed on the start card and by `ZRZUR_ASK_PERMISSIONS`
            "rpc.voice.read" | "rpc.activities.write" => {}
            // means nothing for somebody who is in the activity already
            "applications.commands" => {}
            _ => return None,
        }
    }
    if out.is_empty() {
        out.insert("identify");
    }
    Some(out.into_iter().map(str::to_owned).collect())
}

/// 32 bytes as base64url
fn is_challenge(c: &str) -> bool {
    c.len() == 43 && c.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// One at a time, and not faster than [`SIGN_AGAIN`]
fn begin(way: &mut (bool, Option<Instant>)) -> bool {
    if way.0 || way.1.is_some_and(|l| l.elapsed() < SIGN_AGAIN) {
        return false;
    }
    *way = (true, Some(Instant::now()));
    true
}

fn frame(cmd: &str, evt: Value, data: Value, nonce: Value) -> Value {
    json!([1, {"cmd": cmd, "evt": evt, "data": data, "nonce": nonce}])
}

impl Bridge {
    pub fn new(app: &str, me: Person, seat: Option<Seat>, language: &str) -> Self {
        Self { app: app.into(), me, people: vec![], seat, asking: false, asked: None, front: false, refused: Refused::default(), token: Token::default(), signing: (false, None), checking: (false, None), speaking: BTreeSet::new(), small: false, small_told: false, language: language.into(), hello: false, events: BTreeSet::new() }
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

    /// May this box come up now? From here on it counts as open.
    pub fn ask(&mut self, what: Box_) -> Result<(), &'static str> {
        if self.asking || self.asked.is_some_and(|a| a.elapsed() < ASK_AGAIN) {
            return Err("Another question is open");
        }
        if self.refused[what as usize] >= REFUSALS {
            return Err("The person said no");
        }
        if !self.front {
            return Err("The activity is not in front");
        }
        self.asking = true;
        Ok(())
    }

    /// No sign-in box of it came up yet: the first one may come by itself,
    /// before the person pressed anything in the page
    pub fn first_sign_in(&self) -> bool {
        !self.asking && self.asked.is_none() && self.refused[Box_::SignIn as usize] == 0
    }

    /// The box is gone. `refused`: the person saw it and said no.
    pub fn closed(&mut self, what: Box_, refused: bool) {
        self.asking = false;
        self.asked = Some(Instant::now());
        self.refused[what as usize] += u8::from(refused);
    }

    /// The person opened the link, or not
    pub fn link_answer(&mut self, nonce: &str, opened: bool) -> Value {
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
            0 => self.handshake(d),
            1 if self.hello => self.command(d),
            2 => Some(Do::Close),
            _ => None,
        }
    }

    fn handshake(&mut self, d: &Map<String, Value>) -> Option<Do> {
        // a page that loaded itself anew starts from nothing
        self.hello = false;
        self.events.clear();
        self.speaking.clear();
        self.small_told = false;
        let text = |k: &str| d.get(k).and_then(Value::as_str);
        if d.get("v").and_then(Value::as_u64) != Some(1) || text("encoding") != Some("json") || text("client_id") != Some(self.app.as_str()) {
            return Some(Do::Send(json!([2, {"code": 4001, "message": "Invalid client id"}])));
        }
        if self.seat.is_some() && self.token.used {
            self.token.hello = true;
            return self.fetch(None);
        }
        Some(Do::Send(self.ready()))
    }

    /// Asks the app for a fresh token, one at a time
    fn fetch(&mut self, nonce: Option<String>) -> Option<Do> {
        if std::mem::replace(&mut self.token.fetching, true) {
            return None;
        }
        let wait = self.token.last.map_or(Duration::ZERO, |l| TOKEN_AGAIN.saturating_sub(l.elapsed()));
        Some(Do::Token { nonce, wait })
    }

    /// The fresh token, or none: the person is not in the session any more
    pub fn token_answer(&mut self, nonce: Option<&str>, token: Option<String>) -> Option<Value> {
        self.token.fetching = false;
        self.token.last = Some(Instant::now());
        let waits = std::mem::take(&mut self.token.hello);
        if waits {
            let Some(token) = token else { return Some(json!([2, {"code": 1000, "message": "The session is over"}])) };
            self.seat.as_mut()?.launch_token = token;
            return Some(self.ready());
        }
        // the page that asked has gone
        let nonce = nonce.filter(|_| self.hello)?;
        Some(match token {
            Some(t) => frame("ZRZUR_LAUNCH_TOKEN", Value::Null, json!({"launch_token": t}), nonce.into()),
            None => frame("ZRZUR_LAUNCH_TOKEN", "ERROR".into(), json!({"code": 4000, "message": "The session is over"}), nonce.into()),
        })
    }

    /// The person answered: `allowed` is all they allow now, none: no change
    pub fn ask_answer(&mut self, nonce: &str, allowed: Option<Vec<String>>) -> Vec<Value> {
        let Some(seat) = &mut self.seat else { return vec![] };
        let new = allowed.filter(|a| *a != seat.allowed);
        let changed = new.is_some();
        if let Some(new) = new {
            seat.allowed = new;
        }
        let data = json!({"permissions": seat.allowed});
        if !self.hello {
            return vec![];
        }
        let mut out = vec![frame("ZRZUR_ASK_PERMISSIONS", Value::Null, data.clone(), nonce.into())];
        if changed && self.events.contains("ZRZUR_PERMISSIONS_UPDATE") {
            out.push(frame("DISPATCH", "ZRZUR_PERMISSIONS_UPDATE".into(), data, Value::Null));
        }
        out
    }

    /// The code for the page's server, or why there is none
    pub fn sign_in_answer(&mut self, nonce: &str, code: Result<String, &str>) -> Option<Value> {
        self.signing.0 = false;
        // the page that asked has gone
        self.hello.then(|| match code {
            Ok(code) => frame("AUTHORIZE", Value::Null, json!({"code": code}), nonce.into()),
            Err(why) => frame("AUTHORIZE", "ERROR".into(), json!({"code": 4000, "message": why}), nonce.into()),
        })
    }

    /// Whom the page's access token stands for; none: for nobody here
    pub fn token_checked(&mut self, nonce: &str, known: Option<Known>) -> Option<Value> {
        self.checking.0 = false;
        if !self.hello {
            return None;
        }
        let Some(k) = known else {
            return Some(frame("AUTHENTICATE", "ERROR".into(), json!({"code": 4009, "message": "Invalid token"}), nonce.into()));
        };
        let who = match k.user {
            Some(u) => json!({
                "id": u["_id"], "username": u["username"], "global_name": u["display_name"], "discriminator": u["discriminator"],
                "avatar": u["avatar"]["_id"], "flags": 0, "public_flags": 0, "bot": false,
            }),
            // it did not ask who it is: as in the list of people
            None => user(&self.me),
        };
        // the name the page's library knows as well
        let scopes: Vec<&str> = k.scopes.iter().flat_map(|s| if s == "servers.read" { vec!["servers.read", "guilds"] } else { vec![s.as_str()] }).collect();
        let until = chrono::DateTime::from_timestamp_millis(k.until).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let data = json!({
            "access_token": k.token.0, "user": who, "scopes": scopes, "expires": until,
            "application": {"id": self.app, "name": k.name, "description": "", "icon": null, "rpc_origins": []},
        });
        Some(frame("AUTHENTICATE", Value::Null, data, nonce.into()))
    }

    pub fn may(&self, permission: &str) -> bool {
        self.seat.as_ref().is_some_and(|s| s.allowed.iter().any(|a| a == permission))
    }

    /// Who speaks now, by number, only those who may be told of
    pub fn set_speaking(&mut self, now: BTreeSet<String>) -> Vec<Value> {
        let now = if self.hello && self.may("voice.read") { now } else { BTreeSet::new() };
        let room = self.seat.as_ref().map(|s| s.place.channel.clone()).unwrap_or_default();
        let mut out = vec![];
        for (evt, who) in [("SPEAKING_START", now.difference(&self.speaking)), ("SPEAKING_STOP", self.speaking.difference(&now))] {
            if self.events.contains(evt) {
                out.extend(who.map(|id| frame("DISPATCH", evt.into(), json!({"channel_id": room, "user_id": id}), Value::Null)));
            }
        }
        self.speaking = now;
        out
    }

    /// The page is shown large in the call, or small beside something else
    pub fn set_small(&mut self, small: bool) -> Option<Value> {
        self.small = small;
        self.layout_news()
    }

    /// Discord's `layout_mode`: 0 large, 1 small. A page starts from "large"
    /// and hears each change, one that loaded while small right after it asked.
    pub fn layout_news(&mut self) -> Option<Value> {
        if self.small == self.small_told || !self.hello || !self.events.contains("ACTIVITY_LAYOUT_MODE_UPDATE") {
            return None;
        }
        self.small_told = self.small;
        Some(frame("DISPATCH", "ACTIVITY_LAYOUT_MODE_UPDATE".into(), json!({"layout_mode": u8::from(self.small)}), Value::Null))
    }

    fn ready(&mut self) -> Value {
        self.hello = true;
        self.token.used = true;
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
                Some(url) => match self.ask(Box_::Link) {
                    Err(why) => error(4000, why),
                    Ok(()) => Some(Do::Link { nonce: nonce.into(), url }),
                },
            },
            // who gets it is the person's choice and never told
            ("OPEN_INVITE_DIALOG", _) if self.seat.is_some() => match self.ask(Box_::Invite) {
                Err(why) => error(4000, why),
                Ok(()) => Some(Do::Invite { answer: frame(cmd, Value::Null, Value::Null, nonce.into()) }),
            },
            ("ZRZUR_LAUNCH_TOKEN", _) if self.seat.is_some() => {
                if self.token.fetching || self.token.last.is_some_and(|l| l.elapsed() < TOKEN_AGAIN) {
                    return error(4000, "Too soon");
                }
                self.fetch(Some(nonce.into()))
            }
            ("ZRZUR_ASK_PERMISSIONS", _) if self.seat.is_some() => {
                let asked = d.get("args").and_then(|a| a["permissions"].as_array()).filter(|a| a.len() <= PERMISSIONS.len());
                let Some(asked) = asked.and_then(|a| a.iter().map(|p| p.as_str().filter(|p| PERMISSIONS.contains(p))).collect::<Option<BTreeSet<_>>>()) else {
                    return error(4000, "Invalid permissions");
                };
                let new: Vec<String> = asked.into_iter().filter(|p| !self.may(p)).map(str::to_owned).collect();
                if new.is_empty() {
                    return ok(json!({"permissions": self.seat.as_ref().map(|s| &s.allowed)}));
                }
                match self.ask(Box_::Permissions) {
                    Err(why) => error(4000, why),
                    Ok(()) => Some(Do::Ask { nonce: nonce.into(), permissions: new }),
                }
            }
            ("AUTHORIZE", _) if self.seat.is_some() => {
                let args = d.get("args").unwrap_or(&Value::Null);
                if args["client_id"].as_str().is_some_and(|id| id != self.app) {
                    return error(4007, "Invalid client id");
                }
                let asked = if args["scope"].is_null() { &json!([]) } else { &args["scope"] };
                let Some(scopes) = scopes(asked) else { return error(4002, "Invalid scope") };
                let challenge = match (&args["code_challenge"], &args["code_challenge_method"]) {
                    (Value::Null, _) => None,
                    (Value::String(c), Value::Null) if is_challenge(c) => Some(c.clone()),
                    (Value::String(c), Value::String(m)) if m == "S256" && is_challenge(c) => Some(c.clone()),
                    _ => return error(4000, "code_challenge must be one of S256"),
                };
                if !begin(&mut self.signing) {
                    return error(4000, "Too soon");
                }
                Some(Do::SignIn { nonce: nonce.into(), scopes, challenge })
            }
            ("AUTHENTICATE", _) if self.seat.is_some() => {
                let token = d.get("args").and_then(|a| a["access_token"].as_str()).filter(|t| !t.is_empty() && t.len() <= 512 && t.chars().all(|c| c.is_ascii_graphic()));
                let Some(token) = token else { return error(4009, "Invalid token") };
                if !begin(&mut self.checking) {
                    return error(4000, "Too soon");
                }
                Some(Do::Check { nonce: nonce.into(), token: Hidden(token.to_owned()) })
            }
            ("GET_CHANNEL", _) if self.seat.is_some() => {
                let place = self.seat.as_ref().map(|s| &s.place).filter(|_| self.may("place.read"));
                match place {
                    None => error(4006, "Not allowed by the person"),
                    // no other room is told of, not even that it exists
                    Some(p) if d.get("args").and_then(|a| a["channel_id"].as_str()) != Some(&p.channel) => error(4005, "Invalid channel"),
                    Some(p) => ok(json!({"id": p.channel, "guild_id": p.server, "name": p.name, "type": 2, "voice_states": [], "messages": []})),
                }
            }
            ("SUBSCRIBE", Some("SPEAKING_START" | "SPEAKING_STOP")) if !self.may("voice.read") => error(4006, "Not allowed by the person"),
            ("SUBSCRIBE", Some("SPEAKING_START" | "SPEAKING_STOP"))
                if d.get("args").and_then(|a| a["channel_id"].as_str()) != self.seat.as_ref().map(|s| s.place.channel.as_str()) =>
            {
                error(4005, "Invalid channel")
            }
            ("SUBSCRIBE" | "UNSUBSCRIBE", Some(evt @ ("SPEAKING_START" | "SPEAKING_STOP" | "ZRZUR_PERMISSIONS_UPDATE" | "ZRZUR_LANGUAGE_UPDATE" | "ACTIVITY_LAYOUT_MODE_UPDATE" | "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE"))) => {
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

    /// A page can't start a stream or bring its box, whatever it calls it
    #[test]
    fn a_page_starts_no_stream() {
        let seat = Seat { launch_token: "T".into(), allowed: vec!["voice.read".into()], ..Default::default() };
        let mut b = Bridge::new("draw", lina(), Some(seat), "en");
        b.front = true;
        b.hear(HELLO);
        for c in ["STREAM", "START_STREAM", "ZRZUR_STREAM", "SHARE_SCREEN", "START_SCREEN_SHARE", "OPEN_SHARE_MOMENT_DIALOG", "SHARE_LINK", "SET_ACTIVITY"] {
            assert!(matches!(cmd(&mut b, c, None), None | Some(Do::Send(_))), "{c}");
        }
        // everything a page can bring about: who adds to it looks here
        let harmless = |d: Do| match d {
            Do::Send(_) | Do::Link { .. } | Do::Token { .. } | Do::Ask { .. } | Do::Invite { .. } | Do::SignIn { .. } | Do::Check { .. } | Do::Close => true,
        };
        assert!(harmless(Do::Close));
    }

    #[test]
    fn a_page_of_a_bot() {
        let seat = Seat { launch_token: "T".into(), allowed: vec!["voice.read".into()], ..Default::default() };
        let mut b = Bridge::new("draw", lina(), Some(seat), "ar");
        b.front = true;
        assert_eq!(b.set_people(vec![lina()]), None);
        let Some(Do::Send(v)) = b.hear(HELLO) else { panic!() };
        assert_eq!((&v[1]["data"]["zrzur"]["launch_token"], &v[1]["data"]["zrzur"]["permissions"][0]), (&json!("T"), &json!("voice.read")));
        cmd(&mut b, "SUBSCRIBE", Some("ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE"));
        let v = b.set_people(vec![lina(), Person { id: "2".into(), name: "Sam".into() }]).unwrap();
        assert_eq!(v[1]["data"]["participants"][1]["username"], "Sam");
        let mut open = |url: &str| b.hear(&json!([1, {"cmd": "OPEN_EXTERNAL_LINK", "args": {"url": url}, "nonce": "n"}]).to_string());
        assert!(matches!(open("https://a.example/x"), Some(Do::Link { .. })));
        assert!(matches!(open("https://b.example"), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "one question at a time");
        // started anew: its first token is used up, so it gets another
        assert_eq!(b.hear(HELLO), Some(Do::Token { nonce: None, wait: Duration::ZERO }));
        assert_eq!(b.hear(HELLO), None, "one is on its way");
        assert_eq!(b.token_answer(None, Some("U".into())).unwrap()[1]["data"]["zrzur"]["launch_token"], "U");
        assert!(matches!(b.hear(HELLO), Some(Do::Token { wait, .. }) if wait > Duration::from_secs(3)), "not as often as it likes");
        assert_eq!(b.token_answer(None, None).unwrap()[0], 2, "not in it any more");
        b.token.last = None;
        assert!(matches!(b.hear(HELLO), Some(Do::Token { .. })));
        b.token_answer(None, Some("V".into()));
        let again = |b: &mut Bridge| b.hear(&json!([1, {"cmd": "OPEN_EXTERNAL_LINK", "args": {"url": "https://c.example"}, "nonce": "n"}]).to_string());
        assert!(matches!(again(&mut b), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "a new start does not reset it");
        assert_eq!(b.link_answer("n", false)[1]["data"]["opened"], false);
        b.closed(Box_::Link, true);
        assert!(matches!(again(&mut b), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"), "not at once after the answer");
        b.asked = None;
        assert!(matches!(again(&mut b), Some(Do::Link { .. })));
        for l in ["javascript:alert(1)", "file:///c:/", "zrzur://invite", "https://", "https://zrzur.com@evil.example", "https://a\\b", "HTTPS://x"] {
            assert!(link(l).is_none(), "{l}");
        }
    }

    fn with(cmd: &str, evt: Option<&str>, args: Value) -> String {
        json!([1, {"cmd": cmd, "args": args, "evt": evt, "nonce": "n"}]).to_string()
    }

    fn is_error(d: Option<Do>, code: u32) -> bool {
        matches!(d, Some(Do::Send(v)) if v[1]["evt"] == "ERROR" && v[1]["data"]["code"] == code)
    }

    #[test]
    fn only_what_the_person_allows() {
        let place = Place { channel: "R".into(), server: "S".into(), name: "Nest".into() };
        let mut b = Bridge::new("draw", lina(), Some(Seat { launch_token: "T".into(), allowed: vec![], place }), "ar");
        b.front = true;
        b.hear(HELLO);
        let room = json!({"channel_id": "R"});
        assert!(is_error(b.hear(&with("GET_CHANNEL", None, room.clone())), 4006));
        assert!(is_error(b.hear(&with("SUBSCRIBE", Some("SPEAKING_START"), room.clone())), 4006));
        assert!(is_error(b.hear(&with("ZRZUR_ASK_PERMISSIONS", None, json!({"permissions": ["everything"]}))), 4000));
        assert!(is_error(b.hear(&with("ZRZUR_ASK_PERMISSIONS", None, json!({}))), 4000));
        b.hear(&with("SUBSCRIBE", Some("ZRZUR_PERMISSIONS_UPDATE"), json!({})));
        let ask = with("ZRZUR_ASK_PERMISSIONS", None, json!({"permissions": ["voice.read", "place.read"]}));
        assert!(matches!(b.hear(&ask), Some(Do::Ask { permissions, .. }) if permissions.len() == 2));
        assert!(is_error(b.hear(&ask), 4000), "one box at a time");
        // a no is an answer, and nothing changed
        b.closed(Box_::Permissions, true);
        let v = b.ask_answer("n", None);
        assert_eq!((v.len(), &v[0][1]["data"]["permissions"]), (1, &json!([])));
        b.asked = None;
        assert!(b.hear(&ask).is_some());
        b.closed(Box_::Permissions, false);
        assert_eq!(b.ask_answer("n", Some(vec!["voice.read".into(), "place.read".into()])).len(), 2, "the answer and the event");
        assert!(matches!(b.hear(&ask), Some(Do::Send(v)) if v[1]["evt"].is_null()), "nothing left to ask");
        assert!(matches!(b.hear(&with("GET_CHANNEL", None, room.clone())), Some(Do::Send(v)) if v[1]["data"]["name"] == "Nest"));
        assert!(is_error(b.hear(&with("GET_CHANNEL", None, json!({"channel_id": "other"}))), 4005));
        assert!(is_error(b.hear(&with("SUBSCRIBE", Some("SPEAKING_START"), json!({"channel_id": "other"}))), 4005));
        for e in ["SPEAKING_START", "SPEAKING_STOP"] {
            b.hear(&with("SUBSCRIBE", Some(e), room.clone()));
        }
        assert_eq!(b.set_speaking(["1".to_owned()].into())[0][1]["data"], json!({"channel_id": "R", "user_id": "1"}));
        assert!(b.set_speaking(["1".to_owned()].into()).is_empty(), "said once");
        assert_eq!(b.set_speaking(["2".to_owned()].into()).len(), 2);
        assert!(matches!(b.hear(&with("ZRZUR_LAUNCH_TOKEN", None, json!({}))), Some(Do::Token { nonce: Some(_), .. })));
        assert_eq!(b.token_answer(Some("n"), Some("W".into())).unwrap()[1]["data"]["launch_token"], "W");
        assert!(is_error(b.hear(&with("ZRZUR_LAUNCH_TOKEN", None, json!({}))), 4000), "at most every 5 seconds");
        b.asked = None;
        assert!(matches!(b.hear(&with("OPEN_INVITE_DIALOG", None, json!({}))), Some(Do::Invite { answer }) if answer[1]["data"].is_null() && answer[1]["nonce"] == "n"));
        assert!(is_error(b.hear(&with("OPEN_INVITE_DIALOG", None, json!({}))), 4000), "not box after box");
        // our own game has none of it
        let mut own = Bridge::new("draw", lina(), None, "ar");
        own.hear(HELLO);
        for c in ["ZRZUR_LAUNCH_TOKEN", "ZRZUR_ASK_PERMISSIONS", "GET_CHANNEL", "OPEN_INVITE_DIALOG", "AUTHORIZE", "AUTHENTICATE"] {
            assert!(is_error(own.hear(&with(c, None, room.clone())), 4002), "{c}");
        }
    }

    #[test]
    fn signing_in_goes_through_the_app() {
        let new = || {
            let mut b = Bridge::new("draw", lina(), Some(Seat { launch_token: "T".into(), ..Default::default() }), "en");
            b.hear(HELLO);
            b
        };
        let good = "a".repeat(43);
        let sign = |args: Value| new().hear(&with("AUTHORIZE", None, args));
        let asked = |scope: Value| match sign(json!({"client_id": "draw", "response_type": "code", "scope": scope, "prompt": "none"})) {
            Some(Do::SignIn { scopes, challenge: None, .. }) => scopes,
            _ => vec![],
        };
        assert_eq!(asked(json!(["identify"])), ["identify"]);
        assert_eq!(asked(json!(["identify", "guilds", "applications.commands", "rpc.voice.read", "rpc.activities.write"])), ["identify", "servers.read"]);
        assert_eq!(asked(json!(["rpc.voice.read"])), ["identify"], "nothing left: who they are");
        assert_eq!(asked(json!([])), ["identify"]);
        for s in [json!(["email"]), json!(["identify", "messages.read"]), json!("identify"), json!([5]), json!({}), json!(vec!["identify"; 40])] {
            assert!(is_error(sign(json!({"scope": s})), 4002), "{s}");
        }
        assert!(is_error(sign(json!({"client_id": "other"})), 4007));
        assert!(matches!(sign(json!({"code_challenge": good, "code_challenge_method": "S256"})), Some(Do::SignIn { challenge: Some(_), .. })));
        for (c, m) in [(json!("short"), json!("S256")), (json!(good), json!("plain")), (json!(5), Value::Null), (json!(format!("{}=", "a".repeat(42))), json!("S256"))] {
            assert!(is_error(sign(json!({"code_challenge": c, "code_challenge_method": m})), 4000), "{c} {m}");
        }
        // one at a time, not faster than it should; the answer is for the page that asked
        let mut b = new();
        let ask = with("AUTHORIZE", None, json!({"scope": ["identify"]}));
        assert!(matches!(b.hear(&ask), Some(Do::SignIn { .. })));
        b.signing.1 = None;
        assert!(is_error(b.hear(&ask), 4000), "one is on its way");
        let no = b.sign_in_answer("n", Err("The person said no")).unwrap();
        assert_eq!((&no[1]["cmd"], &no[1]["evt"], &no[1]["data"]["code"]), (&json!("AUTHORIZE"), &json!("ERROR"), &json!(4000)));
        assert!(matches!(b.hear(&ask), Some(Do::SignIn { .. })));
        assert_eq!(b.sign_in_answer("n", Ok("C".into())).unwrap()[1]["data"], json!({"code": "C"}));
        assert!(is_error(b.hear(&ask), 4000), "too soon");
        b.hello = false;
        assert_eq!(b.sign_in_answer("n", Ok("C".into())), None);
    }

    #[test]
    fn a_token_stands_for_one_person() {
        let mut b = Bridge::new("draw", lina(), Some(Seat { launch_token: "T".into(), ..Default::default() }), "en");
        b.hear(HELLO);
        for t in [Value::Null, json!(""), json!("a b"), json!("x".repeat(600)), json!(7)] {
            assert!(is_error(b.hear(&with("AUTHENTICATE", None, json!({"access_token": t}))), 4009), "{t}");
        }
        let check = with("AUTHENTICATE", None, json!({"access_token": "zat_1"}));
        let asked = b.hear(&check);
        assert!(!format!("{asked:?}").contains("zat_1"), "never in a log");
        assert!(matches!(asked, Some(Do::Check { token, .. }) if token.0 == "zat_1"));
        assert!(is_error(b.hear(&check), 4000), "one at a time");
        assert_eq!(b.token_checked("n", None).unwrap()[1]["data"]["code"], 4009);
        let known = |user: Option<Value>, scopes: &[&str]| Known { token: Hidden("zat_1".into()), user, scopes: scopes.iter().map(|s| s.to_string()).collect(), until: 1_798_200_000_000, name: "Sketch".into() };
        let real = json!({"_id": "01L", "username": "lina", "discriminator": "0001", "display_name": "Lina B", "avatar": {"_id": "pic"}});
        let v = b.token_checked("n", Some(known(Some(real), &["identify", "servers.read"]))).unwrap();
        let d = &v[1]["data"];
        assert_eq!((&d["user"]["id"], &d["user"]["global_name"], &d["user"]["avatar"]), (&json!("01L"), &json!("Lina B"), &json!("pic")));
        assert_eq!((&d["scopes"], &d["access_token"], &d["application"]["id"]), (&json!(["identify", "servers.read", "guilds"]), &json!("zat_1"), &json!("draw")));
        assert_eq!(d["expires"], "2026-12-25T12:00:00.000Z");
        let v = b.token_checked("n", Some(known(None, &["servers.read"]))).unwrap();
        assert_eq!(v[1]["data"]["user"]["id"], "1", "not asked for: only its number here");
    }

    #[test]
    fn hello_first() {
        let mut b = Bridge::new("draw", lina(), None, "ar");
        b.front = true;
        assert_eq!(cmd(&mut b, "SUBSCRIBE", Some("ZRZUR_LANGUAGE_UPDATE")), None);
        assert!(matches!(b.hear(&HELLO.replace("draw", "other")), Some(Do::Send(v)) if v[0] == 2));
        assert!(matches!(b.hear(HELLO), Some(Do::Send(v)) if v[1]["data"]["user"]["username"] == "Lina"));
        assert_eq!(b.set_language("de"), None, "nobody listens yet");
        cmd(&mut b, "SUBSCRIBE", Some("ZRZUR_LANGUAGE_UPDATE"));
        assert_eq!(b.set_language("fr").unwrap()[1]["data"]["language"], "fr");
    }

    #[test]
    fn the_page_hears_when_it_is_small() {
        let mut b = Bridge::new("draw", lina(), None, "en");
        b.front = true;
        assert_eq!(b.set_small(true), None, "no page yet");
        b.hear(HELLO);
        assert_eq!(b.layout_news(), None, "it did not ask");
        cmd(&mut b, "SUBSCRIBE", Some("ACTIVITY_LAYOUT_MODE_UPDATE"));
        let mode = |v: Option<Value>| v.map(|v| (v[1]["evt"].clone(), v[1]["data"]["layout_mode"].clone()));
        let news = |n: u8| Some((json!("ACTIVITY_LAYOUT_MODE_UPDATE"), json!(n)));
        assert_eq!(mode(b.layout_news()), news(1));
        assert_eq!(b.set_small(true), None, "once");
        assert_eq!(mode(b.set_small(false)), news(0));
        // loaded anew: it starts from large again
        b.set_small(true);
        b.hear(HELLO);
        cmd(&mut b, "SUBSCRIBE", Some("ACTIVITY_LAYOUT_MODE_UPDATE"));
        assert_eq!(mode(b.layout_news()), news(1));
    }

    #[test]
    fn rubbish_and_what_is_not_offered() {
        let mut b = Bridge::new("draw", lina(), None, "ar");
        b.front = true;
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

    /// One box at a time until it closes, only in front, and a no counts.
    #[test]
    fn a_page_cannot_pile_up_boxes() {
        let new = || {
            let mut b = Bridge::new("draw", lina(), Some(Seat { launch_token: "T".into(), ..Default::default() }), "en");
            b.hear(HELLO);
            b
        };
        let asks = [
            (Box_::Link, with("OPEN_EXTERNAL_LINK", None, json!({"url": "https://a.example"}))),
            (Box_::Permissions, with("ZRZUR_ASK_PERMISSIONS", None, json!({"permissions": ["voice.read"]}))),
            (Box_::Invite, with("OPEN_INVITE_DIALOG", None, json!({}))),
        ];
        let shown = |d: Option<Do>| matches!(d, Some(Do::Link { .. } | Do::Ask { .. } | Do::Invite { .. }));
        for (what, m) in &asks {
            let mut b = new();
            assert!(is_error(b.hear(m), 4000), "{what:?}: small, or the person is elsewhere");
            b.front = true;
            assert!(shown(b.hear(m)), "{what:?}");
            for (other, m) in &asks {
                assert!(is_error(b.hear(m), 4000), "{other:?} while {what:?} is open");
            }
            // however long it stays open, and a page that starts again
            b.asked = Instant::now().checked_sub(ASK_AGAIN * 9);
            b.hear(HELLO);
            b.token_answer(None, Some("U".into()));
            assert!(is_error(b.hear(m), 4000), "{what:?} is still open");
            b.closed(*what, true);
            assert!(is_error(b.hear(m), 4000), "{what:?}: not at once");
            b.asked = None;
            assert!(shown(b.hear(m)));
            b.closed(*what, true);
            b.asked = None;
            assert!(is_error(b.hear(m), 4000), "{what:?}: refused twice");
            let (_, other) = asks.iter().find(|(o, _)| o != what).unwrap();
            assert!(shown(b.hear(other)), "another kind still may");
        }
    }
}

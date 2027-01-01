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

use super::known::{self, Came, Facts, Playing};

const MAX_MESSAGE: usize = 64 << 10;
const BURST: f32 = 150.;
const PER_SECOND: f32 = 50.;
/// After an answer, the next question of a page waits this long
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// A fresh launch token at most this often
const TOKEN_AGAIN: Duration = Duration::from_secs(5);
/// What an activity may ask a person for
const PERMISSIONS: [&str; 4] = ["voice.read", "place.read", "presence.write", "friends.read"];
/// What the profile shows changes at most this often; one too soon is refused
const SHOW_AGAIN: Duration = Duration::from_millis(500);
/// Who plays it too is asked of the service at most this often
const FRIENDS_AGAIN: Duration = Duration::from_secs(60);
/// Signing in, and showing a token, at most this often
const SIGN_AGAIN: Duration = Duration::from_secs(1);
const NO_PLACE: &str = "Not allowed by the person: ask for place.read with ZRZUR_ASK_PERMISSIONS";
const NO_FRIENDS: &str =
    "Not allowed by the person: ask for friends.read with ZRZUR_ASK_PERMISSIONS";
/// This many too many in one session: the page is closed.
const FLOOD: u32 = 2000;

#[derive(Debug, PartialEq)]
pub enum Do {
    Send(Value),
    /// the person decides, in the app's own box
    Link {
        nonce: String,
        url: String,
    },
    /// a fresh launch token, not before `wait` is over; the answer goes to
    /// [`Bridge::token_answer`]
    Token {
        nonce: Option<String>,
        wait: Duration,
    },
    /// the person decides, in the app's own box ([`Bridge::ask_answer`])
    Ask {
        nonce: String,
        permissions: Vec<String>,
    },
    /// the app opens its own invite box; `answer` goes back at once, and
    /// [`Bridge::closed`] is told how it ended
    Invite {
        answer: Value,
    },
    /// the page wants to know who the person is: the app asks the server, and
    /// the person where they did not allow it yet ([`Bridge::sign_in_answer`])
    SignIn {
        nonce: String,
        scopes: Vec<String>,
        challenge: Option<String>,
    },
    /// whom this access token stands for ([`Bridge::token_checked`])
    Check {
        nonce: String,
        token: Hidden,
    },
    /// the rest that needs the app: `super::answers` does it and gives the
    /// answer back with [`Bridge::answer`]
    App {
        nonce: String,
        wish: Wish,
    },
    /// the page wants to end
    Close,
}

/// What `super::answers` does for a page
#[derive(Debug, PartialEq)]
pub enum Wish {
    /// the person chooses a picture for it, or not (box)
    Picture,
    /// the person sends this picture of the page to a chat, or not (box)
    Moment { url: String },
    /// the person sends a link to the activity, with these words (box)
    /// and, for the page of who opens it, the page's word and who shared it
    Share {
        words: Option<String>,
        came: Came,
        link: Option<String>,
    },
    /// the friends who play it too: the service knows them
    Friends,
    /// the profile of somebody in it (box), by number
    Profile { person: String },
    /// what the person's profile shows; none: nothing any more
    Show(Option<Playing>),
}

impl Wish {
    /// The command it answers
    pub fn cmd(&self) -> &'static str {
        match self {
            Wish::Picture => "INITIATE_IMAGE_UPLOAD",
            Wish::Moment { .. } => "OPEN_SHARE_MOMENT_DIALOG",
            Wish::Share { .. } => "SHARE_LINK",
            Wish::Friends => "GET_RELATIONSHIPS",
            Wish::Profile { .. } => "OPEN_USER_PROFILE",
            Wish::Show(_) => "SET_ACTIVITY",
        }
    }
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
    Picture,
    Share,
    Profile,
}

/// How often each kind of [`Box_`] was refused
pub type Refused = [u8; 7];

/// So many times "no" to one kind of box, and it does not come again
const REFUSALS: u8 = 2;
/// A profile has no answer: so many of them in a session
const PROFILES: u8 = 8;
/// A box follows from a press in the page not longer ago, as in a browser
const PRESS: Duration = Duration::from_secs(5);

/// Counts messages: so many at once, so many a second.
struct Pace {
    tokens: f32,
    last: Instant,
    over: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            tokens: BURST,
            last: Instant::now(),
            over: 0,
        }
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
            return if self.over > FLOOD {
                Err(())
            } else {
                Ok(false)
            };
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
    pub fn pass(
        &mut self,
        length: usize,
        text: impl FnOnce() -> String,
    ) -> Result<Option<Letter>, ()> {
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
        Ok(Some(Letter {
            text: text(),
            waiting: self.waiting.clone(),
        }))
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
    /// for the links they share ([`Came::referrer`])
    pub referrer: Option<String>,
    /// by whose link and with which word the person came, for `getContext`
    pub launch: Value,
}

/// The room, told only to a page that may know it
#[derive(Clone, Default)]
pub struct Place {
    /// of a private chat the number its developer knows, not the chat's id
    pub channel: String,
    /// empty in a private chat: there is none
    pub server: String,
    pub name: String,
    /// Discord's number: 0 text, 1 private chat, 2 voice, 3 group
    pub kind: u8,
}

impl Place {
    fn guild(&self) -> Value {
        if self.server.is_empty() {
            Value::Null
        } else {
            self.server.as_str().into()
        }
    }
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
    /// when the person pressed in the page last
    pub pressed: Option<Instant>,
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
    /// what the app knows of the people and the place
    facts: Facts,
    /// who the person is on Zrzur, once they signed in to this page
    who: Option<Value>,
    /// a page that just subscribed hears how things are
    first: Vec<Value>,
    shown: Option<Instant>,
    /// friends who play it too and let that be known, as the service said it
    friends: Option<(Instant, Vec<Person>)>,
    /// somebody came since: they may be a friend too
    friends_old: bool,
}

/// An address a page may ask to open: http(s), a plain host, nothing hidden.
fn link(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    (url.len() <= 2048
        && !host.is_empty()
        && !host.contains(['@', '\\', ' ', '%'])
        && url.chars().all(|c| c.is_ascii_graphic()))
    .then(|| url.to_owned())
}

/// What an activity may learn by signing in, from the names of Discord's
/// library; none: something else was asked for. A list, or words in one text.
fn scopes(asked: &Value) -> Option<Vec<String>> {
    let asked: Vec<&str> = match asked {
        Value::String(s) if s.len() <= 1024 => s.split_whitespace().collect(),
        Value::Array(a) => a.iter().map(Value::as_str).collect::<Option<_>>()?,
        _ => return None,
    };
    let mut out = BTreeSet::new();
    for s in Some(asked).filter(|a| a.len() <= 32)? {
        match s {
            "identify" => _ = out.insert("identify"),
            "guilds" | "servers.read" => _ = out.insert("servers.read"),
            // allowed on the start card and by `ZRZUR_ASK_PERMISSIONS`
            "rpc.voice.read"
            | "rpc.activities.write"
            | "activities.write"
            | "guilds.members.read"
            | "relationships.read" => {}
            // mean nothing for somebody who is in the activity already, and
            // where nothing is for sale
            "applications.commands" | "applications.entitlements" => {}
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
    c.len() == 43
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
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
        Self {
            app: app.into(),
            me,
            people: vec![],
            seat,
            asking: false,
            asked: None,
            front: false,
            pressed: None,
            refused: Refused::default(),
            token: Token::default(),
            signing: (false, None),
            checking: (false, None),
            speaking: BTreeSet::new(),
            small: false,
            small_told: false,
            language: language.into(),
            hello: false,
            events: BTreeSet::new(),
            facts: Facts::default(),
            who: None,
            first: vec![],
            shown: None,
            friends: None,
            friends_old: false,
        }
    }

    /// Only whom the service named: it knows whether that friend allowed it
    /// too. The app sees who is a friend and never says it by itself.
    fn relationships(&self) -> Value {
        json!({"relationships": self.friends.iter().flat_map(|f| &f.1).map(|f| self.relationship(f, self.is_here(f))).collect::<Vec<_>>()})
    }

    /// `type` 1: a friend; 0 ([`Bridge::friends_news`]): not told any more
    fn relationship(&self, f: &Person, here: bool) -> Value {
        json!({"type": 1, "user": self.user(f), "here": here})
    }

    fn is_here(&self, f: &Person) -> bool {
        self.people.iter().any(|p| p.id == f.id)
    }

    /// Ask the service again who of them is a friend? For a page that listens,
    /// after somebody came, and not more often than it may ask itself.
    pub fn friends_due(&mut self) -> bool {
        let due = self.friends_old
            && self.hello
            && self.events.contains("RELATIONSHIP_UPDATE")
            && self.may("friends.read")
            && self
                .friends
                .as_ref()
                .is_some_and(|f| f.0.elapsed() >= FRIENDS_AGAIN);
        self.friends_old &= !due;
        due
    }

    /// The answer to [`Bridge::friends_due`]: who is new in it, and who is not
    /// told any more. No answer changes nothing.
    pub fn friends_news(&mut self, all: Option<Vec<Person>>) -> Vec<Value> {
        let (Some(all), true) = (all, self.may("friends.read")) else {
            return vec![];
        };
        let was = self
            .friends
            .replace((Instant::now(), all))
            .map(|f| f.1)
            .unwrap_or_default();
        let now = &self.friends.as_ref().expect("just put there").1;
        let gone = was
            .iter()
            .filter(|w| now.iter().all(|n| n.id != w.id))
            .map(|w| {
                let mut v = self.relationship(w, self.is_here(w));
                v["type"] = 0.into();
                v
            });
        let new = now
            .iter()
            .filter(|n| was.iter().all(|w| w.id != n.id))
            .map(|n| self.relationship(n, self.is_here(n)));
        gone.chain(new)
            .filter(|_| self.hello && self.events.contains("RELATIONSHIP_UPDATE"))
            .map(|v| frame("DISPATCH", "RELATIONSHIP_UPDATE".into(), v, Value::Null))
            .collect()
    }

    /// What the service said; none: no answer, or a no
    pub fn friends_told(&mut self, nonce: &str, all: Option<Vec<Person>>) -> Option<Value> {
        self.friends = all.map(|f| (Instant::now(), f));
        // taken back while it was asked
        if !self.may("friends.read") {
            self.friends = None;
            return self.hello.then(|| {
                frame(
                    "GET_RELATIONSHIPS",
                    "ERROR".into(),
                    json!({"code": 4006, "message": NO_FRIENDS}),
                    nonce.into(),
                )
            });
        }
        let said = if self.friends.is_some() {
            Ok(self.relationships())
        } else {
            Err("Friends can't be told now: go on without, and try again in a minute")
        };
        self.answer("GET_RELATIONSHIPS", nonce, said)
    }

    fn user(&self, p: &Person) -> Value {
        known::user(p, &self.facts.faces)
    }

    fn participants(&self) -> Value {
        self.people.iter().map(|p| self.user(p)).collect()
    }

    /// The person, as the page knows them: signed in, or by their number
    fn myself(&self) -> Value {
        self.who.clone().unwrap_or_else(|| self.user(&self.me))
    }

    fn voice_of(&self, person: &str) -> Option<Value> {
        let voice = self.facts.voice.get(person)?;
        let p = self.people.iter().find(|p| p.id == person)?;
        Some(known::voice_state(self.user(p), &p.name, *voice))
    }

    fn my_member(&self) -> Value {
        let server = self
            .seat
            .as_ref()
            .map(|s| s.place.server.as_str())
            .unwrap_or_default();
        known::member(
            self.myself()["id"].as_str().unwrap_or_default(),
            server,
            self.facts.nick.as_deref(),
        )
    }

    /// For `CURRENT_GUILD_MEMBER_UPDATE`
    fn my_member_news(&self) -> Value {
        let mut m = self.my_member();
        m["color_string"] = self.facts.colour.as_deref().into();
        m
    }

    /// What the app knows now; what is new in it, for a page that listens
    /// and may know it. Asked for often: the same facts cost nothing.
    pub fn set_facts(&mut self, now: Facts) -> Vec<Value> {
        if now == self.facts {
            return vec![];
        }
        let was = std::mem::replace(&mut self.facts, now);
        if let (Some(who), Some(a)) = (&mut self.who, &self.facts.account) {
            who["username"] = a.username.as_str().into();
            who["global_name"] = a.name.as_deref().into();
            who["avatar"] = a.avatar.as_deref().into();
        }
        if !self.hello {
            return vec![];
        }
        let mut out = vec![];
        let mut tell = |evt: &str, data: Value| {
            if self.events.contains(evt) {
                out.push(frame("DISPATCH", evt.into(), data, Value::Null));
            }
        };
        if was.faces != self.facts.faces {
            tell(
                "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE",
                json!({"participants": self.participants()}),
            );
        }
        if was.account != self.facts.account && self.who.is_some() {
            tell("CURRENT_USER_UPDATE", self.myself());
        }
        if (&was.nick, &was.colour) != (&self.facts.nick, &self.facts.colour)
            && self.may("place.read")
        {
            tell("CURRENT_GUILD_MEMBER_UPDATE", self.my_member_news());
        }
        if self.may("voice.read") {
            for (id, _) in self
                .facts
                .voice
                .iter()
                .filter(|(id, v)| was.voice.get(*id) != Some(v))
            {
                if let Some(state) = self.voice_of(id) {
                    tell("VOICE_STATE_UPDATE", state);
                }
            }
        }
        out
    }

    /// What `super::answers` found; nothing for a page that has gone
    pub fn answer(&mut self, cmd: &str, nonce: &str, answer: Result<Value, &str>) -> Option<Value> {
        self.hello.then(|| match answer {
            Ok(data) => frame(cmd, Value::Null, data, nonce.into()),
            Err(why) => frame(
                cmd,
                "ERROR".into(),
                json!({"code": 4000, "message": why}),
                nonce.into(),
            ),
        })
    }

    /// Right after an answer: how things are, for a page that just subscribed
    pub fn first_news(&mut self) -> Vec<Value> {
        let mut out = std::mem::take(&mut self.first);
        out.extend(self.layout_news());
        out
    }

    /// Who is in it now, when that is new to a page that listens
    pub fn set_people(&mut self, people: Vec<Person>) -> Vec<Value> {
        const EVENT: &str = "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE";
        if people == self.people {
            return vec![];
        }
        let was = std::mem::replace(&mut self.people, people);
        let here = |all: &[Person], f: &Person| all.iter().any(|p| p.id == f.id);
        self.friends_old |= self.people.iter().any(|p| !here(&was, p));
        let mut news = vec![];
        if self.hello && self.events.contains(EVENT) {
            news.push(frame(
                "DISPATCH",
                EVENT.into(),
                json!({"participants": self.participants()}),
                Value::Null,
            ));
        }
        if self.hello && self.events.contains("RELATIONSHIP_UPDATE") && self.may("friends.read") {
            let turned = self
                .friends
                .iter()
                .flat_map(|f| &f.1)
                .filter(|f| here(&was, f) != here(&self.people, f));
            news.extend(turned.map(|f| {
                frame(
                    "DISPATCH",
                    "RELATIONSHIP_UPDATE".into(),
                    self.relationship(f, here(&self.people, f)),
                    Value::Null,
                )
            }));
        }
        news
    }

    /// May this box come up now? From here on it counts as open.
    pub fn ask(&mut self, what: Box_) -> Result<(), &'static str> {
        if self.asking || self.asked.is_some_and(|a| a.elapsed() < ASK_AGAIN) {
            return Err(
                "Another question is open, or was a moment ago: ask again in a few seconds, from a press",
            );
        }
        let (most, over) = match what {
            Box_::Profile => (PROFILES, "Enough profiles for this session"),
            _ => (
                REFUSALS,
                "The person said no: don't ask again in this session",
            ),
        };
        if self.refused[what as usize] >= most {
            return Err(over);
        }
        if !self.front {
            return Err("The activity is not in front: ask from a press in your page");
        }
        // each box has its own press; only the first sign-in needs none
        let pressed = self
            .pressed
            .is_some_and(|p| p.elapsed() < PRESS && self.asked.is_none_or(|a| p > a));
        if !pressed && !(what == Box_::SignIn && self.first_sign_in()) {
            return Err("Ask from a press in your page, at most 5 seconds after it");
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
        frame(
            "OPEN_EXTERNAL_LINK",
            Value::Null,
            json!({"opened": opened}),
            nonce.into(),
        )
    }

    pub fn set_language(&mut self, language: &str) -> Option<Value> {
        if self.language == language {
            return None;
        }
        self.language = language.into();
        (self.hello && self.events.contains("ZRZUR_LANGUAGE_UPDATE")).then(|| {
            frame(
                "DISPATCH",
                "ZRZUR_LANGUAGE_UPDATE".into(),
                json!({"language": language}),
                Value::Null,
            )
        })
    }

    /// One message, exactly as the page sent it.
    pub fn hear(&mut self, raw: &str) -> Option<Do> {
        let Ok(Value::Array(m)) = serde_json::from_str::<Value>(raw) else {
            return None;
        };
        let (Some(op), Some(Value::Object(d))) = (m.first().and_then(Value::as_u64), m.get(1))
        else {
            return None;
        };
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
        self.who = None;
        self.first.clear();
        let text = |k: &str| d.get(k).and_then(Value::as_str);
        let refused = |code: u32, message: &str| {
            Some(Do::Send(json!([2, {"code": code, "message": message}])))
        };
        if d.get("v").and_then(Value::as_u64) != Some(1) {
            return refused(4004, "Invalid version: Zrzur speaks version 1");
        }
        if text("encoding") != Some("json") {
            return refused(4005, "Invalid encoding: only json");
        }
        if text("client_id") != Some(self.app.as_str()) {
            return refused(4000, "Invalid client id: use the id of your Zrzur bot");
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
        let wait = self
            .token
            .last
            .map_or(Duration::ZERO, |l| TOKEN_AGAIN.saturating_sub(l.elapsed()));
        Some(Do::Token { nonce, wait })
    }

    /// The fresh token, or none: the person is not in the session any more
    pub fn token_answer(&mut self, nonce: Option<&str>, token: Option<String>) -> Option<Value> {
        self.token.fetching = false;
        self.token.last = Some(Instant::now());
        let waits = std::mem::take(&mut self.token.hello);
        if waits {
            let Some(token) = token else {
                return Some(json!([2, {"code": 1000, "message": "The session is over"}]));
            };
            self.seat.as_mut()?.launch_token = token;
            return Some(self.ready());
        }
        // the page that asked has gone
        let nonce = nonce.filter(|_| self.hello)?;
        Some(match token {
            Some(t) => frame(
                "ZRZUR_LAUNCH_TOKEN",
                Value::Null,
                json!({"launch_token": t}),
                nonce.into(),
            ),
            None => frame(
                "ZRZUR_LAUNCH_TOKEN",
                "ERROR".into(),
                json!({"code": 4000, "message": "The session is over"}),
                nonce.into(),
            ),
        })
    }

    /// The person answered: `allowed` is all they allow now, none: no change
    pub fn ask_answer(&mut self, nonce: &str, allowed: Option<Vec<String>>) -> Vec<Value> {
        let Some(seat) = &mut self.seat else {
            return vec![];
        };
        let new = allowed.filter(|a| *a != seat.allowed);
        let changed = new.is_some();
        if let Some(new) = new {
            seat.allowed = new;
        }
        let data = json!({"permissions": seat.allowed});
        if !self.hello {
            return vec![];
        }
        let mut out = vec![frame(
            "ZRZUR_ASK_PERMISSIONS",
            Value::Null,
            data.clone(),
            nonce.into(),
        )];
        if changed && self.events.contains("ZRZUR_PERMISSIONS_UPDATE") {
            out.push(frame(
                "DISPATCH",
                "ZRZUR_PERMISSIONS_UPDATE".into(),
                data,
                Value::Null,
            ));
        }
        out
    }

    /// The code for the page's server, or why there is none
    pub fn sign_in_answer(&mut self, nonce: &str, code: Result<String, &str>) -> Option<Value> {
        self.signing.0 = false;
        // the page that asked has gone
        self.hello.then(|| match code {
            Ok(code) => frame(
                "AUTHORIZE",
                Value::Null,
                json!({"code": code}),
                nonce.into(),
            ),
            Err(why) => frame(
                "AUTHORIZE",
                "ERROR".into(),
                json!({"code": 4000, "message": why}),
                nonce.into(),
            ),
        })
    }

    /// Whom the page's access token stands for; none: for nobody here
    pub fn token_checked(&mut self, nonce: &str, known: Option<Known>) -> Option<Value> {
        self.checking.0 = false;
        if !self.hello {
            return None;
        }
        let Some(k) = known else {
            return Some(frame(
                "AUTHENTICATE",
                "ERROR".into(),
                json!({"code": 4009, "message": "Invalid token"}),
                nonce.into(),
            ));
        };
        self.who = k.user.map(|u| {
            json!({
                "id": u["_id"], "username": u["username"], "global_name": u["display_name"], "discriminator": u["discriminator"],
                "avatar": u["avatar"]["_id"], "avatar_decoration_data": null, "flags": 0, "public_flags": 0, "bot": false,
                // ours: which of the people in it this account is
                "activity_user_id": self.me.id,
            })
        });
        // it did not ask who it is: as in the list of people
        let who = self.myself();
        // the name the page's library knows as well
        let scopes: Vec<&str> = k
            .scopes
            .iter()
            .flat_map(|s| {
                if s == "servers.read" {
                    vec!["servers.read", "guilds"]
                } else {
                    vec![s.as_str()]
                }
            })
            .collect();
        let until = chrono::DateTime::from_timestamp_millis(k.until)
            .unwrap_or_default()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let data = json!({
            "access_token": k.token.0, "user": who, "scopes": scopes, "expires": until,
            "application": {"id": self.app, "name": k.name, "description": "", "icon": null, "rpc_origins": []},
        });
        Some(frame("AUTHENTICATE", Value::Null, data, nonce.into()))
    }

    pub fn may(&self, permission: &str) -> bool {
        self.seat
            .as_ref()
            .is_some_and(|s| s.allowed.iter().any(|a| a == permission))
    }

    /// Who speaks now, by number, only those who may be told of
    pub fn set_speaking(&mut self, now: BTreeSet<String>) -> Vec<Value> {
        let now = if self.hello && self.may("voice.read") {
            now
        } else {
            BTreeSet::new()
        };
        let room = self
            .seat
            .as_ref()
            .map(|s| s.place.channel.clone())
            .unwrap_or_default();
        let mut out = vec![];
        for (evt, who) in [
            ("SPEAKING_START", now.difference(&self.speaking)),
            ("SPEAKING_STOP", self.speaking.difference(&now)),
        ] {
            if self.events.contains(evt) {
                out.extend(who.map(|id| {
                    frame(
                        "DISPATCH",
                        evt.into(),
                        json!({"channel_id": room, "user_id": id}),
                        Value::Null,
                    )
                }));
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
        if self.small == self.small_told
            || !self.hello
            || !self.events.contains("ACTIVITY_LAYOUT_MODE_UPDATE")
        {
            return None;
        }
        self.small_told = self.small;
        Some(frame(
            "DISPATCH",
            "ACTIVITY_LAYOUT_MODE_UPDATE".into(),
            json!({"layout_mode": u8::from(self.small)}),
            Value::Null,
        ))
    }

    fn ready(&mut self) -> Value {
        self.hello = true;
        self.token.used = true;
        let mut ours = json!({"language": self.language, "participants": self.participants()});
        if let Some(seat) = &self.seat {
            ours["launch_token"] = seat.launch_token.as_str().into();
            ours["permissions"] = json!(seat.allowed);
        }
        // its library takes neither a missing `config` nor an empty picture
        let mut me = self.user(&self.me);
        me.as_object_mut().map(|m| m.remove("avatar"));
        let config = json!({"cdn_host": "", "api_endpoint": "", "environment": "production"});
        frame(
            "DISPATCH",
            "READY".into(),
            json!({"v": 1, "config": config, "user": me, "zrzur": ours}),
            Value::Null,
        )
    }

    fn command(&mut self, d: &Map<String, Value>) -> Option<Do> {
        let text = |k: &str| {
            d.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 64)
        };
        let (cmd, nonce) = (text("cmd")?, text("nonce")?);
        let error = |code: u32, message: &str| {
            Some(Do::Send(frame(
                cmd,
                "ERROR".into(),
                json!({"code": code, "message": message}),
                nonce.into(),
            )))
        };
        let ok = |data: Value| Some(Do::Send(frame(cmd, Value::Null, data, nonce.into())));
        let app = |wish: Wish| {
            Some(Do::App {
                nonce: nonce.into(),
                wish,
            })
        };
        let arg = |k: &str| d.get("args").and_then(|a| a.get(k));
        let word = |k: &str| arg(k).and_then(Value::as_str);
        match (cmd, text("evt")) {
            // the old name is what the library sent before 2.5
            (
                "GET_ACTIVITY_INSTANCE_CONNECTED_PARTICIPANTS"
                | "GET_INSTANCE_CONNECTED_PARTICIPANTS",
                _,
            ) => ok(json!({"participants": self.participants()})),
            ("GET_PLATFORM_BEHAVIORS", _) => ok(json!({"iosKeyboardResizesView": false})),
            ("USER_SETTINGS_GET_LOCALE", _) => ok(json!({"locale": self.language})),
            ("ENCOURAGE_HW_ACCELERATION", _) => ok(json!({"enabled": true})),
            ("SET_ORIENTATION_LOCK_STATE" | "CAPTURE_LOG", _) => ok(Value::Null),
            ("SET_CONFIG", _) => ok(json!({"use_interactive_pip": false})),
            ("OPEN_EXTERNAL_LINK", _) if self.seat.is_some() => {
                match d.get("args").and_then(|a| a["url"].as_str()).and_then(link) {
                    None => error(
                        4000,
                        "Invalid address: a whole one is needed, such as https://example.com/page",
                    ),
                    Some(url) => match self.ask(Box_::Link) {
                        Err(why) => error(4000, why),
                        Ok(()) => Some(Do::Link {
                            nonce: nonce.into(),
                            url,
                        }),
                    },
                }
            }
            // who gets it is the person's choice and never told, whomever the
            // page had in mind
            ("OPEN_INVITE_DIALOG" | "INVITE_USER_EMBEDDED", _) if self.seat.is_some() => {
                match self.ask(Box_::Invite) {
                    Err(why) => error(4000, why),
                    Ok(()) => Some(Do::Invite {
                        answer: frame(cmd, Value::Null, Value::Null, nonce.into()),
                    }),
                }
            }
            ("ZRZUR_LAUNCH_TOKEN", _) if self.seat.is_some() => {
                if self.token.fetching || self.token.last.is_some_and(|l| l.elapsed() < TOKEN_AGAIN)
                {
                    return error(
                        4000,
                        "Too soon: wait for the answer before, and a few seconds after it",
                    );
                }
                self.fetch(Some(nonce.into()))
            }
            ("ZRZUR_ASK_PERMISSIONS", _) if self.seat.is_some() => {
                let asked = d
                    .get("args")
                    .and_then(|a| a["permissions"].as_array())
                    .filter(|a| a.len() <= PERMISSIONS.len());
                let Some(asked) = asked.and_then(|a| {
                    a.iter()
                        .map(|p| p.as_str().filter(|p| PERMISSIONS.contains(p)))
                        .collect::<Option<BTreeSet<_>>>()
                }) else {
                    return error(
                        4000,
                        "Invalid permissions: a list of voice.read, place.read, presence.write",
                    );
                };
                let new: Vec<String> = asked
                    .into_iter()
                    .filter(|p| !self.may(p))
                    .map(str::to_owned)
                    .collect();
                if new.is_empty() {
                    return ok(json!({"permissions": self.seat.as_ref().map(|s| &s.allowed)}));
                }
                match self.ask(Box_::Permissions) {
                    Err(why) => error(4000, why),
                    Ok(()) => Some(Do::Ask {
                        nonce: nonce.into(),
                        permissions: new,
                    }),
                }
            }
            ("AUTHORIZE", _) if self.seat.is_some() => {
                let args = d.get("args").unwrap_or(&Value::Null);
                if args["client_id"].as_str().is_some_and(|id| id != self.app) {
                    return error(4007, "Invalid client id");
                }
                let nothing = json!([]);
                let asked = ["scope", "scopes"]
                    .into_iter()
                    .map(|k| &args[k])
                    .find(|v| !v.is_null())
                    .unwrap_or(&nothing);
                let Some(scopes) = scopes(asked) else {
                    return error(
                        4002,
                        "Invalid scope: identify and guilds can be asked for here",
                    );
                };
                let challenge = match (&args["code_challenge"], &args["code_challenge_method"]) {
                    (Value::Null, _) => None,
                    (Value::String(c), Value::Null) if is_challenge(c) => Some(c.clone()),
                    (Value::String(c), Value::String(m)) if m == "S256" && is_challenge(c) => {
                        Some(c.clone())
                    }
                    _ => return error(4000, "code_challenge must be one of S256"),
                };
                if !begin(&mut self.signing) {
                    return error(
                        4000,
                        "Too soon: wait for the answer before, and a few seconds after it",
                    );
                }
                Some(Do::SignIn {
                    nonce: nonce.into(),
                    scopes,
                    challenge,
                })
            }
            ("AUTHENTICATE", _) if self.seat.is_some() => {
                let token = d
                    .get("args")
                    .and_then(|a| a["access_token"].as_str())
                    .filter(|t| {
                        !t.is_empty() && t.len() <= 512 && t.chars().all(|c| c.is_ascii_graphic())
                    });
                let Some(token) = token else {
                    return error(4009, "Invalid token");
                };
                if !begin(&mut self.checking) {
                    return error(
                        4000,
                        "Too soon: wait for the answer before, and a few seconds after it",
                    );
                }
                Some(Do::Check {
                    nonce: nonce.into(),
                    token: Hidden(token.to_owned()),
                })
            }
            ("GET_CHANNEL", _) if self.seat.is_some() => {
                let place = self
                    .seat
                    .as_ref()
                    .map(|s| &s.place)
                    .filter(|_| self.may("place.read"));
                match place {
                    None => error(4006, NO_PLACE),
                    // no other room is told of, not even that it exists
                    Some(p)
                        if d.get("args").and_then(|a| a["channel_id"].as_str())
                            != Some(&p.channel) =>
                    {
                        error(4005, "Invalid channel")
                    }
                    Some(p) => {
                        let voice: Vec<Value> = match self.may("voice.read") {
                            true => self
                                .facts
                                .voice
                                .keys()
                                .filter_map(|id| self.voice_of(id))
                                .collect(),
                            false => vec![],
                        };
                        ok(json!({
                            "id": p.channel, "guild_id": p.guild(), "name": p.name, "type": p.kind, "topic": self.facts.topic,
                            "voice_states": voice, "messages": [],
                        }))
                    }
                }
            }
            (
                "GET_CHANNEL_PERMISSIONS"
                | "GET_CHANNELS"
                | "GET_GUILD"
                | "GET_CURRENT_USER_GUILD_MEMBER"
                | "GET_GUILD_MEMBER",
                _,
            ) if self.seat.is_some() => {
                let Some(place) = self
                    .seat
                    .as_ref()
                    .map(|s| &s.place)
                    .filter(|_| self.may("place.read"))
                else {
                    return error(4006, NO_PLACE);
                };
                // no other server is told of, not even that it exists
                if cmd != "GET_CHANNEL_PERMISSIONS"
                    && word("guild_id").is_some_and(|g| g != place.server)
                {
                    return error(4003, "Invalid guild");
                }
                if cmd == "GET_GUILD" && place.server.is_empty() {
                    return error(4003, "Invalid guild");
                }
                ok(match cmd {
                    // text: more than a number of the page's language holds
                    "GET_CHANNEL_PERMISSIONS" => {
                        json!({"permissions": self.facts.rights.to_string()})
                    }
                    // the room they are in, and no word of the others
                    "GET_CHANNELS" => {
                        json!({"channels": [{"id": place.channel, "name": place.name, "type": place.kind}]})
                    }
                    "GET_GUILD" => {
                        json!({"id": place.server, "name": self.facts.server_name, "icon_url": null, "vanity_url_code": null})
                    }
                    "GET_CURRENT_USER_GUILD_MEMBER" => self.my_member(),
                    _ => match word("user_id") {
                        Some(id)
                            if id == self.me.id
                                || self.who.as_ref().is_some_and(|w| w["id"] == id) =>
                        {
                            self.my_member()
                        }
                        id => self
                            .people
                            .iter()
                            .find(|p| Some(p.id.as_str()) == id)
                            .map_or(Value::Null, |p| {
                                known::member(&p.id, &place.server, Some(&p.name))
                            }),
                    },
                })
            }
            ("GET_CONTEXT", _) if self.seat.is_some() => {
                let place = self.seat.as_ref().map(|s| &s.place);
                let launch = self
                    .seat
                    .as_ref()
                    .map(|s| &s.launch)
                    .filter(|l| l.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                ok(
                    json!({"surface": {"type": place.map(|p| p.kind), "channel_id": place.map(|p| &p.channel), "guild_id": place.map(Place::guild)}, "launch": launch, "platform": "desktop"}),
                )
            }
            ("GET_CURRENT_USER", _) => ok(self.myself()),
            // only somebody who is in it
            ("GET_USER", _) => ok(match word("id") {
                Some(id) if self.who.as_ref().is_some_and(|w| w["id"] == id) => self.myself(),
                id => self
                    .people
                    .iter()
                    .find(|p| Some(p.id.as_str()) == id)
                    .map_or(Value::Null, |p| self.user(p)),
            }),
            ("GET_RELATIONSHIPS", _) if self.seat.is_some() => {
                if !self.may("friends.read") {
                    return error(4006, NO_FRIENDS);
                }
                if self
                    .friends
                    .as_ref()
                    .is_some_and(|f| f.0.elapsed() < FRIENDS_AGAIN)
                {
                    return ok(self.relationships());
                }
                app(Wish::Friends)
            }
            // nothing is for sale (K67): a shop of the page is empty and the
            // game goes on
            ("GET_SKUS_EMBEDDED" | "GET_SKUS", _) if self.seat.is_some() => ok(json!({"skus": []})),
            ("GET_ENTITLEMENTS_EMBEDDED" | "GET_ENTITLEMENTS", _) if self.seat.is_some() => {
                ok(json!({"entitlements": []}))
            }
            // a clear no: an empty answer could pass for a purchase
            ("START_PURCHASE", _) if self.seat.is_some() => error(
                4000,
                "Nothing is for sale on Zrzur: getSkus() is empty, hide the shop then",
            ),
            ("GET_QUEST_ENROLLMENT_STATUS", _) if self.seat.is_some() => {
                match word("quest_id").filter(|q| q.len() <= 64) {
                    Some(quest) => {
                        ok(json!({"quest_id": quest, "is_enrolled": false, "enrolled_at": null}))
                    }
                    None => error(4000, "quest_id is missing"),
                }
            }
            ("QUEST_START_TIMER", _) if self.seat.is_some() => ok(json!({"success": false})),
            // the seat at our gateway lasts as long as the session: nothing
            // to renew, and no secret
            ("REQUEST_PROXY_TICKET_REFRESH", _) if self.seat.is_some() => {
                ok(json!({"ticket": "not-needed"}))
            }
            ("SET_ACTIVITY", _) if self.seat.is_some() => {
                if !self.may("presence.write") {
                    return error(
                        4006,
                        "Not allowed by the person: ask for presence.write with ZRZUR_ASK_PERMISSIONS",
                    );
                }
                let now = chrono::Utc::now().timestamp_millis();
                let Ok(playing) = known::playing(arg("activity").unwrap_or(&Value::Null), now)
                else {
                    return error(4000, "Invalid activity: details and state are texts");
                };
                if self.shown.is_some_and(|s| s.elapsed() < SHOW_AGAIN) {
                    return error(4000, "Too soon: change the activity at most twice a second");
                }
                self.shown = Some(Instant::now());
                app(Wish::Show(playing))
            }
            ("INITIATE_IMAGE_UPLOAD", _) if self.seat.is_some() => match self.ask(Box_::Picture) {
                Err(why) => error(4000, why),
                Ok(()) => app(Wish::Picture),
            },
            ("OPEN_SHARE_MOMENT_DIALOG", _) if self.seat.is_some() => {
                match word("mediaUrl").filter(|u| !u.is_empty() && u.len() <= MAX_MESSAGE) {
                    None => error(4000, "mediaUrl is missing"),
                    Some(url) => match self.ask(Box_::Share) {
                        Err(why) => error(4000, why),
                        Ok(()) => app(Wish::Moment { url: url.into() }),
                    },
                }
            }
            ("SHARE_LINK", _) if self.seat.is_some() => {
                let words = word("message").unwrap_or_default();
                let custom = word("custom_id").filter(|c| !c.is_empty());
                // one its server made, with a title and a picture
                let link = word("link_id").filter(|l| !l.is_empty());
                if link.is_some_and(|l| !crate::ui::own_links::is_id(l)) {
                    return error(
                        4000,
                        "link_id is the id of a link made with POST /bots/<bot>/room_app_links",
                    );
                }
                if words.chars().count() > 1000 || custom.is_some_and(|c| !Came::is_custom(c)) {
                    return error(
                        4000,
                        "message has at most 1000 letters; custom_id 1 to 64 of A-Z a-z 0-9 . _ ~ -",
                    );
                }
                let came = Came {
                    custom: custom.map(str::to_owned),
                    referrer: self.seat.as_ref().and_then(|s| s.referrer.clone()),
                };
                match self.ask(Box_::Share) {
                    Err(why) => error(4000, why),
                    Ok(()) => app(Wish::Share {
                        words: known::plain(words, 1000),
                        came,
                        link: link.map(str::to_owned),
                    }),
                }
            }
            ("OPEN_USER_PROFILE", _) if self.seat.is_some() => {
                let mine =
                    |id: &str| id == self.me.id || self.who.as_ref().is_some_and(|w| w["id"] == id);
                let Some(person) = word("user_id").and_then(|id| {
                    if mine(id) {
                        Some(self.me.id.clone())
                    } else {
                        self.people
                            .iter()
                            .find(|p| p.id == id)
                            .map(|p| p.id.clone())
                    }
                }) else {
                    return error(4010, "Invalid user: only people in the activity");
                };
                match self.ask(Box_::Profile) {
                    Err(why) => error(4000, why),
                    Ok(()) => app(Wish::Profile { person }),
                }
            }
            ("SUBSCRIBE" | "UNSUBSCRIBE", Some(evt)) if self.offers(evt) => {
                if cmd == "UNSUBSCRIBE" {
                    self.events.remove(evt);
                } else {
                    if let Err((code, why)) =
                        self.may_hear(evt, d.get("args").unwrap_or(&Value::Null))
                    {
                        return error(code, why);
                    }
                    self.events.insert(evt.to_owned());
                    if evt == "VOICE_STATE_UPDATE" {
                        let all: Vec<Value> = self
                            .facts
                            .voice
                            .keys()
                            .filter_map(|id| self.voice_of(id))
                            .collect();
                        self.first.extend(
                            all.into_iter()
                                .map(|v| frame("DISPATCH", evt.into(), v, Value::Null)),
                        );
                    }
                    let now = match evt {
                        "ORIENTATION_UPDATE" => Some(json!({"screen_orientation": 1})),
                        "THERMAL_STATE_UPDATE" => Some(json!({"thermal_state": 0})),
                        "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE" => {
                            Some(json!({"participants": self.participants()}))
                        }
                        "CURRENT_USER_UPDATE" => Some(self.myself()),
                        "CURRENT_GUILD_MEMBER_UPDATE" => Some(self.my_member_news()),
                        _ => None,
                    };
                    self.first
                        .extend(now.map(|data| frame("DISPATCH", evt.into(), data, Value::Null)));
                }
                ok(json!({"evt": evt}))
            }
            ("SUBSCRIBE" | "UNSUBSCRIBE", _) => error(
                4004,
                "Invalid event: Zrzur doesn't have it. Go on without; the guide Coming from Discord lists all",
            ),
            _ => error(
                4002,
                "Invalid command: Zrzur doesn't have it. Go on without; the guide Coming from Discord lists all",
            ),
        }
    }

    /// The events there are. Our own games hear fewer.
    fn offers(&self, evt: &str) -> bool {
        match evt {
            "ZRZUR_PERMISSIONS_UPDATE" | "ZRZUR_LANGUAGE_UPDATE" | "ACTIVITY_LAYOUT_MODE_UPDATE" | "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE" => true,
            "SPEAKING_START" | "SPEAKING_STOP" | "VOICE_STATE_UPDATE" | "CURRENT_USER_UPDATE" | "CURRENT_GUILD_MEMBER_UPDATE" | "RELATIONSHIP_UPDATE"
            | "ORIENTATION_UPDATE" | "THERMAL_STATE_UPDATE"
            // they never come here; a page may wait for them all the same
            | "ENTITLEMENT_CREATE" | "ACTIVITY_JOIN" | "QUEST_ENROLLMENT_STATUS_UPDATE" => self.seat.is_some(),
            _ => false,
        }
    }

    fn may_hear(&self, evt: &str, args: &Value) -> Result<(), (u32, &'static str)> {
        let place = self.seat.as_ref().map(|s| &s.place);
        match evt {
            "SPEAKING_START" | "SPEAKING_STOP" | "VOICE_STATE_UPDATE" => {
                if !self.may("voice.read") {
                    return Err((
                        4006,
                        "Not allowed by the person: ask for voice.read with ZRZUR_ASK_PERMISSIONS",
                    ));
                }
                // this room, or none said: the same
                match &args["channel_id"] {
                    Value::Null => Ok(()),
                    c if c.as_str() == place.map(|p| p.channel.as_str()) => Ok(()),
                    _ => Err((4005, "Invalid channel: only the room of the activity")),
                }
            }
            "CURRENT_USER_UPDATE" if self.who.is_none() => {
                Err((4006, "Sign the person in first, with identify"))
            }
            "CURRENT_GUILD_MEMBER_UPDATE" => {
                if !self.may("place.read") {
                    return Err((4006, NO_PLACE));
                }
                match &args["guild_id"] {
                    Value::Null => Ok(()),
                    g if g.as_str() == place.map(|p| p.server.as_str()) => Ok(()),
                    _ => Err((4003, "Invalid guild")),
                }
            }
            "RELATIONSHIP_UPDATE" if !self.may("friends.read") => Err((4006, NO_FRIENDS)),
            _ => Ok(()),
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
        Person {
            id: "1".into(),
            name: "Lina".into(),
        }
    }

    /// A page can't start a stream or bring its box, whatever it calls it
    #[test]
    fn a_page_starts_no_stream() {
        let seat = Seat {
            launch_token: "T".into(),
            allowed: vec!["voice.read".into()],
            ..Default::default()
        };
        let mut b = Bridge::new("draw", lina(), Some(seat), "en");
        (b.front, b.pressed) = (true, Some(Instant::now()));
        b.hear(HELLO);
        for c in [
            "STREAM",
            "START_STREAM",
            "ZRZUR_STREAM",
            "SHARE_SCREEN",
            "START_SCREEN_SHARE",
            "OPEN_SHARE_MOMENT_DIALOG",
            "SHARE_LINK",
            "SET_ACTIVITY",
        ] {
            assert!(
                matches!(
                    cmd(&mut b, c, None),
                    None | Some(
                        Do::Send(_)
                            | Do::App {
                                wish: Wish::Share { .. },
                                ..
                            }
                    )
                ),
                "{c}"
            );
        }
        // everything a page can bring about: who adds to it looks here
        let harmless = |d: Do| match d {
            // pictures it is given and words, in the person's own hands
            Do::App { .. } => true,
            Do::Send(_)
            | Do::Link { .. }
            | Do::Token { .. }
            | Do::Ask { .. }
            | Do::Invite { .. }
            | Do::SignIn { .. }
            | Do::Check { .. }
            | Do::Close => true,
        };
        assert!(harmless(Do::Close));
    }

    #[test]
    fn a_page_of_a_bot() {
        let seat = Seat {
            launch_token: "T".into(),
            allowed: vec!["voice.read".into()],
            ..Default::default()
        };
        let mut b = Bridge::new("draw", lina(), Some(seat), "ar");
        (b.front, b.pressed) = (true, Some(Instant::now()));
        assert!(b.set_people(vec![lina()]).is_empty());
        let Some(Do::Send(v)) = b.hear(HELLO) else {
            panic!()
        };
        assert_eq!(
            (
                &v[1]["data"]["zrzur"]["launch_token"],
                &v[1]["data"]["zrzur"]["permissions"][0]
            ),
            (&json!("T"), &json!("voice.read"))
        );
        cmd(
            &mut b,
            "SUBSCRIBE",
            Some("ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE"),
        );
        let v = b
            .set_people(vec![
                lina(),
                Person {
                    id: "2".into(),
                    name: "Sam".into(),
                },
            ])
            .remove(0);
        assert_eq!(v[1]["data"]["participants"][1]["username"], "Sam");
        let mut open = |url: &str| {
            b.hear(
                &json!([1, {"cmd": "OPEN_EXTERNAL_LINK", "args": {"url": url}, "nonce": "n"}])
                    .to_string(),
            )
        };
        assert!(matches!(open("https://a.example/x"), Some(Do::Link { .. })));
        assert!(
            matches!(open("https://b.example"), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"),
            "one question at a time"
        );
        // started anew: its first token is used up, so it gets another
        assert_eq!(
            b.hear(HELLO),
            Some(Do::Token {
                nonce: None,
                wait: Duration::ZERO
            })
        );
        assert_eq!(b.hear(HELLO), None, "one is on its way");
        assert_eq!(
            b.token_answer(None, Some("U".into())).unwrap()[1]["data"]["zrzur"]["launch_token"],
            "U"
        );
        assert!(
            matches!(b.hear(HELLO), Some(Do::Token { wait, .. }) if wait > Duration::from_secs(3)),
            "not as often as it likes"
        );
        assert_eq!(
            b.token_answer(None, None).unwrap()[0],
            2,
            "not in it any more"
        );
        b.token.last = None;
        assert!(matches!(b.hear(HELLO), Some(Do::Token { .. })));
        b.token_answer(None, Some("V".into()));
        let again = |b: &mut Bridge| {
            b.hear(&json!([1, {"cmd": "OPEN_EXTERNAL_LINK", "args": {"url": "https://c.example"}, "nonce": "n"}]).to_string())
        };
        assert!(
            matches!(again(&mut b), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"),
            "a new start does not reset it"
        );
        assert_eq!(b.link_answer("n", false)[1]["data"]["opened"], false);
        b.closed(Box_::Link, true);
        assert!(
            matches!(again(&mut b), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"),
            "not at once after the answer"
        );
        b.asked = None;
        assert!(matches!(again(&mut b), Some(Do::Link { .. })));
        for l in [
            "javascript:alert(1)",
            "file:///c:/",
            "zrzur://invite",
            "https://",
            "https://zrzur.com@evil.example",
            "https://a\\b",
            "HTTPS://x",
        ] {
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
        let place = Place {
            channel: "R".into(),
            server: "S".into(),
            name: "Nest".into(),
            kind: 2,
        };
        let mut b = Bridge::new(
            "draw",
            lina(),
            Some(Seat {
                launch_token: "T".into(),
                allowed: vec![],
                place,
                referrer: None,
                launch: Value::Null,
            }),
            "ar",
        );
        (b.front, b.pressed) = (true, Some(Instant::now()));
        b.hear(HELLO);
        let room = json!({"channel_id": "R"});
        assert!(is_error(
            b.hear(&with("GET_CHANNEL", None, room.clone())),
            4006
        ));
        assert!(is_error(
            b.hear(&with("SUBSCRIBE", Some("SPEAKING_START"), room.clone())),
            4006
        ));
        assert!(is_error(
            b.hear(&with(
                "ZRZUR_ASK_PERMISSIONS",
                None,
                json!({"permissions": ["everything"]})
            )),
            4000
        ));
        assert!(is_error(
            b.hear(&with("ZRZUR_ASK_PERMISSIONS", None, json!({}))),
            4000
        ));
        b.hear(&with(
            "SUBSCRIBE",
            Some("ZRZUR_PERMISSIONS_UPDATE"),
            json!({}),
        ));
        let ask = with(
            "ZRZUR_ASK_PERMISSIONS",
            None,
            json!({"permissions": ["voice.read", "place.read"]}),
        );
        assert!(
            matches!(b.hear(&ask), Some(Do::Ask { permissions, .. }) if permissions.len() == 2)
        );
        assert!(is_error(b.hear(&ask), 4000), "one box at a time");
        // a no is an answer, and nothing changed
        b.closed(Box_::Permissions, true);
        let v = b.ask_answer("n", None);
        assert_eq!((v.len(), &v[0][1]["data"]["permissions"]), (1, &json!([])));
        b.asked = None;
        assert!(b.hear(&ask).is_some());
        b.closed(Box_::Permissions, false);
        assert_eq!(
            b.ask_answer("n", Some(vec!["voice.read".into(), "place.read".into()]))
                .len(),
            2,
            "the answer and the event"
        );
        assert!(
            matches!(b.hear(&ask), Some(Do::Send(v)) if v[1]["evt"].is_null()),
            "nothing left to ask"
        );
        assert!(
            matches!(b.hear(&with("GET_CHANNEL", None, room.clone())), Some(Do::Send(v)) if v[1]["data"]["name"] == "Nest")
        );
        assert!(is_error(
            b.hear(&with("GET_CHANNEL", None, json!({"channel_id": "other"}))),
            4005
        ));
        assert!(is_error(
            b.hear(&with(
                "SUBSCRIBE",
                Some("SPEAKING_START"),
                json!({"channel_id": "other"})
            )),
            4005
        ));
        for e in ["SPEAKING_START", "SPEAKING_STOP"] {
            b.hear(&with("SUBSCRIBE", Some(e), room.clone()));
        }
        assert_eq!(
            b.set_speaking(["1".to_owned()].into())[0][1]["data"],
            json!({"channel_id": "R", "user_id": "1"})
        );
        assert!(
            b.set_speaking(["1".to_owned()].into()).is_empty(),
            "said once"
        );
        assert_eq!(b.set_speaking(["2".to_owned()].into()).len(), 2);
        assert!(matches!(
            b.hear(&with("ZRZUR_LAUNCH_TOKEN", None, json!({}))),
            Some(Do::Token { nonce: Some(_), .. })
        ));
        assert_eq!(
            b.token_answer(Some("n"), Some("W".into())).unwrap()[1]["data"]["launch_token"],
            "W"
        );
        assert!(
            is_error(b.hear(&with("ZRZUR_LAUNCH_TOKEN", None, json!({}))), 4000),
            "at most every 5 seconds"
        );
        b.asked = None;
        assert!(
            matches!(b.hear(&with("OPEN_INVITE_DIALOG", None, json!({}))), Some(Do::Invite { answer }) if answer[1]["data"].is_null() && answer[1]["nonce"] == "n")
        );
        assert!(
            is_error(b.hear(&with("OPEN_INVITE_DIALOG", None, json!({}))), 4000),
            "not box after box"
        );
        // our own game has none of it
        let mut own = Bridge::new("draw", lina(), None, "ar");
        own.hear(HELLO);
        for c in [
            "ZRZUR_LAUNCH_TOKEN",
            "ZRZUR_ASK_PERMISSIONS",
            "GET_CHANNEL",
            "OPEN_INVITE_DIALOG",
            "AUTHORIZE",
            "AUTHENTICATE",
        ] {
            assert!(
                is_error(own.hear(&with(c, None, room.clone())), 4002),
                "{c}"
            );
        }
    }

    /// The page asks for a token again and again after a lost connection: one
    /// question that failed does not close the way for the next
    #[test]
    fn no_token_is_an_answer_too() {
        let mut b = Bridge::new(
            "draw",
            lina(),
            Some(Seat {
                launch_token: "T".into(),
                ..Default::default()
            }),
            "en",
        );
        b.hear(HELLO);
        let ask = |b: &mut Bridge| b.hear(&with("ZRZUR_LAUNCH_TOKEN", None, json!({})));
        assert!(matches!(
            ask(&mut b),
            Some(Do::Token { nonce: Some(_), .. })
        ));
        assert!(is_error(ask(&mut b), 4000), "one at a time");
        assert_eq!(b.token_answer(Some("n"), None).unwrap()[1]["evt"], "ERROR");
        b.token.last = Instant::now().checked_sub(TOKEN_AGAIN);
        assert!(matches!(
            ask(&mut b),
            Some(Do::Token { nonce: Some(_), .. })
        ));
    }

    #[test]
    fn signing_in_goes_through_the_app() {
        let new = || {
            let mut b = Bridge::new(
                "draw",
                lina(),
                Some(Seat {
                    launch_token: "T".into(),
                    ..Default::default()
                }),
                "en",
            );
            b.hear(HELLO);
            b
        };
        let good = "a".repeat(43);
        let sign = |args: Value| new().hear(&with("AUTHORIZE", None, args));
        let asked = |scope: Value| match sign(
            json!({"client_id": "draw", "response_type": "code", "scope": scope, "prompt": "none"}),
        ) {
            Some(Do::SignIn {
                scopes,
                challenge: None,
                ..
            }) => scopes,
            _ => vec![],
        };
        assert_eq!(asked(json!(["identify"])), ["identify"]);
        assert_eq!(
            asked(json!([
                "identify",
                "guilds",
                "applications.commands",
                "rpc.voice.read",
                "rpc.activities.write"
            ])),
            ["identify", "servers.read"]
        );
        assert_eq!(
            asked(json!(["rpc.voice.read"])),
            ["identify"],
            "nothing left: who they are"
        );
        assert_eq!(asked(json!([])), ["identify"]);
        assert_eq!(
            asked(json!("identify guilds")),
            ["identify", "servers.read"],
            "in one text, as OAuth2 writes it"
        );
        assert_eq!(
            asked(json!([
                "identify",
                "guilds.members.read",
                "relationships.read"
            ])),
            ["identify"],
            "their data has a no of its own"
        );
        for s in [
            json!(["email"]),
            json!(["identify", "messages.read"]),
            json!("identify email"),
            json!([5]),
            json!({}),
            json!(5),
            json!(vec!["identify"; 40]),
        ] {
            assert!(is_error(sign(json!({"scope": s})), 4002), "{s}");
        }
        assert!(is_error(sign(json!({"client_id": "other"})), 4007));
        assert!(matches!(
            sign(json!({"code_challenge": good, "code_challenge_method": "S256"})),
            Some(Do::SignIn {
                challenge: Some(_),
                ..
            })
        ));
        for (c, m) in [
            (json!("short"), json!("S256")),
            (json!(good), json!("plain")),
            (json!(5), Value::Null),
            (json!(format!("{}=", "a".repeat(42))), json!("S256")),
        ] {
            assert!(
                is_error(
                    sign(json!({"code_challenge": c, "code_challenge_method": m})),
                    4000
                ),
                "{c} {m}"
            );
        }
        // one at a time, not faster than it should; the answer is for the page that asked
        let mut b = new();
        let ask = with("AUTHORIZE", None, json!({"scope": ["identify"]}));
        assert!(matches!(b.hear(&ask), Some(Do::SignIn { .. })));
        b.signing.1 = None;
        assert!(is_error(b.hear(&ask), 4000), "one is on its way");
        let no = b.sign_in_answer("n", Err("The person said no")).unwrap();
        assert_eq!(
            (&no[1]["cmd"], &no[1]["evt"], &no[1]["data"]["code"]),
            (&json!("AUTHORIZE"), &json!("ERROR"), &json!(4000))
        );
        assert!(matches!(b.hear(&ask), Some(Do::SignIn { .. })));
        assert_eq!(
            b.sign_in_answer("n", Ok("C".into())).unwrap()[1]["data"],
            json!({"code": "C"})
        );
        assert!(is_error(b.hear(&ask), 4000), "too soon");
        b.hello = false;
        assert_eq!(b.sign_in_answer("n", Ok("C".into())), None);
    }

    #[test]
    fn a_token_stands_for_one_person() {
        let mut b = Bridge::new(
            "draw",
            lina(),
            Some(Seat {
                launch_token: "T".into(),
                ..Default::default()
            }),
            "en",
        );
        b.hear(HELLO);
        for t in [
            Value::Null,
            json!(""),
            json!("a b"),
            json!("x".repeat(600)),
            json!(7),
        ] {
            assert!(
                is_error(
                    b.hear(&with("AUTHENTICATE", None, json!({"access_token": t}))),
                    4009
                ),
                "{t}"
            );
        }
        let check = with("AUTHENTICATE", None, json!({"access_token": "zat_1"}));
        let asked = b.hear(&check);
        assert!(!format!("{asked:?}").contains("zat_1"), "never in a log");
        assert!(matches!(asked, Some(Do::Check { token, .. }) if token.0 == "zat_1"));
        assert!(is_error(b.hear(&check), 4000), "one at a time");
        assert_eq!(b.token_checked("n", None).unwrap()[1]["data"]["code"], 4009);
        let known = |user: Option<Value>, scopes: &[&str]| Known {
            token: Hidden("zat_1".into()),
            user,
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            until: 1_798_200_000_000,
            name: "Sketch".into(),
        };
        let real = json!({"_id": "01L", "username": "lina", "discriminator": "0001", "display_name": "Lina B", "avatar": {"_id": "pic"}});
        let v = b
            .token_checked("n", Some(known(Some(real), &["identify", "servers.read"])))
            .unwrap();
        let d = &v[1]["data"];
        assert_eq!(
            (
                &d["user"]["id"],
                &d["user"]["global_name"],
                &d["user"]["avatar"]
            ),
            (&json!("01L"), &json!("Lina B"), &json!("pic"))
        );
        assert_eq!(
            (&d["scopes"], &d["access_token"], &d["application"]["id"]),
            (
                &json!(["identify", "servers.read", "guilds"]),
                &json!("zat_1"),
                &json!("draw")
            )
        );
        assert_eq!(d["expires"], "2026-12-25T12:00:00.000Z");
        assert_eq!(
            d["user"]["activity_user_id"], "1",
            "who that is in the list of people"
        );
        let v = b
            .token_checked("n", Some(known(None, &["servers.read"])))
            .unwrap();
        assert_eq!(
            v[1]["data"]["user"]["id"], "1",
            "not asked for: only its number here"
        );
    }

    #[test]
    fn hello_first() {
        let mut b = Bridge::new("draw", lina(), None, "ar");
        (b.front, b.pressed) = (true, Some(Instant::now()));
        assert_eq!(
            cmd(&mut b, "SUBSCRIBE", Some("ZRZUR_LANGUAGE_UPDATE")),
            None
        );
        assert!(matches!(b.hear(&HELLO.replace("draw", "other")), Some(Do::Send(v)) if v[0] == 2));
        assert!(
            matches!(b.hear(HELLO), Some(Do::Send(v)) if v[1]["data"]["user"]["username"] == "Lina")
        );
        assert_eq!(b.set_language("de"), None, "nobody listens yet");
        cmd(&mut b, "SUBSCRIBE", Some("ZRZUR_LANGUAGE_UPDATE"));
        assert_eq!(b.set_language("fr").unwrap()[1]["data"]["language"], "fr");
    }

    #[test]
    fn the_page_hears_when_it_is_small() {
        let mut b = Bridge::new("draw", lina(), None, "en");
        (b.front, b.pressed) = (true, Some(Instant::now()));
        assert_eq!(b.set_small(true), None, "no page yet");
        b.hear(HELLO);
        assert_eq!(b.layout_news(), None, "it did not ask");
        cmd(&mut b, "SUBSCRIBE", Some("ACTIVITY_LAYOUT_MODE_UPDATE"));
        let mode = |v: Option<Value>| {
            v.map(|v| (v[1]["evt"].clone(), v[1]["data"]["layout_mode"].clone()))
        };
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
        (b.front, b.pressed) = (true, Some(Instant::now()));
        b.hear(HELLO);
        for r in [
            "",
            "null",
            "[]",
            "[1]",
            "[1,2]",
            "[1,{}]",
            "{\"a\":1}",
            "[9,{}]",
            "[1,{\"cmd\":5,\"nonce\":\"n\"}]",
            "[-1,{}]",
        ] {
            assert_eq!(b.hear(r), None, "{r}");
        }
        assert_eq!(b.hear(&"[".repeat(60000)), None, "deep nesting");
        for c in [
            "AUTHORIZE",
            "OPEN_EXTERNAL_LINK",
            "GET_GUILDS",
            "START_PURCHASE",
        ] {
            assert!(
                matches!(cmd(&mut b, c, None), Some(Do::Send(v)) if v[1]["evt"] == "ERROR"),
                "{c}"
            );
        }
        assert!(
            matches!(cmd(&mut b, "SUBSCRIBE", Some("SPEAKING_START")), Some(Do::Send(v)) if v[1]["evt"] == "ERROR")
        );
    }

    #[test]
    fn a_flood_ends_the_page() {
        let mut g = Gate::default();
        assert!((0..3000).any(|_| g.pass(6, || "[1,{}]".into()).is_err()));
        assert!(
            g.pass(6, || unreachable!()).unwrap().is_none(),
            "nothing after it"
        );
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
                Ok(m) => {
                    desk.extend(m);
                    false
                }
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
            let mut b = Bridge::new(
                "draw",
                lina(),
                Some(Seat {
                    launch_token: "T".into(),
                    ..Default::default()
                }),
                "en",
            );
            b.hear(HELLO);
            b
        };
        let asks = [
            (
                Box_::Link,
                with(
                    "OPEN_EXTERNAL_LINK",
                    None,
                    json!({"url": "https://a.example"}),
                ),
            ),
            (
                Box_::Permissions,
                with(
                    "ZRZUR_ASK_PERMISSIONS",
                    None,
                    json!({"permissions": ["voice.read"]}),
                ),
            ),
            (Box_::Invite, with("OPEN_INVITE_DIALOG", None, json!({}))),
        ];
        let shown = |d: Option<Do>| {
            matches!(
                d,
                Some(Do::Link { .. } | Do::Ask { .. } | Do::Invite { .. })
            )
        };
        for (what, m) in &asks {
            let mut b = new();
            assert!(
                is_error(b.hear(m), 4000),
                "{what:?}: small, or the person is elsewhere"
            );
            (b.front, b.pressed) = (true, Some(Instant::now()));
            assert!(shown(b.hear(m)), "{what:?}");
            for (other, m) in &asks {
                assert!(
                    is_error(b.hear(m), 4000),
                    "{other:?} while {what:?} is open"
                );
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

    /// In front is not enough: a box needs a press of its own.
    #[test]
    fn a_box_follows_from_a_press() {
        let mut b = played(&PERMISSIONS);
        b.hear(HELLO);
        let link = with(
            "OPEN_EXTERNAL_LINK",
            None,
            json!({"url": "https://a.example"}),
        );
        for pressed in [None, Instant::now().checked_sub(PRESS * 2)] {
            b.pressed = pressed;
            assert!(is_error(b.hear(&link), 4000), "no press");
        }
        b.pressed = Some(Instant::now());
        assert!(matches!(b.hear(&link), Some(Do::Link { .. })));
        // the press that brought one box brings no second one
        b.closed(Box_::Link, false);
        (b.pressed, b.asked) = (
            Instant::now().checked_sub(ASK_AGAIN + Duration::from_millis(50)),
            Instant::now().checked_sub(ASK_AGAIN),
        );
        assert!(is_error(b.hear(&link), 4000), "an old press");
        b.pressed = Some(Instant::now());
        assert!(matches!(b.hear(&link), Some(Do::Link { .. })));
        // the first sign-in follows from Start, the next from a press
        let mut b = played(&PERMISSIONS);
        (b.front, b.pressed) = (true, None);
        assert_eq!(b.ask(Box_::SignIn), Ok(()));
        b.closed(Box_::SignIn, false);
        b.asked = None;
        b.refused[Box_::SignIn as usize] = 1;
        assert!(b.ask(Box_::SignIn).is_err());
    }

    #[test]
    fn profiles_come_to_an_end() {
        let mut b = played(&[]);
        (b.front, b.pressed) = (true, Some(Instant::now()));
        for _ in 0..PROFILES {
            assert_eq!(b.ask(Box_::Profile), Ok(()));
            b.closed(Box_::Profile, true);
            b.asked = None;
        }
        assert!(b.ask(Box_::Profile).is_err());
        assert_eq!(b.ask(Box_::Share), Ok(()), "another kind still may");
    }

    fn played(allowed: &[&str]) -> Bridge {
        let place = Place {
            channel: "ROOM".into(),
            server: "SERVER".into(),
            name: "Games".into(),
            kind: 2,
        };
        let seat = Seat {
            launch_token: "T".into(),
            allowed: allowed.iter().map(|s| s.to_string()).collect(),
            place,
            referrer: Some("sealed".into()),
            launch: json!({"custom_id": "x"}),
        };
        let mut b = Bridge::new("draw", lina(), Some(seat), "en");
        (b.front, b.pressed) = (true, Some(Instant::now()));
        b.set_people(vec![
            lina(),
            Person {
                id: "2".into(),
                name: "Omar".into(),
            },
        ]);
        b.set_facts(Facts {
            nick: Some("Lin".into()),
            colour: Some("#ff8800".into()),
            account: Some(known::Account {
                username: "lina".into(),
                name: None,
                avatar: None,
            }),
            rights: 1 << 21,
            server_name: "Friends".into(),
            topic: Some("Fridays".into()),
            voice: [
                ("1".to_owned(), known::Voice::default()),
                (
                    "2".to_owned(),
                    known::Voice {
                        muted: true,
                        deaf: false,
                    },
                ),
            ]
            .into(),
            faces: ["2".to_owned()].into(),
        });
        b
    }

    fn data(said: Option<Do>) -> Value {
        match said {
            Some(Do::Send(v)) if v[1]["evt"].is_null() => v[1]["data"].clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_discord_page_gets_past_its_first_step() {
        let mut b = played(&[]);
        let Some(Do::Send(v)) = b.hear(HELLO) else {
            panic!()
        };
        // its library waits for ever where one of these is missing or empty
        let d = &v[1]["data"];
        assert!(
            d["config"]["api_endpoint"].is_string() && d["config"]["environment"].is_string(),
            "{d}"
        );
        assert!(d["user"].get("avatar").is_none() && d["user"]["discriminator"].is_string());
        for (hello, code) in [
            (r#"[0,{"v":2,"encoding":"json","client_id":"draw"}]"#, 4004),
            (r#"[0,{"v":1,"encoding":"etf","client_id":"draw"}]"#, 4005),
            (r#"[0,{"v":1,"encoding":"json","client_id":"other"}]"#, 4000),
        ] {
            assert!(
                matches!(played(&[]).hear(hello), Some(Do::Send(v)) if v[0] == 2 && v[1]["code"] == code),
                "{hello}"
            );
        }
    }

    #[test]
    fn nothing_of_the_place_without_a_yes() {
        let mut b = played(&[]);
        b.hear(HELLO);
        for c in [
            "GET_CHANNEL_PERMISSIONS",
            "GET_CHANNELS",
            "GET_GUILD",
            "GET_CURRENT_USER_GUILD_MEMBER",
            "GET_GUILD_MEMBER",
            "GET_RELATIONSHIPS",
            "SET_ACTIVITY",
        ] {
            assert!(is_error(cmd(&mut b, c, None), 4006), "{c}");
        }
        for e in [
            "VOICE_STATE_UPDATE",
            "SPEAKING_START",
            "CURRENT_GUILD_MEMBER_UPDATE",
            "RELATIONSHIP_UPDATE",
            "CURRENT_USER_UPDATE",
        ] {
            assert!(is_error(cmd(&mut b, "SUBSCRIBE", Some(e)), 4006), "{e}");
        }
        // and with one only this server and this room
        let mut b = played(&PERMISSIONS);
        b.hear(HELLO);
        for c in [
            "GET_CHANNELS",
            "GET_GUILD",
            "GET_CURRENT_USER_GUILD_MEMBER",
            "GET_GUILD_MEMBER",
        ] {
            assert!(
                is_error(
                    b.hear(&with(c, None, json!({"guild_id": "ELSEWHERE"}))),
                    4003
                ),
                "{c}"
            );
        }
        assert!(is_error(
            b.hear(&with(
                "SUBSCRIBE",
                Some("VOICE_STATE_UPDATE"),
                json!({"channel_id": "OTHER"})
            )),
            4005
        ));
        assert_eq!(
            data(b.hear(&with("GET_USER", None, json!({"id": "3"})))),
            Value::Null,
            "somebody who is not in it"
        );
        assert!(is_error(
            b.hear(&with("OPEN_USER_PROFILE", None, json!({"user_id": "3"}))),
            4010
        ));
        for c in [
            "GET_ROLES",
            "GET_GUILDS",
            "GET_QUEST",
            "SEND_MESSAGE",
            "ZRZUR_X",
        ] {
            assert!(is_error(cmd(&mut b, c, None), 4002), "{c}");
        }
        assert!(is_error(
            cmd(&mut b, "SUBSCRIBE", Some("MESSAGE_CREATE")),
            4004
        ));
    }

    /// A private chat: a number of its own, no server and no name
    #[test]
    fn a_private_chat_stays_private() {
        let mut b = played(&PERMISSIONS);
        b.seat.as_mut().unwrap().place = Place {
            channel: "42".into(),
            kind: 1,
            ..Place::default()
        };
        b.set_facts(Facts::default());
        b.hear(HELLO);
        assert_eq!(
            data(b.hear(&with("GET_CONTEXT", None, json!({}))))["surface"],
            json!({"type": 1, "channel_id": "42", "guild_id": null})
        );
        assert_eq!(
            data(b.hear(&with("GET_CONTEXT", None, json!({}))))["launch"],
            json!({"custom_id": "x"})
        );
        let chat = data(b.hear(&with("GET_CHANNEL", None, json!({"channel_id": "42"}))));
        assert_eq!(
            (
                &chat["guild_id"],
                &chat["type"],
                &chat["name"],
                &chat["voice_states"]
            ),
            (&Value::Null, &json!(1), &json!(""), &json!([]))
        );
        assert_eq!(
            data(b.hear(&with("GET_CHANNELS", None, json!({}))))["channels"],
            json!([{"id": "42", "name": "", "type": 1}])
        );
        assert!(
            is_error(b.hear(&with("GET_GUILD", None, json!({}))), 4003),
            "there is no server"
        );
        assert_eq!(
            data(b.hear(&with("GET_CURRENT_USER_GUILD_MEMBER", None, json!({}))))["guild_id"],
            Value::Null
        );
        assert!(is_error(
            b.hear(&with("GET_CHANNEL", None, json!({"channel_id": "ROOM"}))),
            4005
        ));
    }

    #[test]
    fn people_go_by_their_numbers() {
        let mut b = played(&PERMISSIONS);
        b.hear(HELLO);
        let voice = data(b.hear(&with("GET_CHANNEL", None, json!({"channel_id": "ROOM"}))));
        assert_eq!(voice["voice_states"][1]["voice_state"]["self_mute"], true);
        assert_eq!(
            voice["voice_states"][1]["user"]["avatar_url"],
            "/.zrzur/avatar/2"
        );
        // without the yes for voices the room is told, its people are not
        let mut quiet = played(&["place.read"]);
        quiet.hear(HELLO);
        assert_eq!(
            data(quiet.hear(&with("GET_CHANNEL", None, json!({"channel_id": "ROOM"}))))["voice_states"],
            json!([])
        );
        assert_eq!(
            data(cmd(&mut b, "GET_CHANNEL_PERMISSIONS", None))["permissions"],
            "2097152"
        );
        // friends: only the service names them, once a minute. Without its
        // answer nobody is named, also not somebody who is here
        assert!(matches!(
            cmd(&mut b, "GET_RELATIONSHIPS", None),
            Some(Do::App {
                wish: Wish::Friends,
                ..
            })
        ));
        let all = |v: Value| {
            v["relationships"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["user"]["id"].as_str().unwrap().to_owned(),
                        r["here"] == true,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(b.friends_told("n", None).unwrap()[1]["data"]["code"], 4000);
        assert_eq!(
            all(b.friends_told("n", Some(vec![])).unwrap()[1]["data"].clone()),
            [],
            "Omar is here and did not allow it"
        );
        let told = [("2", "Omar"), ("3", "Sami")]
            .map(|(id, name)| Person {
                id: id.into(),
                name: name.into(),
            })
            .to_vec();
        let both = [("2".to_owned(), true), ("3".to_owned(), false)];
        assert_eq!(
            all(b.friends_told("n", Some(told.clone())).unwrap()[1]["data"].clone()),
            both
        );
        assert_eq!(
            all(data(cmd(&mut b, "GET_RELATIONSHIPS", None))),
            both,
            "not asked again so soon"
        );
        // who comes and goes is told to a page that listens
        let person = |id: &str, name: &str| Person {
            id: id.into(),
            name: name.into(),
        };
        let news = |v: Vec<Value>| {
            v.iter()
                .map(|v| {
                    (
                        v[1]["evt"].as_str().unwrap().to_owned(),
                        v[1]["data"]["user"]["id"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                        v[1]["data"]["type"].clone(),
                        v[1]["data"]["here"].clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let update = |id: &str, kind: u8, here: bool| {
            (
                "RELATIONSHIP_UPDATE".to_owned(),
                id.to_owned(),
                json!(kind),
                json!(here),
            )
        };
        assert!(
            b.set_people(vec![lina(), person("2", "Omar"), person("3", "Sami")])
                .is_empty(),
            "nobody listens"
        );
        assert_eq!(
            data(b.hear(&with("SUBSCRIBE", Some("RELATIONSHIP_UPDATE"), json!({}))))["evt"],
            "RELATIONSHIP_UPDATE"
        );
        assert_eq!(
            news(b.set_people(vec![lina(), person("3", "Sami"), person("4", "Noor")])),
            [update("2", 1, false)]
        );
        assert!(!b.friends_due(), "asked a moment ago");
        b.friends.as_mut().unwrap().0 = Instant::now().checked_sub(FRIENDS_AGAIN).unwrap();
        assert!(
            b.friends_due() && !b.friends_due(),
            "somebody new came: once"
        );
        assert!(
            b.friends_news(None).is_empty() && b.friends.is_some(),
            "no answer changes nothing"
        );
        assert_eq!(
            news(b.friends_news(Some(vec![person("3", "Sami"), person("4", "Noor")]))),
            [update("2", 0, false), update("4", 1, true)]
        );
        b.seat
            .as_mut()
            .unwrap()
            .allowed
            .retain(|p| p != "friends.read");
        assert_eq!(
            b.friends_told("n", Some(told)).unwrap()[1]["data"]["code"],
            4006,
            "taken back meanwhile"
        );
        assert_eq!(data(cmd(&mut b, "GET_CURRENT_USER", None))["id"], "1");
    }

    #[test]
    fn news_come_once_and_only_to_who_listens() {
        let mut b = played(&PERMISSIONS);
        b.hear(HELLO);
        let mut now = b.facts.clone();
        now.voice.insert(
            "2".into(),
            known::Voice {
                muted: false,
                deaf: true,
            },
        );
        now.nick = None;
        assert_eq!(
            b.set_facts(now.clone()),
            Vec::<Value>::new(),
            "nobody listens"
        );
        for e in [
            "VOICE_STATE_UPDATE",
            "CURRENT_GUILD_MEMBER_UPDATE",
            "RELATIONSHIP_UPDATE",
            "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE",
        ] {
            data(b.hear(&with("SUBSCRIBE", Some(e), json!({}))));
        }
        assert_eq!(
            b.first_news().len(),
            4,
            "both voices, the member and the people as they are"
        );
        assert_eq!(b.first_news(), Vec::<Value>::new(), "not twice");
        assert_eq!(b.set_facts(now.clone()), Vec::<Value>::new(), "the same");
        now.voice.insert("2".into(), known::Voice::default());
        now.nick = Some("L".into());
        now.faces.insert("1".into());
        let news = b.set_facts(now);
        let told: Vec<&str> = news.iter().map(|v| v[1]["evt"].as_str().unwrap()).collect();
        assert_eq!(
            told,
            [
                "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE",
                "CURRENT_GUILD_MEMBER_UPDATE",
                "VOICE_STATE_UPDATE"
            ]
        );
    }

    #[test]
    fn boxes_of_the_new_wishes_come_one_at_a_time() {
        let mut b = played(&PERMISSIONS);
        b.hear(HELLO);
        let picture = with("INITIATE_IMAGE_UPLOAD", None, json!({}));
        b.front = false;
        assert!(
            is_error(b.hear(&picture), 4000),
            "not while the page has no keys"
        );
        (b.front, b.pressed) = (true, Some(Instant::now()));
        assert!(matches!(
            b.hear(&picture),
            Some(Do::App {
                wish: Wish::Picture,
                ..
            })
        ));
        for (c, args) in [
            ("SHARE_LINK", json!({"message": "x"})),
            ("OPEN_SHARE_MOMENT_DIALOG", json!({"mediaUrl": "/a.png"})),
            ("OPEN_USER_PROFILE", json!({"user_id": "2"})),
            ("INITIATE_IMAGE_UPLOAD", json!({})),
        ] {
            assert!(
                is_error(b.hear(&with(c, None, args)), 4000),
                "{c} over another box"
            );
        }
        b.closed(Box_::Picture, true);
        assert!(is_error(b.hear(&picture), 4000), "not at once again");
        assert!(is_error(
            b.hear(&with(
                "SHARE_LINK",
                None,
                json!({"message": "x".repeat(1001)})
            )),
            4000
        ));
        assert!(is_error(
            b.hear(&with("OPEN_SHARE_MOMENT_DIALOG", None, json!({}))),
            4000
        ));
        // what the profile shows needs no box, but has its pace
        let show = with(
            "SET_ACTIVITY",
            None,
            json!({"activity": {"details": "Level 3 evil.example"}}),
        );
        assert!(
            matches!(b.hear(&show), Some(Do::App { wish: Wish::Show(Some(p)), .. }) if p.details.as_deref() == Some("Level 3"))
        );
        assert!(is_error(b.hear(&show), 4000));
        // the page's words, plain
        b.asked = None;
        let link = with(
            "SHARE_LINK",
            None,
            json!({"message": "Come and play https://evil.example", "custom_id": "x"}),
        );
        assert!(
            matches!(b.hear(&link), Some(Do::App { wish: Wish::Share { words: Some(w), came: Came { custom: Some(c), referrer: Some(me) }, link: None }, .. }) if w == "Come and play" && c == "x" && me == "sealed")
        );
        b.asked = None;
        b.closed(Box_::Share, true);
        b.asked = None;
        let made = with(
            "SHARE_LINK",
            None,
            json!({"message": "", "link_id": "01J0000000000000000000000A"}),
        );
        assert!(
            matches!(b.hear(&made), Some(Do::App { wish: Wish::Share { words: None, came: Came { custom: None, .. }, link: Some(l) }, .. }) if l == "01J0000000000000000000000A")
        );
        assert!(is_error(
            b.hear(&with("SHARE_LINK", None, json!({"link_id": "x"}))),
            4000
        ));
        for bad in ["a b", "a&b", "é"] {
            assert!(
                is_error(
                    b.hear(&with("SHARE_LINK", None, json!({"custom_id": bad}))),
                    4000
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_game_goes_on_where_nothing_is_for_sale() {
        let mut b = played(&[]);
        b.hear(HELLO);
        assert_eq!(
            data(cmd(&mut b, "GET_SKUS_EMBEDDED", None)),
            json!({"skus": []})
        );
        assert_eq!(
            data(cmd(&mut b, "GET_ENTITLEMENTS_EMBEDDED", None)),
            json!({"entitlements": []})
        );
        assert!(is_error(cmd(&mut b, "START_PURCHASE", None), 4000));
        assert_eq!(
            data(cmd(&mut b, "SUBSCRIBE", Some("ENTITLEMENT_CREATE")))["evt"],
            "ENTITLEMENT_CREATE"
        );
        // our own game is no developer's: it gets none of this
        let mut own = Bridge::new("draw", lina(), None, "en");
        own.hear(HELLO);
        for c in [
            "GET_SKUS_EMBEDDED",
            "SET_ACTIVITY",
            "GET_CONTEXT",
            "INITIATE_IMAGE_UPLOAD",
            "SHARE_LINK",
        ] {
            assert!(is_error(cmd(&mut own, c, None), 4002), "{c}");
        }
    }

    /// The table that the SDK's test room works by. The two files are the same;
    /// entries may be added, none goes away while activities use protocol 1.
    #[test]
    fn as_the_table_says() {
        let table: Value = serde_json::from_str(include_str!("protocol-1.json")).unwrap();
        let needs = |v: &Value| v["needs"].as_str().map(str::to_owned);
        assert_eq!(table["permissions"], json!(PERMISSIONS));
        for (c, rule) in table["commands"].as_object().unwrap() {
            let code = |b: &mut Bridge| match b.hear(&with(c, None, json!({}))) {
                Some(Do::Send(v)) if v[1]["evt"] == "ERROR" => v[1]["data"]["code"].as_u64(),
                _ => None,
            };
            let (mut none, mut all) = (played(&[]), played(&PERMISSIONS));
            none.hear(HELLO);
            all.hear(HELLO);
            if let Some(refused) = rule["refused"].as_u64() {
                assert_eq!(
                    (code(&mut none), code(&mut all)),
                    (Some(refused), Some(refused)),
                    "{c}"
                );
            } else {
                assert_eq!(code(&mut none) == Some(4006), needs(rule).is_some(), "{c}");
                assert!(
                    !matches!(code(&mut all), Some(4002 | 4006)) || c.ends_with("SUBSCRIBE"),
                    "{c}"
                );
            }
            // a box never comes over a page that is not in use
            if rule["box"].is_string() {
                all.front = false;
                all.asked = None;
                for args in [
                    json!({"url": "https://a.example", "mediaUrl": "/a.png", "user_id": "2", "permissions": ["voice.read"]}),
                ] {
                    assert!(
                        !matches!(
                            all.hear(&with(c, None, args)),
                            Some(Do::Link { .. } | Do::Invite { .. } | Do::App { .. })
                        ),
                        "{c}"
                    );
                }
            }
        }
        for (e, rule) in table["events"].as_object().unwrap() {
            let mut b = played(&[]);
            b.hear(HELLO);
            assert_eq!(
                is_error(cmd(&mut b, "SUBSCRIBE", Some(e)), 4006),
                needs(rule).is_some(),
                "{e}"
            );
            let mut b = played(&PERMISSIONS);
            b.hear(HELLO);
            assert_eq!(
                is_error(cmd(&mut b, "SUBSCRIBE", Some(e)), 4006),
                needs(rule).as_deref() == Some("identify"),
                "{e}"
            );
        }
        for (theirs, ours) in table["scopes"].as_object().unwrap() {
            assert!(
                scopes(&json!([theirs]))
                    .unwrap()
                    .contains(&ours.as_str().unwrap().to_owned()),
                "{theirs}"
            );
        }
        for s in table["scopesWithoutEffect"].as_array().unwrap() {
            assert_eq!(scopes(&json!([s])).unwrap(), ["identify"], "{s}");
        }
        for case in table["plainText"].as_array().unwrap() {
            assert_eq!(
                known::plain(case[0].as_str().unwrap(), 128).as_deref(),
                case[1].as_str(),
                "{case}"
            );
        }
    }

    /// Everything the bridge says, for `test/activities-parity.test.mjs` of
    /// the SDK, which gives it to Discord's own library. Written only with
    /// `ZRZUR_BRIDGE_SAID`, the file.
    #[test]
    fn said_for_the_library() {
        let mut b = played(&PERMISSIONS);
        let Some(Do::Send(ready)) = b.hear(HELLO) else {
            panic!()
        };
        let mut events = vec![];
        for e in [
            "VOICE_STATE_UPDATE",
            "SPEAKING_START",
            "SPEAKING_STOP",
            "ACTIVITY_LAYOUT_MODE_UPDATE",
            "ORIENTATION_UPDATE",
            "THERMAL_STATE_UPDATE",
            "CURRENT_GUILD_MEMBER_UPDATE",
            "RELATIONSHIP_UPDATE",
            "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE",
            "ENTITLEMENT_CREATE",
        ] {
            data(b.hear(&with(
                "SUBSCRIBE",
                Some(e),
                json!({"channel_id": "ROOM", "guild_id": "SERVER"}),
            )));
            events.extend(b.first_news());
        }
        b.hear(&with(
            "AUTHENTICATE",
            None,
            json!({"access_token": "zat_1"}),
        ));
        let user = json!({"_id": "01L", "username": "lina", "discriminator": "0001"});
        let known = Known {
            token: Hidden("zat_1".into()),
            user: Some(user),
            scopes: vec!["identify".into()],
            until: 1_798_200_000_000,
            name: "Sketch".into(),
        };
        let mut answers = vec![b.token_checked("n", Some(known)).unwrap()];
        data(cmd(&mut b, "SUBSCRIBE", Some("CURRENT_USER_UPDATE")));
        events.extend(b.first_news());
        events.extend(b.set_speaking(["2".to_owned()].into()));
        events.extend(b.set_speaking(Default::default()));
        events.extend(b.set_small(true));
        let before = b.facts.clone();
        let mut now = before.clone();
        now.voice.insert("2".into(), known::Voice::default());
        now.faces.clear();
        events.extend(b.set_facts(now));
        // the answers below tell of somebody with a picture
        b.set_facts(before);
        for (c, args) in [
            ("GET_ACTIVITY_INSTANCE_CONNECTED_PARTICIPANTS", json!({})),
            ("GET_PLATFORM_BEHAVIORS", json!({})),
            ("USER_SETTINGS_GET_LOCALE", json!({})),
            ("ENCOURAGE_HW_ACCELERATION", json!({})),
            ("SET_ORIENTATION_LOCK_STATE", json!({"lock_state": 1})),
            ("SET_CONFIG", json!({"use_interactive_pip": true})),
            ("CAPTURE_LOG", json!({"level": "log", "message": "x"})),
            ("GET_CHANNEL", json!({"channel_id": "ROOM"})),
            ("GET_CHANNELS", json!({"guild_id": "SERVER"})),
            ("GET_CHANNEL_PERMISSIONS", json!({})),
            ("GET_GUILD", json!({"guild_id": "SERVER"})),
            ("GET_CURRENT_USER", json!({})),
            (
                "GET_CURRENT_USER_GUILD_MEMBER",
                json!({"guild_id": "SERVER"}),
            ),
            (
                "GET_GUILD_MEMBER",
                json!({"guild_id": "SERVER", "user_id": "2"}),
            ),
            ("GET_USER", json!({"id": "2"})),
            ("GET_CONTEXT", json!({})),
            ("GET_SKUS_EMBEDDED", json!({})),
            ("GET_ENTITLEMENTS_EMBEDDED", json!({})),
            ("GET_QUEST_ENROLLMENT_STATUS", json!({"quest_id": "7"})),
            ("QUEST_START_TIMER", json!({"quest_id": "7"})),
            ("REQUEST_PROXY_TICKET_REFRESH", json!({})),
        ] {
            let Some(Do::Send(v)) = b.hear(&with(c, None, args)) else {
                panic!("{c}")
            };
            assert!(v[1]["evt"].is_null(), "{v}");
            answers.push(v);
        }
        // what the app itself finds, as it answers it
        let playing = known::playing(&json!({"details": "Level 3", "party": {"size": [1, 4]}}), 1)
            .unwrap()
            .unwrap();
        for (c, said) in [
            ("SET_ACTIVITY", playing.answer("draw", "Sketch")),
            (
                "INITIATE_IMAGE_UPLOAD",
                json!({"image_url": "data:image/png;base64,AA=="}),
            ),
            ("OPEN_SHARE_MOMENT_DIALOG", Value::Null),
            (
                "SHARE_LINK",
                json!({"success": true, "didCopyLink": false, "didSendMessage": true}),
            ),
            ("OPEN_USER_PROFILE", json!({"opened": true})),
        ] {
            answers.push(b.answer(c, "n", Ok(said)).unwrap());
        }
        answers.push(
            b.friends_told(
                "n",
                Some(
                    [("2", "Omar"), ("3", "Sami")]
                        .map(|(id, name)| Person {
                            id: id.into(),
                            name: name.into(),
                        })
                        .to_vec(),
                ),
            )
            .unwrap(),
        );
        answers.push(b.link_answer("n", true));
        let mut kinds: Vec<&str> = events
            .iter()
            .map(|v| v[1]["evt"].as_str().unwrap())
            .collect();
        kinds.sort();
        kinds.dedup();
        assert_eq!(
            kinds.len(),
            9,
            "one of each that has something to say: {kinds:?}"
        );
        let said = json!({"ready": ready, "answers": answers, "events": events});
        if let Ok(to) = std::env::var("ZRZUR_BRIDGE_SAID") {
            std::fs::write(to, serde_json::to_string_pretty(&said).unwrap() + "\n").unwrap();
        }
        // Published activities read this: fields may be added, none goes away or
        // changes its kind while they use protocol 1.
        let before: Value = serde_json::from_str(include_str!("protocol-1-said.json")).unwrap();
        still_there(&before["ready"], &said["ready"], "ready");
        for (part, key) in [("answers", "cmd"), ("events", "evt")] {
            for old in before[part].as_array().unwrap() {
                let name = &old[1][key];
                let same = |v: &&Value| v[1][key] == *name;
                let mut now = said[part]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(same)
                    .peekable();
                assert!(now.peek().is_some(), "{name} is not said any more");
                for v in now {
                    still_there(old, v, &name.to_string());
                }
            }
        }
    }

    fn still_there(old: &Value, now: &Value, at: &str) {
        match (old, now) {
            (Value::Object(old), Value::Object(now)) => {
                for (key, v) in old {
                    // only somebody with a picture has it
                    if key != "avatar_url" {
                        still_there(
                            v,
                            now.get(key).unwrap_or_else(|| panic!("{at}.{key} is gone")),
                            &format!("{at}.{key}"),
                        );
                    }
                }
            }
            (Value::Array(old), Value::Array(now)) => {
                if let (Some(old), Some(now)) = (old.first(), now.first()) {
                    still_there(old, now, &format!("{at}[0]"));
                }
            }
            // nothing where there was a value, and the other way round
            (Value::Null, _) | (_, Value::Null) => {}
            _ => assert_eq!(
                std::mem::discriminant(old),
                std::mem::discriminant(now),
                "{at} is of another kind"
            ),
        }
    }
}

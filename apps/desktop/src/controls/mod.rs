//! The call, steered from outside the window: a Stream Deck or another
//! controller (`server.rs`, off until switched on in Settings › Keyboard
//! shortcuts), the buttons under the taskbar preview and Windows' own call
//! mute (`thumb.rs`, `system_call.rs`), and the Touch Bar and the menu bar of
//! a Mac (`mac.rs`). They all read one state and do things in one place, so
//! none of them can say something the call does not.
//!
//! What a controller may know and do is in docs/CALL-CONTROL.md.

pub mod ask;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(any(windows, target_os = "macos"))]
mod picture;
pub mod server;
pub mod settings;
#[cfg(windows)]
mod system_call;
#[cfg(windows)]
mod thumb;

use futures::StreamExt as _;
use gpui::{AnyWindowHandle, App, AppContext as _, Context, Entity, Global};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

/// The call as a controller shows it: never who or where
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub signed_in: bool,
    pub in_call: bool,
    pub muted: bool,
    pub deafened: bool,
    pub camera: bool,
    pub sharing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Mute,
    Deafen,
    Camera,
    Share,
    Leave,
    Show,
}

impl Action {
    pub fn parse(name: &str) -> Option<Action> {
        Some(match name {
            "mute" => Action::Mute,
            "deafen" => Action::Deafen,
            "camera" => Action::Camera,
            "share" => Action::Share,
            "leave" => Action::Leave,
            "show" => Action::Show,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Action::Mute => "mute",
            Action::Deafen => "deafen",
            Action::Camera => "camera",
            Action::Share => "share",
            Action::Leave => "leave",
            Action::Show => "show",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum To {
    On,
    Off,
    #[default]
    Toggle,
}

impl To {
    /// Is there something to change, when it is `now`?
    fn changes(self, now: bool) -> bool {
        match self {
            To::On => !now,
            To::Off => now,
            To::Toggle => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NotInCall,
    NotSignedIn,
    TooFast,
    Unknown,
}

impl Why {
    pub fn name(self) -> &'static str {
        match self {
            Why::NotInCall => "notInCall",
            Why::NotSignedIn => "notSignedIn",
            Why::TooFast => "tooFast",
            Why::Unknown => "unknown",
        }
    }
}

/// May it be done now?
fn check(now: Now, action: Action) -> Result<(), Why> {
    if action == Action::Show {
        return Ok(());
    }
    if !now.signed_in {
        return Err(Why::NotSignedIn);
    }
    if matches!(action, Action::Camera | Action::Share | Action::Leave) && !now.in_call {
        return Err(Why::NotInCall);
    }
    Ok(())
}

/// A controller the person allowed; of its token only the hash is kept
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    pub name: String,
    pub hash: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub on: bool,
    pub allowed: Vec<Allowed>,
}

/// Controllers kept; a new one beyond that takes the oldest one's place
const MOST_ALLOWED: usize = 8;
/// After so many "Not now" nobody is asked again until the switch is used
/// or the app starts again
const MOST_NOES: u8 = 3;

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("controllers.json")
}

impl Saved {
    fn load() -> Saved {
        std::fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        // a test run in the person's data folder changes only itself
        if crate::state::keep_place() {
            return;
        }
        if let Ok(text) = serde_json::to_string_pretty(self)
            && let Err(e) = std::fs::write(file(), text)
        {
            log::warn!("controllers not saved: {e}");
        }
    }

    fn knows(&self, hash: &str) -> bool {
        self.allowed.iter().any(|a| a.hash == hash)
    }

    /// The hash of the permission a controller names
    fn named(&self, id: &str) -> Option<&str> {
        self.allowed
            .iter()
            .map(|a| a.hash.as_str())
            .find(|h| server::id_of(h) == id)
    }

    fn allow(&mut self, name: String, token: &str) {
        self.allowed.push(Allowed {
            name,
            hash: server::hash(token),
        });
        if self.allowed.len() > MOST_ALLOWED {
            self.allowed.remove(0);
        }
    }
}

pub struct Controls {
    state: Entity<AppState>,
    window: AnyWindowHandle,
    pub saved: Saved,
    server: Option<server::Server>,
    /// The switch is on, but no port was left
    pub no_port: bool,
    last: Now,
    noes: u8,
    /// The connection the person is asked about, and its name
    asking: Option<(u64, String)>,
    /// The connection that holds the microphone open (push to talk)
    held: Option<u64>,
    _events: Option<gpui::Task<()>>,
}

struct Held(Entity<Controls>);
impl Global for Held {}

pub fn get(cx: &App) -> Option<Entity<Controls>> {
    cx.try_global::<Held>().map(|h| h.0.clone())
}

/// After the main window opened
pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    let controls = cx.new(|cx| {
        cx.observe(&state, |this: &mut Controls, _, cx| this.look(cx))
            .detach();
        Controls {
            state: state.clone(),
            window,
            saved: Saved::load(),
            server: None,
            no_port: false,
            last: Now::default(),
            noes: 0,
            asking: None,
            held: None,
            _events: None,
        }
    });
    cx.set_global(Held(controls.clone()));
    if let Some(voice) = crate::voice::get(cx) {
        voice_made(&voice, cx);
    }
    #[cfg(windows)]
    {
        let hwnd = window
            .update(cx, |_, w, _| crate::overlay::win::hwnd_of(w))
            .unwrap_or(0);
        thumb::start(hwnd, listen(&controls, cx));
        system_call::start(listen(&controls, cx));
    }
    #[cfg(target_os = "macos")]
    mac::start(listen(&controls, cx));
    controls.update(cx, |c, cx| {
        c.listen_now(cx);
        c.look(cx);
    });
}

/// The voice state is made on first use: from then on its changes are heard
pub fn voice_made(voice: &Entity<crate::voice::VoiceState>, cx: &mut App) {
    let Some(controls) = get(cx) else { return };
    controls.update(cx, |_, cx| {
        cx.observe(voice, |this, _, cx| this.look(cx)).detach()
    });
}

/// Presses of the system's own buttons, from whatever thread they come on
#[cfg(any(windows, target_os = "macos"))]
pub type Presses = futures::channel::mpsc::UnboundedSender<(Action, To)>;

#[cfg(any(windows, target_os = "macos"))]
fn listen(controls: &Entity<Controls>, cx: &mut App) -> Presses {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<(Action, To)>();
    let controls = controls.downgrade();
    cx.spawn(async move |cx| {
        while let Some((action, to)) = rx.next().await {
            if controls
                .update(cx, |c, cx| c.later(action, to, cx))
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
    tx
}

/// The call as it is
pub fn now(state: &Entity<AppState>, cx: &App) -> Now {
    let signed_in = state.read(cx).store.me().is_some();
    let Some(voice) = crate::voice::get(cx) else {
        return Now {
            signed_in,
            ..Now::default()
        };
    };
    let v = voice.read(cx);
    Now {
        signed_in,
        in_call: v.channel.is_some(),
        // deafened is muted too: what the call's own button shows
        muted: v.muted() || v.deafened(),
        deafened: v.deafened(),
        camera: v.camera_on(),
        sharing: v.sharing(),
    }
}

/// Do it, exactly as the call's own buttons would
fn act(
    state: &Entity<AppState>,
    window: AnyWindowHandle,
    action: Action,
    to: To,
    cx: &mut App,
) -> Result<(), Why> {
    let now = now(state, cx);
    check(now, action)?;
    match action {
        Action::Mute if to.changes(now.muted) => crate::voice::toggle_mute(state, cx),
        Action::Deafen if to.changes(now.deafened) => crate::voice::toggle_deafen(state, cx),
        Action::Camera if to.changes(now.camera) => crate::voice::toggle_camera(cx),
        Action::Share if to.changes(now.sharing) => {
            if now.sharing {
                crate::voice::stop_share(cx);
            } else {
                // always with the choice, also when "Ask every time" is off:
                // a key pressed by mistake shows nobody your screen
                crate::desktop::tray::show(window, cx);
                let state = state.clone();
                let _ = window.update(cx, |_, window, cx| {
                    crate::ui::voice::screen::open(&state, window, cx);
                });
            }
        }
        Action::Leave => crate::voice::leave(cx),
        Action::Show => crate::desktop::tray::show(window, cx),
        _ => {}
    }
    Ok(())
}

impl Controls {
    /// Tell everybody when something changed
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = now(&self.state, cx);
        if now == self.last {
            return;
        }
        self.last = now;
        self.tell(now);
    }

    /// All of Zrzur was hidden from viewers, or shown again
    pub fn again(&self) {
        self.tell(self.last);
    }

    fn tell(&self, now: Now) {
        if let Some(server) = &self.server {
            server.tell(now);
        }
        #[cfg(windows)]
        {
            // all of Zrzur hidden from viewers: the preview is in their picture
            thumb::show(if crate::ui::hide_all::on() {
                Now::default()
            } else {
                now
            });
            system_call::show(now);
        }
        #[cfg(target_os = "macos")]
        mac::show(now);
    }

    /// After this turn: the window may be in the middle of its own update
    #[cfg(any(windows, target_os = "macos"))]
    fn later(&mut self, action: Action, to: To, cx: &mut Context<Self>) {
        let (state, window) = (self.state.clone(), self.window);
        cx.defer(move |cx| {
            if let Err(why) = act(&state, window, action, to, cx) {
                log::info!("controls: {} not done: {}", action.name(), why.name());
            }
        });
    }

    pub fn set_on(&mut self, on: bool, cx: &mut Context<Self>) {
        self.saved.on = on;
        self.noes = 0;
        self.saved.save();
        self.listen_now(cx);
        cx.notify();
    }

    /// Forget a controller: it is cut off at once and has to ask again
    pub fn forget(&mut self, hash: &str, cx: &mut Context<Self>) {
        self.saved.allowed.retain(|a| a.hash != hash);
        self.saved.save();
        if let Some(server) = &self.server {
            server.drop_token(hash);
        }
        cx.notify();
    }

    fn listen_now(&mut self, cx: &mut Context<Self>) {
        self.server = None;
        self._events = None;
        self.no_port = false;
        self.answer_no(cx);
        if !self.saved.on {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        self.server = server::Server::start(tx);
        self.no_port = self.server.is_none();
        self._events = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this
                    .update(cx, |this, cx| this.on_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn on_event(&mut self, event: server::Event, cx: &mut Context<Self>) {
        use server::Event;
        match event {
            Event::Hello { conn, name, known } => {
                let known =
                    known.and_then(|(id, nonce)| Some((self.saved.named(&id)?.to_owned(), nonce)));
                if let Some((hash, nonce)) = known {
                    if let Some(server) = &self.server {
                        server.prove(conn, &hash, &nonce);
                    }
                } else if self.asking.is_some() || self.noes >= MOST_NOES {
                    // one question at a time, and not again and again
                    self.refuse(conn);
                } else {
                    self.ask(conn, name, cx);
                }
            }
            Event::Proven { conn, hash } => {
                // taken back in the meantime: gone
                if !self.saved.knows(&hash) {
                    self.refuse(conn);
                } else if let Some(server) = &self.server {
                    server.ready(conn, &hash, None, self.last);
                }
            }
            Event::Do {
                conn,
                action,
                to,
                hold,
            } => {
                if action == Action::Mute {
                    self.held = (hold && to == To::Off).then_some(conn);
                }
                let (state, window, this) = (self.state.clone(), self.window, cx.entity());
                cx.defer(move |cx| {
                    let done = act(&state, window, action, to, cx);
                    this.update(cx, |this, cx| {
                        if let Some(server) = &this.server {
                            server.answer(conn, action, done);
                        }
                        this.look(cx);
                    });
                });
            }
            Event::Closed { conn } => {
                if self.asking.as_ref().is_some_and(|(c, _)| *c == conn) {
                    self.answer_no(cx);
                }
                // the key was down when the controller went: nobody would let go
                if self.held == Some(conn) {
                    self.held = None;
                    let (state, window) = (self.state.clone(), self.window);
                    cx.defer(move |cx| {
                        let _ = act(&state, window, Action::Mute, To::On, cx);
                    });
                }
            }
        }
    }

    fn refuse(&self, conn: u64) {
        if let Some(server) = &self.server {
            server.refuse(conn);
        }
    }

    fn ask(&mut self, conn: u64, name: String, cx: &mut Context<Self>) {
        if let Some(server) = &self.server {
            server.ask(conn);
        }
        self.asking = Some((conn, name.clone()));
        let (window, this) = (self.window, cx.entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| ask::open(this, conn, name, window, cx));
            crate::parity::taskbar::flash();
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(server::ASK_FOR).await;
            let _ = this.update(cx, |this, cx| {
                if this.asking.as_ref().is_some_and(|(c, _)| *c == conn) {
                    this.answer_no(cx);
                }
            });
        })
        .detach();
    }

    /// Is `conn` still the one asked about? (its box closes by itself if not)
    pub fn asks(&self, conn: u64) -> bool {
        self.asking.as_ref().is_some_and(|(c, _)| *c == conn)
    }

    /// The person's answer
    pub fn answer(&mut self, conn: u64, yes: bool, cx: &mut Context<Self>) {
        if !self.asks(conn) {
            return;
        }
        let token = yes.then(server::new_token).flatten();
        let Some(token) = token else {
            return self.answer_no(cx);
        };
        let Some((_, name)) = self.asking.take() else {
            return;
        };
        self.noes = 0;
        self.saved.allow(name, &token);
        self.saved.save();
        if let Some(server) = &self.server {
            server.ready(conn, &server::hash(&token), Some(&token), self.last);
        }
        cx.notify();
    }

    fn answer_no(&mut self, cx: &mut Context<Self>) {
        if let Some((conn, _)) = self.asking.take() {
            self.noes = self.noes.saturating_add(1);
            self.refuse(conn);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_possible_now() {
        let out = Now {
            signed_in: true,
            ..Now::default()
        };
        let call = Now {
            in_call: true,
            ..out
        };
        assert_eq!(check(Now::default(), Action::Mute), Err(Why::NotSignedIn));
        assert_eq!(check(Now::default(), Action::Show), Ok(()));
        // the microphone can be shut before a call, as in the app
        assert_eq!(check(out, Action::Mute), Ok(()));
        for a in [Action::Camera, Action::Share, Action::Leave] {
            assert_eq!(check(out, a), Err(Why::NotInCall));
            assert_eq!(check(call, a), Ok(()));
        }
    }

    #[test]
    fn on_and_off_never_turn_round() {
        assert!(To::On.changes(false) && !To::On.changes(true));
        assert!(To::Off.changes(true) && !To::Off.changes(false));
        assert!(To::Toggle.changes(true) && To::Toggle.changes(false));
    }

    #[test]
    fn names_go_both_ways() {
        for a in [
            Action::Mute,
            Action::Deafen,
            Action::Camera,
            Action::Share,
            Action::Leave,
            Action::Show,
        ] {
            assert_eq!(Action::parse(a.name()), Some(a));
        }
        assert_eq!(Action::parse("unmuteEverybody"), None);
    }

    #[test]
    fn a_token_is_kept_as_a_hash_only() {
        let mut saved = Saved {
            on: true,
            allowed: Vec::new(),
        };
        let token = server::new_token().unwrap();
        assert_eq!(token.len(), 64);
        saved.allow("Stream Deck".into(), &token);
        let hash = server::hash(&token);
        assert!(saved.knows(&hash) && !saved.knows("") && !saved.knows(&token));
        assert_eq!(saved.named(&server::id_of(&hash)), Some(hash.as_str()));
        assert_eq!(saved.named(""), None);
        assert!(!serde_json::to_string(&saved).unwrap().contains(&token));
        for i in 0..MOST_ALLOWED {
            saved.allow(format!("{i}"), &server::new_token().unwrap());
        }
        assert_eq!(saved.allowed.len(), MOST_ALLOWED);
        assert!(!saved.knows(&hash));
    }
}

//! The game overlay, as the desktop app has it (Zrzur Desktop
//! `src-tauri/src/overlay.rs` + `pages/overlay.html`, Zrzur Voice
//! `src/overlay.rs`, and the web's `OverlayWorker.tsx` / `OverlayFeed.tsx`
//! that fed them): a see-through window over the game.
//!
//! Closed: only the pinned widgets (who is in your call with a speaking
//! ring and mute/deafen marks, new messages for a few seconds, what you
//! play), every click goes through to the game, it never takes the
//! keyboard, it is not in the taskbar or Alt-Tab and stays above the game.
//!
//! Open (its key, Shift+` unless another is chosen in Settings → Desktop):
//! the screen dims, the call's bar comes in at the top (mute, deafen,
//! camera, share, sounds, open Zrzur, leave, and the devices behind the
//! arrows), each widget shows its label with a pin and can be dragged, the
//! call's room has a chat to write in, a shared screen is watched from its
//! tile. Esc, the key again, the button in the corner or a click on the
//! dimmed screen gives the game its keyboard back.
//!
//! A new message is answered at once: a click on it (while the game shows
//! its pointer) or the key opens the overlay in its chat.
//!
//! Over what: a game of Zrzur's list, in a window or over the screen, and
//! any other program over the whole screen, unless it is off for that game.
//!
//! It is its own window, nothing is injected into the game (no anti-cheat
//! trouble): borderless and windowed games show it, exclusive full screen
//! covers it. Nothing runs while the overlay is off; while it is on, the
//! window in front is looked at a few times a second only while there is
//! something to show (else every second and a half), and the overlay is drawn only when what it
//! shows changes.

pub mod activity;
pub mod activity_page;
pub mod config;
pub mod game;
pub mod rpc;
pub mod rpc_protocol;
pub mod settings_rows;
mod view;
pub mod win;
pub mod ws;

use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Context, Entity, Global, Styled as _, Task,
    WeakEntity,
};

use crate::state::{AppState, StateEvent};
use config::OverlayConfig;
use win::Area;

/// How often the window in front is looked at (in a call, overlay on)
const POLL: Duration = Duration::from_millis(350);
/// ... with no call, no message and nothing on screen
const POLL_IDLE: Duration = Duration::from_millis(1500);
/// ... and with no window coming to the front meanwhile
const IDLE_FALLBACK: Duration = Duration::from_secs(10);
/// How often the pointer is looked at while a message can be clicked
const POINTER: Duration = Duration::from_millis(30);
/// A game's window smaller than this has no room for the overlay
const SMALLEST: (i32, i32) = (640, 400);
/// The most new messages shown at once, and for how long
const MAX_TOASTS: usize = 3;
const TOAST_FOR: Duration = Duration::from_secs(6);
/// "Try it" shows the sample this long
const PREVIEW_FOR: Duration = Duration::from_secs(10);
/// After opening, the keyboard may take this long to arrive
const OPEN_GRACE: Duration = Duration::from_millis(700);

/// Someone in the call as the overlay shows them
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub me: bool,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    pub camera: bool,
    pub live: bool,
}

/// What the overlay shows of the call; compared before drawing again
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub in_call: bool,
    pub connected: bool,
    pub people: Vec<Person>,
    pub muted: bool,
    pub deafened: bool,
    pub sharing: bool,
    /// your camera is on, and one of the two is starting or stopping
    pub camera: bool,
    pub busy: bool,
    pub can_speak: bool,
    pub can_hear: bool,
    /// what went wrong last (a camera, a share)
    pub error: Option<String>,
    /// shared screens whose sound is off
    pub quiet: Vec<String>,
    pub channel: Option<String>,
    pub call_name: String,
    pub server_name: String,
    /// The pictures the video and streams widgets show: (person, screen?,
    /// the picture's identity). A new frame is a new picture, so the
    /// overlay draws again only while a video widget is up.
    pub videos: Vec<(String, bool, usize)>,
}

/// A new message over the game
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub avatar: Option<String>,
    pub channel: String,
    pub at: Instant,
}

pub struct Overlay {
    state: Entity<AppState>,
    pub config: OverlayConfig,
    /// Open: the controls, the chat; the keyboard is here
    pub open: bool,
    pub snap: Snapshot,
    pub toasts: Vec<Toast>,
    /// The sample of "Try it" is showing
    pub preview: bool,
    /// The chat of a clicked message (else the call's room)
    pub chat_channel: Option<String>,
    /// the chat shown keeps its history while the overlay is open
    on_screen: Option<crate::state::OnScreen>,
    window: Option<AnyWindowHandle>,
    view: Option<Entity<view::OverlayView>>,
    hwnd: isize,
    making: bool,
    pub area: Option<Area>,
    shown: bool,
    /// The window to give the keyboard back to
    game: isize,
    opened_at: Option<Instant>,
    hotkey: Option<win::HotKey>,
    /// when the key was last found taken by another app
    key_failed: Option<Instant>,
    /// The key was pressed while parked: open once the window is made
    open_wanted: bool,
    _keys: Option<Task<()>>,
    _poll: Option<Task<()>>,
    preview_until: Option<Instant>,
    main_hwnd: isize,
    serial: u64,
    /// The game (or full-screen program) in front, or the last one
    pub playing: Option<game::Game>,
    /// the window `playing` was asked for: (window, program, whole screen)
    asked: (isize, u32, bool),
    /// the second of play time last drawn
    clock: u64,
    /// Whose shared screens are watched here (nothing else is received)
    pub watching: std::collections::BTreeSet<String>,
    /// Where the messages are on the overlay (logical px) and its scale
    pub toast_area: std::rc::Rc<std::cell::Cell<Option<(gpui::Bounds<gpui::Pixels>, f32)>>>,
    /// the pointer is over them: their clicks come here
    catching: bool,
    _pointer: Option<Task<()>>,
    /// how the loop looks: often, or now and then
    quick: bool,
    _subs: Vec<gpui::Subscription>,
}

struct OverlayGlobal(Entity<Overlay>);
impl Global for OverlayGlobal {}

pub fn get(cx: &App) -> Option<Entity<Overlay>> {
    cx.try_global::<OverlayGlobal>().map(|g| g.0.clone())
}

/// Made once at start (main.rs): follows the call and the settings.
pub fn init(state: Entity<AppState>, cx: &mut App) {
    if get(cx).is_some() {
        return;
    }
    activity::init(state.clone(), cx);
    let voice = crate::voice::entity(cx);
    let e = cx.new(|cx: &mut Context<Overlay>| {
        let subs = vec![
            cx.observe(&voice, |this: &mut Overlay, v, cx| {
                this.sync(cx);
                // the sounds are drawn from the soundboard's own state
                if this.open && v.read(cx).soundboard_open {
                    this.redraw(cx);
                }
            }),
            cx.observe(&state, |this: &mut Overlay, _, cx| {
                // names and pictures; only while a call shows
                if this.snap.in_call {
                    this.sync(cx)
                }
            }),
            cx.subscribe(&state, |this: &mut Overlay, _, ev: &StateEvent, cx| {
                if let StateEvent::Messages(ch) = ev
                    && this.draws("chat")
                    && Some(ch) == this.chat_target().as_ref()
                    && let Some(v) = &this.view
                {
                    v.update(cx, |_, cx| cx.notify());
                }
            }),
        ];
        let _ = cx;
        Overlay {
            state: state.clone(),
            config: config::load(),
            open: false,
            snap: Snapshot::default(),
            toasts: Vec::new(),
            preview: false,
            chat_channel: None,
            on_screen: None,
            window: None,
            view: None,
            hwnd: 0,
            making: false,
            area: None,
            shown: false,
            game: 0,
            opened_at: None,
            hotkey: None,
            key_failed: None,
            open_wanted: false,
            _keys: None,
            _poll: None,
            preview_until: None,
            main_hwnd: 0,
            serial: 0,
            playing: None,
            asked: (0, 0, false),
            clock: 0,
            watching: Default::default(),
            toast_area: Default::default(),
            catching: false,
            _pointer: None,
            quick: false,
            _subs: subs,
        }
    });
    if let Some(a) = activity::get(cx) {
        cx.observe(&a, |a, cx| {
            if let Some(o) = get(cx) {
                o.update(cx, |o, cx| {
                    if o.draws("activity")
                        && let Some(v) = &o.view
                    {
                        v.update(cx, |_, cx| cx.notify());
                    }
                    let _ = a;
                });
            }
        })
        .detach();
    }
    cx.set_global(OverlayGlobal(e.clone()));
    // its key works in a game without a call too: the window in front is
    // looked at now and then while the overlay is on
    e.update(cx, |o, cx| o.run(cx));
}

/// A new message that raised a notification (from `state.rs`): shown over
/// the game for a few seconds. Called while the app state is being
/// updated, so the work waits until it is done.
pub fn note(title: String, body: String, author: String, channel: String, cx: &mut App) {
    let Some(o) = get(cx) else { return };
    cx.defer(move |cx| o.update(cx, |o, cx| o.add_toast(title, body, &author, channel, cx)));
}

impl Overlay {
    /// Whether a widget is on screen now (open, or pinned while shown)
    fn draws(&self, name: &str) -> bool {
        self.shown && (self.open || self.config.widget(name).pinned)
    }

    /// The overlay works at all right now
    fn active(&self) -> bool {
        self.config.overlay || self.preview
    }

    /// Something may have to show within a blink
    fn lively(&self) -> bool {
        self.snap.in_call
            || self.open
            || self.shown
            || self.open_wanted
            || !self.toasts.is_empty()
            || self.preview
    }

    pub fn chat_target(&self) -> Option<String> {
        self.chat_channel
            .clone()
            .or_else(|| self.snap.channel.clone())
    }

    pub fn state(&self) -> &Entity<AppState> {
        &self.state
    }

    /// The call as the overlay shows it, from the voice state
    fn snapshot(&self, cx: &App) -> Snapshot {
        let Some(voice) = crate::voice::get(cx) else {
            return Snapshot::default();
        };
        let v = voice.read(cx);
        let Some(channel) = v.channel.clone() else {
            return Snapshot::default();
        };
        let st = self.state.read(cx);
        let (call_name, server) = match st.store.channels.get(&channel) {
            Some(zrzur_core::models::Channel::TextChannel { name, server, .. }) => {
                (name.clone(), Some(server.clone()))
            }
            Some(zrzur_core::models::Channel::Group { name, .. }) => (name.clone(), None),
            Some(zrzur_core::models::Channel::DirectMessage { recipients, .. }) => {
                let other = recipients
                    .iter()
                    .find(|r| Some(*r) != st.store.me.as_ref())
                    .cloned()
                    .unwrap_or_default();
                (st.store.display_name(&other, None), None)
            }
            _ => (String::new(), None),
        };
        let server_name = server
            .as_ref()
            .and_then(|s| st.store.servers.get(s))
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let states = st.store.voice.get(&channel);
        let person = |id: &str, me: bool, muted: bool, deafened: bool| {
            let media = v.media_of(id);
            Person {
                id: id.to_owned(),
                name: st.store.display_name(id, server.as_deref()),
                avatar: crate::ui::avatar::user_avatar(st, id, server.as_deref()),
                me,
                speaking: v.is_speaking(id),
                muted,
                deafened,
                camera: if me { v.camera_on() } else { media.camera },
                live: media.screen,
            }
        };
        let mut people = Vec::new();
        if let Some(me) = v.me.clone().or_else(|| st.store.me.clone()) {
            people.push(person(&me, true, v.muted(), v.deafened()));
        }
        for p in &v.people {
            let deaf = states
                .and_then(|l| l.iter().find(|s| s.id == p.id))
                .is_some_and(|s| !s.is_receiving);
            people.push(person(&p.id, false, p.muted, deaf));
        }
        Snapshot {
            in_call: true,
            connected: v.phase == crate::voice::Phase::Connected,
            people,
            muted: v.muted(),
            deafened: v.deafened(),
            sharing: v.sharing(),
            camera: v.camera_on(),
            busy: v.camera_busy || v.share_busy,
            can_speak: v.can_speak,
            can_hear: v.can_hear,
            error: v.error.as_deref().map(crate::voice::error_text),
            quiet: {
                let mut q: Vec<String> = v.stream_muted.iter().cloned().collect();
                q.sort();
                q
            },
            channel: Some(channel),
            call_name,
            server_name,
            videos: if self.videos_wanted() {
                let mut list: Vec<(String, bool, usize)> = v
                    .images
                    .iter()
                    .filter(|((id, src), _)| {
                        *src != zrzur_voice::VideoSource::Screen || self.watching.contains(id)
                    })
                    .map(|((id, src), img)| {
                        (
                            id.clone(),
                            *src == zrzur_voice::VideoSource::Screen,
                            std::sync::Arc::as_ptr(img) as usize,
                        )
                    })
                    .collect();
                list.sort();
                list
            } else {
                Vec::new()
            },
        }
    }

    /// A camera or a watched screen is on the overlay now. Only then are
    /// videos received and decoded for it (`voice::mark_seen`).
    fn videos_wanted(&self) -> bool {
        self.shown
            && (self.draws("video") && self.has_cameras()
                || self.draws("streams") && self.watches_someone())
    }

    fn has_cameras(&self) -> bool {
        self.snap.people.iter().any(|p| p.camera)
    }

    /// Someone whose screen is watched here is sharing now
    fn watches_someone(&self) -> bool {
        self.snap
            .people
            .iter()
            .any(|p| p.live && !p.me && self.watching.contains(&p.id))
    }

    /// The sample of "Try it": you and up to two friends, someone speaking
    fn demo(&self, cx: &App) -> Snapshot {
        let st = self.state.read(cx);
        let mut ids: Vec<String> = st.store.me.iter().cloned().collect();
        let mut friends: Vec<&zrzur_core::models::User> = st
            .store
            .users
            .values()
            .filter(|u| {
                matches!(
                    u.relationship,
                    zrzur_core::models::RelationshipStatus::Friend
                )
            })
            .collect();
        friends.sort_by(|a, b| a.id.cmp(&b.id));
        ids.extend(friends.into_iter().take(2).map(|u| u.id.clone()));
        let people = ids
            .iter()
            .enumerate()
            .map(|(i, id)| Person {
                id: id.clone(),
                name: st.store.display_name(id, None),
                avatar: crate::ui::avatar::user_avatar(st, id, None),
                me: i == 0,
                speaking: i == 1 || ids.len() == 1,
                muted: i == 2,
                ..Default::default()
            })
            .collect();
        Snapshot {
            in_call: true,
            connected: true,
            can_speak: true,
            can_hear: true,
            people,
            ..Default::default()
        }
    }

    /// You and two friends, for the look in Settings
    pub fn sample(&self, cx: &App) -> Vec<Person> {
        self.demo(cx).people
    }

    /// Something changed in the call: draw again only if what shows differs
    fn sync(&mut self, cx: &mut Context<Self>) {
        let snap = if self.preview {
            self.demo(cx)
        } else {
            self.snapshot(cx)
        };
        if snap.channel != self.snap.channel {
            self.chat_channel = None;
            self.watching.clear();
        }
        if snap != self.snap {
            self.snap = snap;
            // the call is drawn by the bar (open) and these widgets alone:
            // with none of them up, nothing is drawn again
            if self.open
                || ["voice", "video", "streams", "chat"]
                    .iter()
                    .any(|n| self.draws(n))
            {
                self.redraw(cx);
            }
        }
        self.run(cx);
    }

    fn redraw(&self, cx: &mut Context<Self>) {
        if let Some(v) = self.view.clone() {
            // after this update: a press, a key or a slider of the view itself
            // often is what changed something
            cx.defer(move |cx| v.update(cx, |_, cx| cx.notify()));
        }
        cx.notify();
    }

    /// Start or stop looking at the window in front
    fn run(&mut self, cx: &mut Context<Self>) {
        if !self.active() {
            self._poll = None;
            self.hide(cx);
            self.drop_window(cx);
            return;
        }
        let quick = self.lively();
        // already looking, often enough
        if self._poll.is_some() && (self.quick || !quick) {
            return;
        }
        self.quick = quick;
        self.tick(cx);
        // (0058 A5) at rest it looks when another window comes to the front
        // (and once more a moment later, the game's window settling), else
        // every 10 s; it looked every 1.5 s
        let mut changes = crate::sysevents::foreground_changes();
        self._poll = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                let mut wait = if quick { POLL } else { POLL_IDLE };
                let mut settle = false;
                loop {
                    if wait == POLL {
                        cx.background_executor().timer(wait).await;
                    } else {
                        let rest = if std::mem::take(&mut settle) {
                            POLL_IDLE
                        } else {
                            IDLE_FALLBACK
                        };
                        let timer = cx.background_executor().timer(rest);
                        futures::pin_mut!(timer);
                        if let futures::future::Either::Right((Some(()), _)) =
                            futures::future::select(timer, changes.next()).await
                        {
                            while let Ok(Some(())) = changes.try_next() {}
                            settle = true;
                        }
                    }
                    let Ok(quick) = this.update(cx, |this, cx| {
                        this.tick(cx);
                        this.quick = this.lively();
                        this.quick
                    }) else {
                        return;
                    };
                    wait = if quick { POLL } else { POLL_IDLE };
                }
            }),
        );
    }

    /// One look: over a game (or any app with "Also over other apps")?
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.preview_until.is_some_and(|t| now >= t) {
            self.preview_until = None;
            self.preview = false;
            self.sync(cx);
        }
        let before = self.toasts.len();
        // open: they stay to be answered
        if !self.open {
            self.toasts.retain(|t| now.duration_since(t.at) < TOAST_FOR);
        }
        if self.toasts.len() != before {
            self.redraw(cx);
        }
        if !self.active() {
            self.run(cx);
            return;
        }
        // the call's videos are decoded only while someone looks at them
        if self.snap.in_call && self.videos_wanted() {
            crate::voice::mark_seen(cx);
        }
        if self.main_hwnd == 0 && test_area().is_some() {
            self.main_area(cx);
        }
        let front = self.front();
        // open: the keyboard went to another app (not the game, not us)
        if self.open
            && self
                .opened_at
                .is_some_and(|t| now.duration_since(t) > OPEN_GRACE)
            && front.hwnd != self.hwnd
            && !front.ours
        {
            self.set_open(false, cx);
        }
        self.look_at(&front, cx);
        // the game in front: a listed one in a window or over the screen,
        // any other program over the whole screen
        let game = self
            .playing
            .as_ref()
            .filter(|g| front.other && g.hwnd == front.hwnd);
        let off = game.is_some_and(|g| self.config.game_off(&g.id));
        // a game in a window: over the window, not the whole screen
        let inside = game
            .filter(|_| !front.full_screen)
            .and_then(|g| win::inside_of(g.hwnd))
            .filter(|a| a.w >= SMALLEST.0 && a.h >= SMALLEST.1);
        let is_game = game.is_some() && (front.full_screen || inside.is_some());
        let over = self.open
            || self.preview
            || (front.other && !off && (is_game || self.config.overlay_always));
        if over {
            let area = if self.open {
                self.area
            } else if self.preview {
                self.main_area(cx).or(front.area)
            } else {
                inside.or(front.area)
            };
            if !self.open && front.other {
                self.game = front.hwnd;
            }
            if self.has_content(cx) {
                self.show(area, cx);
                self.tick_clock(cx);
            } else {
                // nothing to draw: no window at all (the app redraws every
                // window now and then), the key still opens it
                self.park(cx);
            }
        } else {
            self.hide(cx);
        }
    }

    /// What is in front. Development builds: `ZRZUR_OVERLAY_TEST=x,y,w,h`
    /// stands for a game over that area, so the overlay can be looked at
    /// beside the screen without taking anyone's mouse or keyboard.
    fn front(&self) -> win::Front {
        match test_area() {
            Some(_) if self.open => win::Front {
                ours: true,
                hwnd: self.hwnd,
                ..Default::default()
            },
            Some(area) => win::Front {
                full_screen: true,
                other: true,
                ours: false,
                hwnd: self.main_hwnd,
                area: Some(area),
                pid: std::process::id(),
            },
            None => win::front(),
        }
    }

    /// Which game is in front (asked once for each window that comes there)
    fn look_at(&mut self, front: &win::Front, cx: &mut Context<Self>) {
        if !front.other || front.hwnd == self.hwnd {
            return;
        }
        let key = (front.hwnd, front.pid, front.full_screen);
        if key == self.asked {
            return;
        }
        self.asked = key;
        let choices = activity::get(cx)
            .map(|a| a.read(cx).choices.clone())
            .unwrap_or_default();
        let Some(mut found) = game::in_front(front, &choices) else {
            return;
        };
        // back in the same game: its time goes on
        if let Some(was) = self.playing.take() {
            if was.hwnd == found.hwnd && was.id == found.id {
                found.since = was.since;
            }
            if let Some(old) = was.icon {
                cx.drop_image(old, None);
            }
        }
        self.playing = Some(found);
        self.redraw(cx);
    }

    /// The game (or full-screen program) that still runs, for Settings
    pub fn running_game(&self) -> Option<&game::Game> {
        self.playing
            .as_ref()
            .filter(|g| !g.name.is_empty() && win::alive(g.hwnd))
    }

    /// What the activity widget shows: the game in front, else what the
    /// activity found: name, seconds, picture
    pub fn activity(
        &self,
        cx: &App,
    ) -> Option<(String, u64, Option<std::sync::Arc<gpui::RenderImage>>)> {
        let a = activity::get(cx);
        let a = a.as_ref().map(|a| a.read(cx));
        let found = a
            .and_then(|a| a.detected.as_ref())
            .filter(|d| d.category == "game" || d.kind == "Playing");
        let since = a.and_then(|a| a.since.as_ref()).map(|s| s.1);
        if let Some(g) = self.running_game().filter(|g| g.known) {
            let from = found
                .filter(|d| d.id == g.id)
                .and(since)
                .map_or(g.since, |s| s.min(g.since));
            return Some((g.name.clone(), from.elapsed().as_secs(), g.icon.clone()));
        }
        found.map(|d| {
            (
                d.name.clone(),
                since.map(|s| s.elapsed().as_secs()).unwrap_or(0),
                None,
            )
        })
    }

    /// The play time moves on by the second while it is on screen
    fn tick_clock(&mut self, cx: &mut Context<Self>) {
        if !self.draws("activity") {
            return;
        }
        let now = self.activity(cx).map(|a| a.1).unwrap_or(0);
        if now != self.clock {
            self.clock = now;
            self.redraw(cx);
        }
    }

    fn main_area(&mut self, cx: &mut Context<Self>) -> Option<Area> {
        if self.main_hwnd == 0 {
            let own = self.window.map(|w| w.window_id());
            for w in cx.windows() {
                if Some(w.window_id()) == own {
                    continue;
                }
                if let Ok(h) = w.update(cx, |_, window, _| win::hwnd_of(window)) {
                    self.main_hwnd = h;
                    break;
                }
            }
        }
        win::area_of(self.main_hwnd)
    }

    fn show(&mut self, area: Option<Area>, cx: &mut Context<Self>) {
        let Some(area) = area else { return };
        if self.window.is_none() {
            self.make_window(area, cx);
            return;
        }
        if self.hwnd == 0 {
            return;
        }
        if self.area != Some(area) {
            self.area = Some(area);
            win::place(self.hwnd, area);
            self.redraw(cx);
        }
        if !self.shown {
            self.shown = true;
            win::show(self.hwnd, true);
            self.redraw(cx);
        }
        self.hold_key(true, cx);
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.set_open(false, cx);
        }
        self.open_wanted = false;
        if self.shown && self.hwnd != 0 {
            win::show(self.hwnd, false);
        }
        self.shown = false;
        self.hold_key(false, cx);
    }

    /// The window exists only while the overlay works (a call, a message)
    fn make_window(&mut self, area: Area, cx: &mut Context<Self>) {
        if self.making {
            return;
        }
        self.making = true;
        let this = cx.entity();
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds {
                origin: gpui::point(gpui::px(area.x as f32), gpui::px(area.y as f32)),
                // the whole screen from the start (physical pixels at first;
                // `place` sets the exact bounds)
                size: gpui::size(gpui::px(area.w as f32), gpui::px(area.h as f32)),
            })),
            titlebar: None,
            focus: false,
            show: true,
            kind: gpui::WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let hwnd = win::hwnd_of(window);
            win::setup(hwnd, layered());
            win::place(hwnd, area);
            let v = cx.new(|cx| view::OverlayView::new(this.clone(), window, cx));
            let v2 = v.clone();
            this.update(cx, |o, _| {
                o.hwnd = hwnd;
                o.view = Some(v2);
                o.area = Some(area);
                o.shown = true;
            });
            // the root paints the theme's background unless told not to: the
            // overlay is see-through where it has no widget
            cx.new(|cx| gpui_component::Root::new(v, window, cx).bg(gpui::transparent_black()))
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let handle = opened.await;
            let _ = this.update(cx, |o, cx| {
                o.making = false;
                match handle {
                    Ok(h) => {
                        o.window = Some(h.into());
                        o.hold_key(true, cx);
                        if std::mem::take(&mut o.open_wanted) {
                            o.set_open(true, cx);
                        }
                        // the call may have ended meanwhile
                        o.run(cx);
                    }
                    Err(e) => log::warn!("overlay: no window: {e}"),
                }
            });
        })
        .detach();
    }

    /// Something to draw over the game: open, a pinned widget, a toast
    fn has_content(&self, cx: &App) -> bool {
        self.open
            || self.preview
            || self.open_wanted
            || config::WIDGETS
                .iter()
                .filter(|n| self.config.widget(n).pinned)
                .any(|n| match *n {
                    "notifications" => !self.toasts.is_empty(),
                    "voice" => self.snap.people.iter().any(|p| !p.me),
                    "video" => self.has_cameras(),
                    "streams" => self.watches_someone(),
                    "activity" => self.activity(cx).is_some(),
                    "chat" => self.chat_target().is_some(),
                    _ => false,
                })
    }

    /// Over a game with nothing to draw: the window goes, the key stays
    fn park(&mut self, cx: &mut Context<Self>) {
        if self.window.is_some() && !self.making {
            if let Some(w) = self.window.take() {
                let _ = w.update(cx, |_, window, _| window.remove_window());
            }
            self.view = None;
            self.hwnd = 0;
            self.shown = false;
            self.area = None;
        }
        if self.window.is_none() {
            self.hold_key(true, cx);
        }
    }

    fn drop_window(&mut self, cx: &mut Context<Self>) {
        self.hold_key(false, cx);
        if let Some(w) = self.window.take() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
        self.view = None;
        self.hwnd = 0;
        self.shown = false;
        self.area = None;
    }

    /// The key is held only while the overlay shows over a game (or is
    /// open), so it types as usual everywhere else
    fn hold_key(&mut self, on: bool, cx: &mut Context<Self>) {
        let on = on && !self.preview || self.open;
        if on == self.hotkey.is_some() {
            return;
        }
        if !on {
            self.hotkey = None;
            self._keys = None;
            return;
        }
        // a key another app holds is tried again only every 10 s
        if self
            .key_failed
            .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
        {
            return;
        }
        let Some(key) = win::KeyBind::parse(&self.config.overlay_key) else {
            return;
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        self.hotkey = win::HotKey::start(key, move || {
            let _ = tx.unbounded_send(());
        });
        self.key_failed = if self.hotkey.is_none() {
            Some(Instant::now())
        } else {
            None
        };
        self._keys = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                while rx.next().await.is_some() {
                    if this.update(cx, |o, cx| o.toggle(cx)).is_err() {
                        return;
                    }
                }
            }),
        );
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let open = !self.open;
        // the key while a message shows answers it
        if open
            && self.config.widget("notifications").pinned
            && let Some(t) = self.toasts.first().map(|t| t.id)
        {
            self.answer(t, cx);
            return;
        }
        self.set_open(open, cx);
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if open && !self.open && self.window.is_none() && self.hotkey.is_some() {
            // parked over a game: make the window, then open it
            self.open_wanted = true;
            self.tick(cx);
            return;
        }
        if open == self.open || (open && (self.hwnd == 0 || !self.shown)) {
            return;
        }
        self.open_wanted = false;
        self.open = open;
        if open {
            let front = self.front();
            if front.other {
                self.game = front.hwnd;
            }
            self.opened_at = Some(Instant::now());
            // on the UI thread outside this update (win.rs: the window gets
            // messages at once)
            let h = self.hwnd;
            cx.spawn(async move |_: WeakEntity<Self>, _: &mut AsyncApp| {
                win::interactive(h, true);
                if test_area().is_none() {
                    win::take_focus(h);
                }
            })
            .detach();
            if let Some(ch) = self.chat_target() {
                // the chat's messages, if not loaded yet
                self.on_screen = Some(crate::state::OnScreen::new(&ch));
                let loaded = self
                    .state
                    .read(cx)
                    .store
                    .messages
                    .get(&ch)
                    .is_some_and(|l| l.at_end);
                if !loaded {
                    self.state.update(cx, |s, cx| s.load_messages(ch, cx));
                }
            }
        } else {
            self.opened_at = None;
            self.on_screen = None;
            self.chat_channel = None;
            // the sounds are not left open in Zrzur's own window
            if crate::voice::get(cx).is_some_and(|v| v.read(cx).soundboard_open) {
                crate::voice::set_soundboard_open(false, cx);
            }
            let (h, game) = (self.hwnd, if test_area().is_some() { 0 } else { self.game });
            cx.spawn(async move |_: WeakEntity<Self>, _: &mut AsyncApp| {
                win::interactive(h, false);
                win::give_back(game);
            })
            .detach();
        }
        self.redraw(cx);
        if let Some(v) = self.view.clone() {
            // after this update: Esc comes from the view itself
            cx.defer(move |cx| v.update(cx, |v, cx| v.opened(open, cx)));
        }
    }

    fn add_toast(
        &mut self,
        title: String,
        body: String,
        author: &str,
        channel: String,
        cx: &mut Context<Self>,
    ) {
        if !self.config.overlay || !self.config.overlay_notifications {
            return;
        }
        // the message of the chat you are writing in shows there
        if self.open && self.chat_target().as_deref() == Some(channel.as_str()) {
            return;
        }
        if self.config.overlay_quiet_beside {
            let game_area = self.front().area;
            let main = self.main_area(cx);
            if win::visible(self.main_hwnd) && main.is_some() && main != game_area {
                return;
            }
        }
        let avatar = crate::ui::avatar::user_avatar(self.state.read(cx), author, None);
        self.serial += 1;
        // more from the same conversation: the newest line stands for it
        self.toasts
            .retain(|t| t.channel != channel || channel.is_empty());
        self.toasts.insert(
            0,
            Toast {
                id: self.serial,
                title,
                body,
                avatar,
                channel,
                at: Instant::now(),
            },
        );
        self.toasts.truncate(MAX_TOASTS);
        self.redraw(cx);
        self.run(cx);
        // shown at once, not at the next look
        if self._poll.is_some() {
            self.tick(cx);
        }
        self.watch_pointer(cx);
    }

    /// While a message shows over the game and the overlay is closed: its
    /// clicks come here as long as the pointer is over it. Ends with the
    /// last message.
    fn watch_pointer(&mut self, cx: &mut Context<Self>) {
        if !self.config.overlay_click || self._pointer.is_some() {
            return;
        }
        self._pointer = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                loop {
                    cx.background_executor().timer(POINTER).await;
                    let Ok((hwnd, now, change, more)) = this.update(cx, |o, _| {
                        let more = !o.toasts.is_empty() && !o.open && o.config.overlay_click;
                        let over = more && o.shown && o.hwnd != 0 && o.pointer_on_toast();
                        let change = over != o.catching;
                        o.catching = over;
                        if !more {
                            o._pointer = None;
                        }
                        // open: the whole window has the clicks already
                        (o.hwnd, over, change && !o.open, more)
                    }) else {
                        return;
                    };
                    // outside the update (win.rs)
                    if change && hwnd != 0 {
                        win::clicks(hwnd, now);
                    }
                    if !more {
                        return;
                    }
                }
            }),
        );
    }

    fn pointer_on_toast(&self) -> bool {
        let (Some((r, scale)), Some(area), Some((x, y))) =
            (self.toast_area.get(), self.area, win::pointer())
        else {
            return false;
        };
        let at = gpui::point(
            gpui::px((x - area.x) as f32 / scale),
            gpui::px((y - area.y) as f32 / scale),
        );
        r.contains(&at)
    }

    /// A message clicked over the game, or the key while it shows: the
    /// overlay opens in its chat
    pub fn answer(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.open {
            if let Some(t) = self.toasts.iter().find(|t| t.id == id) {
                self.chat_channel = Some(t.channel.clone()).filter(|c| !c.is_empty());
            }
            self.toasts.retain(|t| t.id != id);
            self.set_open(true, cx);
            return;
        }
        self.open_toast(id, cx);
    }

    /// Back from a message's chat to the call's room
    pub fn chat_of_call(&mut self, cx: &mut Context<Self>) {
        self.chat_channel = None;
        if let Some(ch) = self.chat_target() {
            self.on_screen = Some(crate::state::OnScreen::new(&ch));
        }
        self.redraw(cx);
    }

    /// Watch someone's shared screen here, or stop
    pub fn watch(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.watching.remove(id) {
            crate::ui::voice::views::forget(&(id.to_owned(), zrzur_voice::VideoSource::Screen));
        } else {
            self.watching.insert(id.to_owned());
            // it stays over the game when the overlay closes
            if !self.config.widget("streams").pinned {
                self.change(|c| c.change_widget("streams", |w| w.pinned = true), cx);
            }
        }
        self.sync(cx);
        self.redraw(cx);
    }

    /// Share the game itself, at the saved quality
    pub fn share_game(&mut self, cx: &mut Context<Self>) {
        let Some(hwnd) = self.game_to_share() else {
            return self.share_pick(cx);
        };
        crate::ui::voice::screen::share_now(
            &self.state.clone(),
            zrzur_voice::screen::Kind::Window,
            Some(hwnd as u64),
            cx,
        );
    }

    /// The window of the game under the overlay
    pub fn game_to_share(&self) -> Option<isize> {
        self.running_game()
            .filter(|g| g.hwnd == self.game)
            .map(|g| g.hwnd)
    }

    /// Choose what to share: the picker is in Zrzur's own window
    pub fn share_pick(&mut self, cx: &mut Context<Self>) {
        self.open_app(cx);
        let state = self.state.clone();
        if let Some(w) = self.main_window(cx) {
            // after this update: the window comes to the front first
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, window, cx| {
                    crate::ui::voice::screen::open(&state, window, cx)
                });
            });
        }
    }

    fn main_window(&self, cx: &App) -> Option<AnyWindowHandle> {
        let own = self.window.map(|w| w.window_id());
        cx.windows()
            .into_iter()
            .find(|w| Some(w.window_id()) != own)
    }

    /// A toast clicked while open: its chat, to answer
    pub fn open_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(t) = self.toasts.iter().find(|t| t.id == id) {
            let ch = t.channel.clone();
            self.on_screen = Some(crate::state::OnScreen::new(&ch));
            if !self
                .state
                .read(cx)
                .store
                .messages
                .get(&ch)
                .is_some_and(|l| l.at_end)
            {
                self.state
                    .update(cx, |s, cx| s.load_messages(ch.clone(), cx));
            }
            self.chat_channel = Some(ch);
            self.toasts.retain(|t| t.id != id);
            self.redraw(cx);
        }
    }

    /// "Try it": sample people in the chosen corner for ten seconds
    pub fn preview(&mut self, cx: &mut Context<Self>) {
        self.preview = true;
        self.preview_until = Some(Instant::now() + PREVIEW_FOR);
        self.snap = Snapshot::default();
        self.sync(cx);
    }

    /// A setting changed (the settings page, a widget's pin or place)
    pub fn change(&mut self, f: impl FnOnce(&mut OverlayConfig), cx: &mut Context<Self>) {
        let key_before = self.config.overlay_key.clone();
        f(&mut self.config);
        self.config = std::mem::take(&mut self.config).bounded();
        config::save(&self.config);
        if key_before != self.config.overlay_key {
            self.key_failed = None;
        }
        if key_before != self.config.overlay_key && self.hotkey.is_some() {
            // hold the new key
            self.hotkey = None;
            self._keys = None;
            self.hold_key(true, cx);
        }
        self.redraw(cx);
        self.run(cx);
    }

    /// The main window in front (the overlay's "Open Zrzur")
    pub fn open_app(&mut self, cx: &mut Context<Self>) {
        // Zrzur gets the keyboard, not the game
        self.game = 0;
        self.set_open(false, cx);
        if let Some(w) = self.main_window(cx) {
            // from the tray or the taskbar too; after this update
            cx.defer(move |cx| {
                crate::desktop::tray::show(w, cx);
                let _ = w.update(cx, |_, window, _| window.activate_window());
                cx.activate(true);
            });
        }
    }
}

/// See [`Overlay::front`]
fn test_area() -> Option<Area> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let text = std::env::var("ZRZUR_OVERLAY_TEST").ok()?;
    let n: Vec<i32> = text
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    (n.len() == 4).then(|| Area {
        x: n[0],
        y: n[1],
        w: n[2],
        h: n[3],
    })
}

/// Click-through needs a layered window; `ZRZUR_OVERLAY_REGION=1` clips the
/// window to its widgets instead (for systems where a layered GPUI window
/// does not draw)
fn layered() -> bool {
    std::env::var("ZRZUR_OVERLAY_REGION")
        .map(|v| v != "1")
        .unwrap_or(true)
}

/// Dev builds: `overlay on|off|open|close|preview|toast <text>|corner <n>`
#[allow(dead_code)]
pub fn dev(rest: &str, cx: &mut App) {
    let Some(o) = get(cx) else { return };
    let (cmd, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.to_owned();
    o.update(cx, |o, cx| match cmd {
        "on" => o.change(|c| c.overlay = true, cx),
        "off" => o.change(|c| c.overlay = false, cx),
        "always" => o.change(|c| c.overlay_always = arg != "off", cx),
        "open" => o.set_open(true, cx),
        "close" => o.set_open(false, cx),
        "toggle" => o.toggle(cx),
        "preview" => o.preview(cx),
        "corner" => o.change(|c| c.overlay_corner = arg.parse().unwrap_or(0), cx),
        "pin" => o.change(|c| c.change_widget(&arg, |w| w.pinned = !w.pinned), cx),
        // `overlay fake <channel> <people>`: a made-up call (nothing joins),
        // with a camera, a shared screen, and someone muted and deafened
        #[cfg(debug_assertions)]
        "fake" => {
            let state = o.state.clone();
            cx.defer(move |cx| crate::voice::dev_fake_call(&state, &arg, cx));
        }
        "watch" => {
            if let Some(id) = o.snap.people.iter().find(|p| p.live && !p.me).map(|p| p.id.clone()) {
                o.watch(&id, cx);
            }
        }
        "answer" => {
            if let Some(id) = o.toasts.first().map(|t| t.id) {
                o.answer(id, cx);
            }
        }
        "pop" => {
            if let Some(v) = o.view.clone() {
                v.update(cx, |v, cx| v.dev_pop(&arg, cx));
            }
        }
        "toast" => {
            let me = o.state.read(cx).store.me.clone().unwrap_or_default();
            let ch = o.snap.channel.clone().unwrap_or_default();
            o.add_toast("Zrzur".into(), arg.clone(), &me, ch, cx)
        }
        "state" => log::warn!(
            "overlay: game={:?} catching={} renders={} on={} in_call={} shown={} open={} hwnd={} area={:?} front={:?}",
            o.playing.as_ref().map(|g| (g.name.clone(), g.known, g.icon.is_some())),
            o.catching,
            view::RENDERS.load(std::sync::atomic::Ordering::Relaxed),
            o.config.overlay,
            o.snap.in_call,
            o.shown,
            o.open,
            o.hwnd,
            o.area,
            win::front()
        ),
        // the overlay's settings menu and someone's volume, for screenshots
        "menu" => {
            if let Some(v) = o.view.clone() {
                let name: &'static str = config::WIDGETS.iter().find(|n| **n == arg).copied().unwrap_or("voice");
                cx.defer(move |cx| {
                    let Some(w) = get(cx).and_then(|o| o.read(cx).window) else { return };
                    let _ = w.update(cx, |_, window, cx| v.update(cx, |v, cx| v.toggle_menu(name, window, cx)));
                });
            }
        }
        "volume" => {
            if let Some(p) = o.snap.people.iter().find(|p| !p.me).cloned() {
                cx.defer(move |cx| view::open_volume(p.id, p.name, gpui::point(gpui::px(300.), gpui::px(120.)), cx));
            }
        }
        // share activity on/off (PATCH /users/@me/privacy), the detection's state
        "share" => {
            if let Some(a) = activity::get(cx) {
                a.update(cx, |a, cx| a.toggle_sharing(cx));
            }
        }
        "activity" => {
            if let Some(a) = activity::get(cx) {
                let a = a.read(cx);
                log::warn!(
                    "activity: sharing={:?} enabled={} detected={:?} rpc={} ext={:?} sources={} apps={:?}",
                    a.sharing,
                    a.enabled,
                    a.detected.as_ref().map(|e| e.name.clone()),
                    a.rpc_running(),
                    a.ext_port(),
                    a.rpc_sources.len(),
                    a.choices.apps.iter().map(|x| (x.name.clone(), x.decided, x.blocked)).collect::<Vec<_>>()
                );
            }
        }
        // show a pairing code for the browser extension (Settings shows it)
        "pair" => {
            if let Some(a) = activity::get(cx) {
                a.update(cx, |a, cx| a.start_pairing(cx));
            }
        }
        "app" => {
            // `overlay app show|block <id>`
            let (what, id) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
            let (show, id) = (what == "show", id.to_owned());
            if let Some(a) = activity::get(cx) {
                a.update(cx, |a, cx| a.decide_app(&id, show, cx));
            }
        }
        _ => {}
    });
}

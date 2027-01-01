//! Activities in a voice room (proposal 0067) or a chat (0072, [`chat`]):
//! "Watch together", one video at the same moment for everybody, "Draw and
//! guess", a game of our own, and those of bots.
//!
//! Three switches, all off at first: the host's, the server's, and the
//! person's press on "Join". Nothing of this runs or is drawn before; the
//! system's web view (Windows, `host.rs`) lives only while the person is in
//! an activity. It is in the call's page (`ui/voice/room.rs`) in the main
//! window; the voice-only window (`ui/voice_mode.rs`) stays without.
//!
//! [`bridge`]: what the game's page may ask. [`watch`]: the shared moment
//! and the player's page. [`view`]: what is drawn. Here: the state of the
//! rooms, joining and leaving, and handing messages on.

#[cfg(windows)]
mod answers;
mod bridge;
pub mod cache;
pub mod chat;
mod crowd;
#[cfg(windows)]
pub mod full;
#[cfg(windows)]
mod host;
mod invite;
pub mod joined;
#[cfg(windows)]
mod kept;
mod known;
mod link;
#[cfg(windows)]
mod lists;
#[cfg(windows)]
mod mouse;
#[cfg(windows)]
mod pane;
pub mod shown;
pub mod stream;
#[cfg(windows)]
mod take;
pub mod trial;
mod view;
mod watch;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Entity, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use serde_json::{Value, json};
use zrzur_core::room_activity::{
    RoomActivity, RoomActivityInfo, RoomActivityKind as Kind, WatchState,
};
use zrzur_core::room_app::{DataRoomAppAuthorize, RoomAppAuthorized};
use zrzur_core::types::EventV1;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::voice::{self, Phase};

#[cfg(windows)]
pub use answers::preview as picture_preview;
pub use invite::{Came, came, card as invite_card, keep_came, open as open_invite, start};
pub use known::plain as plain_words;
pub use view::{banner, small_page, stage, to_report, tools};

/// The page may use this much (MB): the game 600, a video 1000; on a
/// computer with little memory 400 and 700.
#[cfg(windows)]
fn limit(kind: Kind) -> u64 {
    let small = host::small_computer();
    (match kind {
        Kind::Draw | Kind::App => {
            if small {
                400
            } else {
                600
            }
        }
        Kind::Watch => {
            if small {
                700
            } else {
                1000
            }
        }
    }) << 20
}

/// You, in an activity.
struct Session {
    channel: String,
    id: String,
    kind: Kind,
    /// in a text channel, a private chat or a group: no call is below it
    chat: bool,
    /// the test version of this app, beside the published one
    test: Option<String>,
    /// the connection is new and you may be out: the server is being asked
    back: bool,
    bridge: Option<bridge::Bridge>,
    /// its page is there
    loaded: bool,
    /// the video's length (its entry, ms)
    length: Option<(String, u64)>,
    /// a video that does not play here
    failed: Option<String>,
    volume: f32,
    /// the list beside the video
    /// said by the person; else it stands where there is room beside the video
    list: Option<bool>,
    /// where the slider is held, until the server knows
    seeking: Option<(u64, u64)>,
    /// MB, for the log
    memory: u64,
}

#[derive(Default)]
struct Ui {
    /// what the server allows, by room
    available: HashMap<String, Vec<Kind>>,
    rooms: HashMap<String, RoomActivity>,
    /// test versions beside them, only told to those who may join ([`trial`])
    tests: HashMap<String, Vec<RoomActivity>>,
    /// asked for since the connection stands
    fetched: HashSet<String>,
    /// told by an event since then: a list asked for before is older
    since: HashSet<String>,
    session: Option<Session>,
    busy: bool,
    /// said in the room `error_in` until the next try
    error: Option<String>,
    error_in: String,
    /// server clock less ours, and how sure: the answer's way there and back
    clock: Option<(i64, u64)>,
    /// of the stage, as last drawn
    width: f32,
    /// counts the starts: news of an earlier page is not for this one
    turn: u64,
    /// with the window it belongs to
    link: Option<(Entity<InputState>, Subscription, gpui::WindowId)>,
    /// an invite was pressed: the room to join what runs in, and when
    invited: Option<invite::Invited>,
    /// the room whose state the server told last
    told: Option<String>,
    /// how often boxes of a page were refused, in this session
    refused: Option<(String, bridge::Refused)>,
    watching_call: Option<Subscription>,
    quits: bool,
    /// told at each start and end, for boxes that go with it
    turns: Option<Entity<()>>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

fn ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    UI.with(|u| f(&mut u.borrow_mut()))
}

pub(super) fn refresh(cx: &mut App) {
    match voice::get(cx) {
        Some(v) if !ui(|u| u.session.as_ref().is_some_and(|s| s.chat)) => {
            v.update(cx, |_, cx| cx.notify())
        }
        // a chat stands beside no call
        _ => cx.refresh_windows(),
    }
}

/// [`refresh`], and the windows when it was not in the call's room: a chat
/// does not follow the call
fn repaint(room: &str, cx: &mut App) {
    refresh(cx);
    if voice::current_channel(cx).as_deref() != Some(room) {
        cx.refresh_windows();
    }
}

/// The activity you are in. Whoever asks which one that is asks here.
fn mine(u: &Ui) -> Option<&RoomActivity> {
    let s = u.session.as_ref()?;
    trial::at(u, &s.channel, s.test.as_deref()).filter(|a| a.id == s.id)
}

/// What went wrong, said in this room or chat
fn fail(room: &str, why: String) {
    ui(|u| (u.error, u.error_in) = (Some(why), room.to_owned()));
}

/// Another activity than a moment ago, or none
fn turned(cx: &mut App) {
    if let Some(e) = ui(|u| u.turns.clone()) {
        e.update(cx, |_, cx| cx.notify());
    }
}

/// What touches the web view runs outside the app's borrow.
#[cfg(windows)]
fn later(cx: &mut App, f: impl FnOnce() + 'static) {
    cx.spawn(async move |_| f()).detach();
}

#[cfg(windows)]
pub use host::{go_home, sweep_old};
#[cfg(not(windows))]
pub fn go_home() {}

/// Only where the web view is (macOS and Linux later).
pub fn supported() -> bool {
    cfg!(windows)
}

// ------------------------------------------------------------ the clock

/// Milliseconds since the app started: never jumps, unlike the system's clock
fn local() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn server_now() -> u64 {
    ui(|u| (local() as i64 + u.clock.map_or(0, |c| c.0)).max(0) as u64)
}

/// The server said `now`; the answer took `took` ms (None: an event, which
/// only counts while nothing better is known).
fn learn_clock(u: &mut Ui, now: u64, took: Option<u64>) {
    if now == 0 {
        return;
    }
    let sure = took.unwrap_or(1000);
    // an old measurement counts a little less every time
    if u.clock.is_none_or(|(_, old)| sure <= old + 20) {
        u.clock = Some((
            now as i64 + (took.unwrap_or(0) / 2) as i64 - local() as i64,
            sure,
        ));
    } else if let Some(c) = &mut u.clock {
        c.1 += 20;
    }
}

// ------------------------------------------------------------ the rooms

/// A room's state: only a newer one of the same activity counts. A bot's
/// comes twice: to everybody without the numbers of the people, then to those
/// in it with them.
fn newer(old: Option<&RoomActivity>, new: &RoomActivity) -> bool {
    let whole = |a: &RoomActivity| {
        a.watch.is_some() || a.app.as_ref().is_some_and(|app| !app.known_as.is_empty())
    };
    old.is_none_or(|o| {
        o.id != new.id
            || new.revision > o.revision
            || (new.revision == o.revision && whole(new) && !whole(o))
    })
}

/// The short form for the room, though you are in it: without what is
/// watched, or without the people as the bot's page knows them. The whole
/// of it comes by itself; from this one the page's list would run empty.
fn partial(a: &RoomActivity, me: &str) -> bool {
    a.people.iter().any(|p| p == me)
        && match a.kind {
            Kind::Watch => a.watch.is_none(),
            Kind::App => a.app.as_ref().is_none_or(|app| app.known_as.is_empty()),
            Kind::Draw => false,
        }
}

fn apply(
    state: &Entity<AppState>,
    channel: &str,
    slot: trial::Slot,
    activity: Option<RoomActivity>,
    cx: &mut App,
) {
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let told = |u: &mut Ui| trial::at(u, channel, slot).map(|a| (a.id.clone(), a.revision));
    let before = ui(told);
    let (over, mine, what) = ui(|u| {
        // the game of a bot can go away under you: its room says so
        let what = activity
            .is_none()
            .then(|| {
                trial::at(u, channel, slot)
                    .filter(|a| a.kind == Kind::App)
                    .map(shown::name)
            })
            .flatten();
        let new = |u: &Ui| trial::at(u, channel, slot).map(|a| a.id.clone());
        let old = new(u);
        trial::put(u, channel, slot, activity);
        // why the last one ended is old news beside the next one
        if new(u).is_some_and(|id| old.as_ref() != Some(&id)) && u.error_in == channel {
            u.error = None;
        }
        // being asked for again: only the answer says whether you are out
        if trial::sits(u, channel, slot)
            && u.session.as_ref().is_some_and(|s| s.back)
            && mine(u).is_some()
        {
            return (false, false, None);
        }
        let mine = trial::sits(u, channel, slot);
        let now = trial::of(&u.rooms, &u.tests, channel, slot);
        // over, another one, or you were taken out (your call ended)
        let over = mine && u.session.as_ref().is_some_and(|s| is_over(&s.id, now, &me));
        if let (Some(s), Some(w)) = (&mut u.session, now.and_then(|a| a.watch.as_ref()))
            && mine
            && s.failed.is_some()
            && s.failed.as_deref() != w.current.as_ref().map(|c| c.id.as_str())
        {
            s.failed = None;
        }
        (over, mine, what)
    });
    if over {
        end(
            what.map(|name| crate::ui::tf("{0} has ended", &[crate::ui::arg(name)])),
            cx,
        );
    } else if mine {
        tell_page(state, cx);
    }
    refresh(cx);
    // the lists show it, whichever room it is in
    if before != ui(told) && voice::current_channel(cx).as_deref() != Some(channel) {
        cx.refresh_windows();
    }
}

/// This one is over for the person: gone, another one, or without them
fn is_over(session: &str, now: Option<&RoomActivity>, me: &str) -> bool {
    !now.is_some_and(|a| a.id == session && a.people.iter().any(|p| p == me))
}

/// It ends with the call: one of a voice room when the person is not in that
/// room's call any more. One of a chat has nothing to do with a call.
fn ends_with_call(chat: bool, room: &str, call: Option<&str>) -> bool {
    !chat && call != Some(room)
}

/// The short form is of no use to the page that is open there
fn too_short(a: &RoomActivity, channel: &str, slot: trial::Slot, me: &str) -> bool {
    partial(a, me) && ui(|u| trial::sits(u, channel, slot))
}

fn take(state: &Entity<AppState>, channel: &str, info: RoomActivityInfo, took: u64, cx: &mut App) {
    ui(|u| {
        learn_clock(u, info.now, Some(took));
        u.available.insert(channel.to_owned(), info.available);
    });
    invite::heard(channel, info.activity.as_ref());
    ui(|u| u.told = Some(channel.to_owned()));
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    if !info
        .activity
        .as_ref()
        .is_some_and(|a| too_short(a, channel, None, &me))
    {
        apply(state, channel, None, info.activity, cx);
    }
}

/// The socket's events (`crate::subscribers`)
pub fn on_gateway(state: &Entity<AppState>, event: &EventV1, cx: &mut App) {
    match event {
        EventV1::RoomActivityUpdate { id, activity, now } => {
            ui(|u| learn_clock(u, *now, None));
            invite::heard(id, activity.as_ref());
            ui(|u| u.since.insert(id.clone()));
            let me = state.read(cx).store.me.clone().unwrap_or_default();
            // the room hears it without what is watched; people in it get
            // the whole of it by themselves
            if supported()
                && !activity
                    .as_ref()
                    .is_some_and(|a| too_short(a, id, None, &me))
            {
                apply(state, id, None, activity.clone(), cx);
            }
        }
        // only the owner and the testers of the app hear this one
        EventV1::RoomTestActivityUpdate {
            id,
            app_id,
            activity,
            now,
        } => {
            ui(|u| learn_clock(u, *now, None));
            let me = state.read(cx).store.me.clone().unwrap_or_default();
            if supported()
                && !activity
                    .as_ref()
                    .is_some_and(|a| too_short(a, id, Some(app_id), &me))
            {
                apply(state, id, Some(app_id), activity.clone(), cx);
            }
        }
        // nothing runs in a room that is gone, whichever message comes first
        EventV1::ChannelDelete { id } => {
            invite::heard(id, None);
            if ui(|u| u.available.remove(id).is_some() | u.rooms.contains_key(id)) {
                apply(state, id, None, None, cx);
            }
            trial::take(state, id, vec![], cx);
        }
        // a new connection may have missed something
        EventV1::Ready { .. } => {
            crate::ui::room_apps::face::forget();
            crate::ui::room_apps::link_card::forget();
            invite::forget();
            ui(|u| {
                u.fetched.clear();
                u.since.clear();
                // what ended meanwhile is not told any more
                let here = u.session.as_ref().map(|s| s.channel.clone());
                u.rooms.retain(|c, _| Some(c) == here.as_ref());
                u.tests.retain(|c, _| Some(c) == here.as_ref());
            });
            chat::connected(state, cx);
        }
        // the server's switch
        EventV1::ServerUpdate { .. } if supported() => {
            let asked = ui(|u| std::mem::take(&mut u.fetched));
            if let Some(c) = voice::current_channel(cx).filter(|c| asked.contains(c)) {
                fetch(state, &c, cx);
            }
            // an open chat asks by itself when it is drawn
            cx.refresh_windows();
        }
        _ => {}
    }
}

/// While your call is shown (before it draws): what may run in its room is
/// asked once; the field for links is made when it is needed.
pub fn ensure(state: &Entity<AppState>, own_window: bool, window: &mut Window, cx: &mut App) {
    if !supported()
        || !state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("room_activities"))
    {
        return;
    }
    let Some(call) = voice::get(cx) else { return };
    let Some(channel) = call.read(cx).channel.clone() else {
        return;
    };
    let in_server = matches!(
        state.read(cx).store.channels.get(&channel),
        Some(zrzur_core::models::Channel::TextChannel { .. })
    );
    if !in_server || super::voice::stage::is_stage(state.read(cx), &channel) {
        return;
    }
    fetch(state, &channel, cx);
    if call.read(cx).phase == Phase::Connected {
        invite::arrived(state, &channel, cx);
    }
    // the field belongs to the window that shows it
    if own_window == crate::parity::popout::is_open()
        && ui(|u| u.session.as_ref().is_some_and(|s| !s.chat))
    {
        link_field(state, window, cx);
    }
}

/// The field for links of "Watch together", made when it is needed
fn link_field(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    if ui(|u| {
        u.link.as_ref().is_none_or(|l| l.2 != here)
            && u.session.as_ref().is_some_and(|s| s.kind == Kind::Watch)
    }) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("YouTube link, or a video sent in a message").into_owned())
        });
        let st = state.clone();
        let sub = window.subscribe(&input, cx, move |input, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                add_link(&st, &input, window, cx);
            }
        });
        ui(|u| u.link = Some((input, sub, here)));
    }
}

fn fetch(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    if ui(|u| u.fetched.contains(channel)) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    ui(|u| u.fetched.insert(channel.to_owned()));
    let turn = ui(|u| u.turn);
    let (st, c, ch) = (state.clone(), channel.to_owned(), channel.to_owned());
    cx.spawn(async move |cx| {
        let since = Instant::now();
        let r = crate::runtime::run(async move { api.room_activity(&ch).await }).await;
        let took = since.elapsed().as_millis() as u64;
        if let Ok(Ok(mut info)) = r {
            let _ = cx.update(|cx| {
                let tests = std::mem::take(&mut info.tests);
                take(&st, &c, info, took, cx);
                // opened meanwhile: the answer may be older than that
                if ui(|u| u.turn) == turn {
                    trial::take(&st, &c, tests, cx);
                }
            });
        }
    })
    .detach();
}

// ------------------------------------------------------- joining, leaving

fn problem(kind: Option<&str>) -> String {
    match kind {
        Some("AlreadyConnected") => t("Another activity is already running in this room"),
        Some("InvalidProperty" | "NotFound") => t("This link doesn't work here. Use a YouTube link or a video sent in a message you can read."),
        Some("FeatureDisabled") => t("Activities are off here"),
        Some("MissingPermission") => t("You are not allowed to play here."),
        Some("RateLimited") => t("Too many tries. Try again in a minute."),
        Some("NotPrivileged") => t("Only the host controls what plays"),
        Some("GroupTooLarge") => t("This activity is full."),
        Some("PayloadTooLarge") => t("The list is full"),
        Some("FileTypeNotAllowed") => t("This file is not a video"),
        _ => t("That didn't work. Try again."),
    }
    .into_owned()
}

/// The person can open something there as things are: a chat, or the room of
/// their call. The server has the last word.
pub fn stands_in(state: &Entity<AppState>, room: &str, cx: &App) -> bool {
    chat::may_be_here(state.read(cx), room) || voice::current_channel(cx).as_deref() == Some(room)
}

/// Starts it in this room or chat, or joins the one that runs.
pub fn join(state: &Entity<AppState>, room: &str, kind: Kind, cx: &mut App) {
    let connected = voice::get(cx).is_some_and(|v| v.read(cx).phase == Phase::Connected);
    if !stands_in(state, room, cx) || !(connected || chat::may_be_here(state.read(cx), room)) {
        return;
    }
    let (channel, me) = (room.to_owned(), state.read(cx).store.me.clone());
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    if ui(|u| std::mem::replace(&mut u.busy, true)) {
        return;
    }
    ui(|u| u.error = None);
    repaint(&channel, cx);
    let (st, ch) = (state.clone(), channel.clone());
    cx.spawn(async move |cx| {
        let mut tries = 0;
        let (r, took) = loop {
            let since = Instant::now();
            let (api, ch) = (api.clone(), ch.clone());
            let r =
                crate::runtime::run(async move { api.join_room_activity(&ch, kind).await }).await;
            // the server hears of a new call a moment after we do
            let early = matches!(&r, Ok(Err(e)) if e.kind().as_deref() == Some("NotConnected"));
            if !early || tries == 5 {
                break (r, since.elapsed().as_millis() as u64);
            }
            tries += 1;
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
        };
        let _ = cx.update(|cx| {
            ui(|u| u.busy = false);
            match r {
                // the call may have ended meanwhile, or another account be open
                Ok(Ok(info)) if st.read(cx).store.me == me && stands_in(&st, &channel, cx) => {
                    joined(&st, &channel, info, took, cx)
                }
                Ok(Err(e)) => fail(&channel, problem(e.kind().as_deref())),
                Err(_) => fail(&channel, problem(None)),
                _ => {}
            }
            repaint(&channel, cx);
        });
    })
    .detach();
}

fn joined(
    state: &Entity<AppState>,
    channel: &str,
    mut info: RoomActivityInfo,
    took: u64,
    cx: &mut App,
) {
    let Some(activity) = info.activity.clone() else {
        return;
    };
    let open = info.open.take();
    let bridge = (activity.kind == Kind::Draw).then(|| {
        // our game knows who is there by itself
        let s = state.read(cx);
        let server = match s.store.channels.get(channel) {
            Some(zrzur_core::models::Channel::TextChannel { server, .. }) => Some(server.clone()),
            _ => None,
        };
        let name = crate::ui::people::name_in(
            &s.store,
            s.store.me.as_deref().unwrap_or_default(),
            server.as_deref(),
        );
        bridge::Bridge::new(
            "draw",
            bridge::Person {
                id: "0".into(),
                name,
            },
            None,
            zrzur_i18n::locale().code(),
        )
    });
    crate::ui::room_apps::local::used(state, activity.kind.path(), cx);
    enter(state, channel, activity, None, bridge, cx);
    take(state, channel, info, took, cx);
    start_page(state, open, cx);
}

/// Opens the start card of a bot's activity: room, app, and whether it is the
/// test version beside the published one
type AskApp = fn(&Entity<AppState>, &str, &str, bool, &mut App);
static ASK_APP: OnceLock<AskApp> = OnceLock::new();

/// The start card with its consent is `ui/room_apps`; it says here once how
/// it is opened.
pub fn set_start_card(open: AskApp) {
    let _ = ASK_APP.set(open);
}

/// How a box ended that a page asked for: yes with something, or no (closed
/// in any other way). Gone before it was shown it is neither.
pub struct Reply<T> {
    tell: Option<futures::channel::oneshot::Sender<Option<T>>>,
    seen: bool,
}

impl<T> Reply<T> {
    fn new() -> (Self, futures::channel::oneshot::Receiver<Option<T>>) {
        let (tell, answer) = futures::channel::oneshot::channel();
        (
            Self {
                tell: Some(tell),
                seen: false,
            },
            answer,
        )
    }

    pub fn shown(&mut self) {
        self.seen = true;
    }

    pub fn yes(&mut self, what: T) {
        if let Some(tell) = self.tell.take() {
            let _ = tell.send(Some(what));
        }
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        if let Some(tell) = self.tell.take().filter(|_| self.seen) {
            let _ = tell.send(None);
        }
    }
}

/// A box that a page asked for goes with the activity: keep what this gives.
pub fn close_when_over<V: 'static>(
    window: &mut Window,
    cx: &mut gpui::Context<V>,
) -> Option<Subscription> {
    let turns = ui(|u| u.turns.clone()).unwrap_or_else(|| cx.new(|_| ()));
    let turn = ui(|u| {
        u.turns = Some(turns.clone());
        u.turn
    });
    let closed = std::cell::Cell::new(false);
    Some(cx.observe_in(&turns, window, move |_, _, window, cx| {
        if ui(|u| u.turn) != turn && !closed.replace(true) {
            crate::ui::modals::frame::close(window, cx);
        }
    }))
}

/// The page may bring up a box now (see [`host::may_ask`])
pub fn page_in_front() -> bool {
    #[cfg(windows)]
    return host::may_ask();
    #[cfg(not(windows))]
    false
}

/// Waits for the box and tells the page's bridge; `None`: the activity it
/// was for is over.
#[cfg(windows)]
async fn ended<T>(
    turn: u64,
    what: bridge::Box_,
    answer: futures::channel::oneshot::Receiver<Option<T>>,
) -> Option<Option<T>> {
    let answer = answer.await;
    ui(|u| {
        let s = u.session.as_mut().filter(|_| u.turn == turn)?;
        let b = s.bridge.as_mut()?;
        b.closed(what, matches!(answer, Ok(None)));
        // coming back into the same activity does not start the count again
        u.refused = Some((s.id.clone(), b.refused));
        Some(answer.ok().flatten())
    })
}

/// Asks the person for more: room, app, session and what is asked; the answer
/// is all they allow now, no: no change
type AskMore = fn(&Entity<AppState>, &str, &str, &str, Vec<String>, Reply<Vec<String>>, &mut App);
static ASK_MORE: OnceLock<AskMore> = OnceLock::new();

/// The box for it belongs to `ui/room_apps` as well (it knows what the
/// activity registered, with its reasons, and keeps the answer).
pub fn set_permission_box(open: AskMore) {
    let _ = ASK_MORE.set(open);
}

/// What an open activity wants to know about the person who signs in
#[derive(Clone)]
pub struct SignIn {
    pub room: String,
    pub app: String,
    pub session: String,
    /// `identify`, `servers.read`
    pub scopes: Vec<String>,
    /// PKCE, for the page's own server
    pub challenge: Option<String>,
    /// The first time in this activity: it follows from the person's own
    /// Start, so the box comes without a press in the page
    pub first: bool,
}

impl SignIn {
    /// The box may come up now
    pub fn may_show(&self) -> bool {
        #[cfg(windows)]
        return page_in_front() || self.first && host::in_sight();
        #[cfg(not(windows))]
        false
    }
}

/// The answer is the code
type AskWho = fn(&Entity<AppState>, SignIn, Reply<String>, &mut App);
static ASK_WHO: OnceLock<AskWho> = OnceLock::new();

/// The only way to sign in to an activity: our own box in `ui/room_apps`
pub fn set_sign_in_box(open: AskWho) {
    let _ = ASK_WHO.set(open);
}

/// Who allowed it before gets a code at once, everybody else our box
#[cfg(windows)]
fn sign_in(
    state: &Entity<AppState>,
    turn: u64,
    nonce: String,
    scopes: Vec<String>,
    challenge: Option<String>,
    cx: &mut App,
) {
    let (Some(api), Some((room, app, session))) = (state.read(cx).api.clone(), running_app())
    else {
        return;
    };
    let first = ui(|u| {
        u.session
            .as_ref()
            .and_then(|s| s.bridge.as_ref())
            .is_some_and(bridge::Bridge::first_sign_in)
    });
    let wants = SignIn {
        room,
        app,
        session,
        scopes,
        challenge,
        first,
    };
    let state = state.clone();
    cx.spawn(async move |cx| {
        let first = wants.clone();
        let r = crate::runtime::run(async move {
            let data = DataRoomAppAuthorize {
                session: first.session,
                scopes: first.scopes,
                code_challenge: first.challenge,
                approve: false,
            };
            api.authorize_room_app(&first.room, &first.app, &data).await
        })
        .await;
        let code = match r {
            Ok(Ok(RoomAppAuthorized::Code { code })) => Ok(code),
            Ok(Ok(RoomAppAuthorized::ConsentNeeded { .. })) => {
                let (front, pressed) = (wants.may_show(), host::pressed());
                let may = ui(|u| {
                    let b = u
                        .session
                        .as_mut()
                        .filter(|_| u.turn == turn)?
                        .bridge
                        .as_mut()?;
                    (b.front, b.pressed) = (front, pressed);
                    Some(b.ask(bridge::Box_::SignIn))
                });
                match may {
                    None => return,
                    Some(Err(why)) => Err(why),
                    Some(Ok(())) => {
                        let (reply, answer) = Reply::new();
                        cx.update(|cx| {
                            if let Some(ask) = ASK_WHO.get() {
                                ask(&state, wants, reply, cx);
                            }
                        });
                        let Some(code) = ended(turn, bridge::Box_::SignIn, answer).await else {
                            return;
                        };
                        code.ok_or("The person did not sign in")
                    }
                }
            }
            // a page that asks without PKCE, and has no client secret
            Ok(Err(e)) if e.status() == Some(400) => Err("A code_challenge is required"),
            _ => Err("Something went wrong"),
        };
        let v = ui(|u| {
            u.session
                .as_mut()
                .filter(|_| u.turn == turn)?
                .bridge
                .as_mut()?
                .sign_in_answer(&nonce, code)
        });
        if let Some(v) = v {
            let _ = cx.update(|cx| later(cx, move || host::post(&v)));
        }
    })
    .detach();
}

/// "Join" on what runs in the room: ours at once, a bot's by its card.
fn join_running(state: &Entity<AppState>, channel: &str, a: &RoomActivity, cx: &mut App) {
    match (&a.app, ASK_APP.get()) {
        (Some(app), Some(open)) if a.kind == Kind::App => open(
            state,
            channel,
            &app.app_id,
            ui(|u| trial::slot_of(u, channel, &a.id)).is_some(),
            cx,
        ),
        _ if a.kind == Kind::App => {}
        // the page of a video site sees the person's address: said first
        _ if a.kind == Kind::Watch => invite::watch_note(state, channel, false, cx),
        _ => join(state, channel, a.kind, cx),
    }
}

/// What the start card got for the activity of a bot, once the person
/// pressed "Start" or "Join" and allowed what they wanted
/// (`POST /channels/:room/room_apps/:app`, `result: opened`).
pub struct OpenedApp {
    /// `session`
    pub activity: RoomActivity,
    /// the test version beside the published one
    pub test: bool,
    pub open: String,
    pub launch_token: String,
    /// the person's number in this activity
    pub person: String,
    /// them, sealed, for the links they share
    pub referrer: Option<String>,
    /// what the link said they came by, as the page may hear it
    pub launch: serde_json::Value,
    /// `voice.read` and so on
    pub allowed: Vec<String>,
}

/// Shows the page of a bot's activity in the call's place (for the start
/// card, `ui/room_apps`).
pub fn open_app(state: &Entity<AppState>, channel: &str, opened: OpenedApp, cx: &mut App) {
    if !supported() || !stands_in(state, channel, cx) {
        return;
    }
    let Some(app) = &opened.activity.app else {
        return;
    };
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let name = app
        .known_as
        .get(&me)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let place = match state.read(cx).store.channels.get(channel) {
        Some(zrzur_core::models::Channel::TextChannel { name, server, .. }) => bridge::Place {
            channel: channel.to_owned(),
            server: server.clone(),
            name: name.clone(),
            kind: if chat::is_chat(&opened.activity) {
                0
            } else {
                2
            },
        },
        // its developer knows a private chat by a number of its own
        ch => bridge::Place {
            channel: app.room.clone().unwrap_or_default(),
            kind: if matches!(ch, Some(zrzur_core::models::Channel::Group { .. })) {
                3
            } else {
                1
            },
            ..Default::default()
        },
    };
    let seat = bridge::Seat {
        launch_token: opened.launch_token,
        allowed: opened.allowed,
        place,
        referrer: opened.referrer,
        launch: opened.launch,
    };
    let mut bridge = bridge::Bridge::new(
        &app.app_id,
        bridge::Person {
            id: opened.person,
            name,
        },
        Some(seat),
        zrzur_i18n::locale().code(),
    );
    bridge.set_people(known_people(&opened.activity));
    crate::ui::room_apps::local::used(state, &app.app_id, cx);
    let test = opened.test.then(|| app.app_id.clone());
    enter(
        state,
        channel,
        opened.activity.clone(),
        test.clone(),
        Some(bridge),
        cx,
    );
    apply(state, channel, test.as_deref(), Some(opened.activity), cx);
    start_page(state, Some(opened.open), cx);
}

/// The people of a bot's activity as its page may know them, in order
fn known_people(a: &RoomActivity) -> Vec<bridge::Person> {
    let known = a.app.as_ref().map(|app| &app.known_as);
    a.people
        .iter()
        .filter_map(|id| known?.get(id))
        .map(|p| bridge::Person {
            id: p.id.clone(),
            name: p.name.clone(),
        })
        .collect()
}

fn enter(
    state: &Entity<AppState>,
    channel: &str,
    activity: RoomActivity,
    test: Option<String>,
    mut bridge: Option<bridge::Bridge>,
    cx: &mut App,
) {
    // a person is in one at a time: the server took them out of the other
    if ui(|u| u.session.as_ref().is_some_and(|s| s.channel != channel)) {
        end(None, cx);
    }
    let chat = chat::is_chat(&activity);
    if let (Some(b), Some((_, refused))) = (
        &mut bridge,
        ui(|u| u.refused.take()).filter(|(id, _)| *id == activity.id),
    ) {
        b.refused = refused;
        ui(|u| u.refused = Some((activity.id.clone(), refused)));
    }
    let session = Session {
        channel: channel.to_owned(),
        id: activity.id.clone(),
        kind: activity.kind,
        chat,
        test,
        back: false,
        bridge,
        loaded: false,
        length: None,
        failed: None,
        volume: 1.,
        list: None,
        seeking: None,
        memory: 0,
    };
    ui(|u| {
        u.turn += 1;
        u.session = Some(session);
        // why the last one ended is over with the next
        u.error = None;
    });
    turned(cx);
    #[cfg(windows)]
    if !ui(|u| std::mem::replace(&mut u.quits, true)) {
        cx.on_app_quit(|_| {
            host::close(true);
            async {}
        })
        .detach();
    }
    if chat {
        return chat::stay(state, cx);
    }
    // the call ending ends it too
    if ui(|u| u.watching_call.is_none()) {
        let call = voice::entity(cx);
        let sub = cx.observe(&call, |call, cx| {
            // a call is nothing to an activity of a chat: neither that it
            // ends nor who speaks in it
            if ui(|u| u.session.as_ref().is_none_or(|s| s.chat)) {
                return;
            }
            // a call that ended by itself keeps its room for "Rejoin"
            let v = call.read(cx);
            let now = v
                .channel
                .clone()
                .filter(|_| !matches!(v.phase, Phase::Idle | Phase::Disconnected));
            if ui(|u| {
                u.session
                    .as_ref()
                    .is_some_and(|s| ends_with_call(s.chat, &s.channel, now.as_deref()))
            }) {
                end(None, cx);
            } else {
                tell_speaking(&call, cx);
            }
        });
        ui(|u| u.watching_call = Some(sub));
    }
}

/// The person leaves the activity (the call goes on).
pub fn leave(state: &Entity<AppState>, cx: &mut App) {
    let Some(channel) = ui(|u| u.session.as_ref().map(|s| s.channel.clone())) else {
        return;
    };
    end(None, cx);
    if let Some(api) = state.read(cx).api.clone() {
        cx.spawn(async move |_| {
            let _ =
                crate::runtime::run(async move { api.leave_room_activity(&channel).await }).await;
        })
        .detach();
    }
}

/// A bot's page hears who speaks: the person themself if they allowed it, and
/// others in the activity who did.
fn tell_speaking(call: &Entity<crate::voice::VoiceState>, cx: &mut App) {
    let v = call.read(cx);
    let out = ui(|u| {
        let s = u.session.as_mut().filter(|s| s.kind == Kind::App)?;
        let bridge = s.bridge.as_mut().filter(|b| b.may("voice.read"))?;
        let known = &trial::of(&u.rooms, &u.tests, &s.channel, s.test.as_deref())?
            .app
            .as_ref()?
            .known_as;
        let me = v.me.as_deref();
        let now = known
            .iter()
            .filter(|(id, p)| (p.voice || Some(id.as_str()) == me) && v.is_speaking(id))
            .map(|(_, p)| p.id.clone())
            .collect();
        Some(bridge.set_speaking(now))
    });
    #[cfg(windows)]
    if let Some(out) = out.filter(|o| !o.is_empty()) {
        later(cx, move || out.iter().for_each(host::post));
    }
    #[cfg(not(windows))]
    let _ = (out, cx);
}

/// The page is drawn large or small now
#[cfg(windows)]
fn drawn(small: bool, cx: &mut App) {
    if let Some(news) = ui(|u| u.session.as_mut()?.bridge.as_mut()?.set_small(small)) {
        later(cx, move || host::post(&news));
    }
}

/// The invite box for the activity you are in, in the window with the page.
/// `page`: it was the page that asked
fn invite_here(state: &Entity<AppState>, page: Option<Reply<()>>, cx: &mut App) {
    if let (Some(room), Some(main)) = (
        ui(|u| u.session.as_ref().map(|s| s.channel.clone())),
        crate::parity::popout::window_of_call(cx),
    ) {
        let server = view::server_of(state.read(cx), &room);
        let st = state.clone();
        // after this event: the window may be busy with it
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                open_invite(&st, server.as_deref(), &room, page, window, cx)
            });
        });
    }
}

/// The red button of the call leaves its activity first, then the call: so
/// long after the one it does not do the other
const SETTLES: Duration = Duration::from_millis(1200);

thread_local! {
    static LEFT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// You left the call's activity a moment ago, or it ended
pub fn just_left() -> bool {
    LEFT.get().is_some_and(|at| at.elapsed() < SETTLES)
}

/// You are in one of a chat, not of the call
pub fn in_chat() -> bool {
    ui(|u| u.session.as_ref().is_some_and(|s| s.chat))
}

/// You are in what runs in this room
pub fn inside(room: &str) -> bool {
    ui(|u| u.session.as_ref().is_some_and(|s| s.channel == room))
}

/// It is over here; with a reason, the room says it.
fn end(why: Option<String>, cx: &mut App) {
    #[cfg(windows)]
    full::leave(cx);
    let (room, chat) =
        ui(|u| u.session.as_ref().map(|s| (s.channel.clone(), s.chat))).unwrap_or_default();
    if !chat {
        LEFT.set(Some(Instant::now()));
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SETTLES).await;
            let _ = cx.update(refresh);
        })
        .detach();
    }
    ui(|u| {
        u.turn += 1;
        u.session = None;
        u.link = None;
        (u.error, u.error_in) = (why, room);
    });
    turned(cx);
    if chat {
        cx.refresh_windows();
    }
    // its stream has nothing to show any more
    if !chat && voice::get(cx).is_some_and(|v| v.read(cx).streaming()) {
        cx.defer(voice::stop_share);
    }
    #[cfg(windows)]
    answers::over(cx);
    #[cfg(windows)]
    later(cx, || host::close(false));
    refresh(cx);
}

/// The address as the engine reads it, and its origin.
/// `https://…` everywhere; development builds also open the service on this
/// computer.
fn origin_of(address: &str) -> Option<(String, String)> {
    let u = url::Url::parse(address).ok()?;
    let host = u.host_str()?;
    let here = cfg!(debug_assertions)
        && u.scheme() == "http"
        && (host == "localhost" || host.ends_with(".localhost"));
    ((u.scheme() == "https" || here)
        && u.path() == "/.zrzur/start"
        && u.username().is_empty()
        && u.password().is_none())
    .then(|| (u.to_string(), u.origin().ascii_serialization()))
}

#[cfg(windows)]
fn start_page(state: &Entity<AppState>, open: Option<String>, cx: &mut App) {
    use futures::StreamExt as _;
    let Some(kind) = ui(|u| u.session.as_ref().map(|s| s.kind)) else {
        return;
    };
    let page = match kind {
        Kind::Draw | Kind::App => open.and_then(|start| {
            origin_of(&start).map(|(start, origin)| host::Page::Remote { start, origin })
        }),
        Kind::Watch => {
            let files = state.read(cx).config.as_ref().and_then(|c| c.files_url());
            let (html, csp, hosts) = watch::page(files.as_deref());
            let at = super::web_player::frame_host(&crate::ui::modals::app_origin())
                .unwrap_or_else(|| "zrzur.localhost".into());
            Some(host::Page::Own {
                address: format!("https://{at}/activity"),
                html,
                csp,
                hosts,
            })
        }
    };
    let parent = crate::redraw::main_handle(cx)
        .and_then(|w| {
            w.update(cx, |_, window, _| crate::overlay::win::hwnd_of(window))
                .ok()
        })
        .filter(|h| *h != 0);
    let (Some(page), Some(parent)) = (page, parent) else {
        let room = ui(|u| u.session.as_ref().map(|s| s.channel.clone())).unwrap_or_default();
        leave(state, cx);
        fail(&room, t("The activity does not answer").into_owned());
        return;
    };
    let turn = ui(|u| u.turn);
    let owner = running_app().and_then(|(_, app, _)| {
        Some(cache::Owner {
            account: state.read(cx).open_account_key()?,
            app,
        })
    });
    let st = state.clone();
    cx.spawn(async move |cx| {
        // the one before is still starting (that takes in other work)
        while host::is_starting() {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        if ui(|u| u.turn != turn) {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        if let Err(e) = host::open(parent, page, owner, tx) {
            log::error!("activity not opened: {e:#}");
            let why = if e.to_string() == "engine" {
                t("Windows needs a newer WebView2 for activities")
            } else {
                t("The activity stopped by itself")
            };
            let _ = cx.update(|cx| stop(&st, turn, why.into_owned(), cx));
            return;
        }
        // left while the engine was starting
        if ui(|u| u.turn != turn) {
            host::close(false);
            return;
        }
        while let Some(e) = rx.next().await {
            if ui(|u| u.turn != turn) {
                break;
            }
            let _ = cx.update(|cx| page_event(&st, turn, e, cx));
        }
    })
    .detach();
    let most = limit(kind);
    let st = state.clone();
    cx.spawn(async move |cx| {
        let mut ticks = 0u32;
        while ui(|u| u.turn == turn) {
            if kind == Kind::App {
                let _ = cx.update(|cx| answers::tell(&st, cx));
            }
            let wait = if host::is_open() {
                host::guard(most)
            } else {
                Duration::from_millis(300)
            };
            cx.background_executor().timer(wait).await;
            // the time under the video goes on
            ticks += 1;
            if kind == Kind::Watch
                && (wait >= Duration::from_secs(1) || ticks % 4 == 0)
                && ui(|u| u.turn == turn && playing(u))
            {
                let _ = cx.update(refresh);
            }
        }
    })
    .detach();
}

#[cfg(not(windows))]
fn start_page(_: &Entity<AppState>, _: Option<String>, _: &mut App) {}

fn playing(u: &Ui) -> bool {
    watch_state(u).is_some_and(|w| w.playing && w.current.is_some())
}

fn watch_state(u: &Ui) -> Option<&WatchState> {
    mine(u)?.watch.as_ref()
}

/// Leaves with a reason (the page is gone or was closed).
fn stop(state: &Entity<AppState>, turn: u64, why: String, cx: &mut App) {
    let room = ui(|u| {
        u.session
            .as_ref()
            .filter(|_| u.turn == turn)
            .map(|s| s.channel.clone())
    });
    if let Some(room) = room {
        leave(state, cx);
        fail(&room, why);
        refresh(cx);
    }
}

/// Room, app and session of the bot's activity you are in
#[cfg(windows)]
fn running_app() -> Option<(String, String, String)> {
    ui(|u| {
        let s = u.session.as_ref().filter(|s| s.kind == Kind::App)?;
        Some((
            s.channel.clone(),
            mine(u)?.app.as_ref()?.app_id.clone(),
            s.id.clone(),
        ))
    })
}

/// For a new launch token: the page itself waits twenty seconds
#[cfg(windows)]
const TOKEN_WAIT: Duration = Duration::from_secs(15);

#[cfg(windows)]
fn page_event(state: &Entity<AppState>, turn: u64, e: host::Ev, cx: &mut App) {
    match e {
        host::Ev::Loaded => {
            ui(|u| u.session.iter_mut().for_each(|s| s.loaded = true));
            later(cx, host::loaded);
            refresh(cx);
        }
        host::Ev::Memory(b) => ui(|u| {
            if let Some(s) = &mut u.session {
                let mb = b >> 20;
                if mb.abs_diff(s.memory) > 40 {
                    s.memory = mb;
                    log::info!("activity: {mb} MB");
                }
            }
        }),
        host::Ev::Stopped(why) => {
            let why = match why {
                "flood" => t("Closed: it sent far too many requests"),
                "memory" => t("Closed: it used too much memory"),
                "down" => t("The activity does not answer"),
                _ => t("The activity stopped by itself"),
            };
            stop(state, turn, why.into_owned(), cx);
        }
        // only the video player opens windows ("Watch on YouTube"); a page of
        // an activity has to ask with its own message (`link::ask`)
        host::Ev::Link(to) => {
            if ui(|u| u.session.as_ref().is_some_and(|s| s.kind == Kind::Watch)) {
                open_link(&to, cx);
            }
        }
        host::Ev::Full => full::toggle(cx),
        host::Ev::Leave => full::leave(cx),
        host::Ev::Edge => full::edge(cx),
        // the engine does it at once; if not, the page loses the keys, and
        // with them the pointer
        host::Ev::Freed => cx
            .spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                if mouse::let_go(mouse::Way::Escape) {
                    host::focus_page();
                }
            })
            .detach(),
        host::Ev::Message(m) if full::wish(&m.text).is_some() => {
            full::wished(full::wish(&m.text) == Some(true), cx)
        }
        host::Ev::Message(m) if full::types(&m.text) => full::edge(cx),
        host::Ev::Message(m) => match ui(|u| u.session.as_ref().map(|s| s.kind)) {
            Some(Kind::Draw | Kind::App) => match {
                let (front, pressed) = (host::may_ask(), host::pressed());
                ui(|u| {
                    let b = u.session.as_mut()?.bridge.as_mut()?;
                    (b.front, b.pressed) = (front, pressed);
                    b.hear(&m.text)
                })
            } {
                Some(bridge::Do::Send(v)) => {
                    let news = ui(|u| Some(u.session.as_mut()?.bridge.as_mut()?.first_news()))
                        .unwrap_or_default();
                    later(cx, move || {
                        std::iter::once(&v).chain(&news).for_each(host::post)
                    });
                }
                Some(bridge::Do::App { nonce, wish }) => {
                    answers::fulfil(state, turn, nonce, wish, cx)
                }
                Some(bridge::Do::Link { nonce, url }) => {
                    let (reply, answer) = Reply::new();
                    link::ask(state, &url, reply, cx);
                    cx.spawn(async move |cx| {
                        let Some(opened) = ended(turn, bridge::Box_::Link, answer).await else {
                            return;
                        };
                        let v = ui(|u| {
                            Some(
                                u.session
                                    .as_mut()?
                                    .bridge
                                    .as_mut()?
                                    .link_answer(&nonce, opened.is_some()),
                            )
                        });
                        if let Some(v) = v {
                            let _ = cx.update(|cx| later(cx, move || host::post(&v)));
                        }
                    })
                    .detach();
                }
                Some(bridge::Do::Token { nonce, wait }) => {
                    let about = state.read(cx).api.clone().zip(running_app());
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(wait).await;
                        // the page always gets an answer: until then it may not ask again
                        let token = match about {
                            Some((api, (room, app, session))) => {
                                let path = format!("/channels/{room}/room_apps/{app}/launch_token");
                                let ask = async move {
                                    tokio::time::timeout(
                                        TOKEN_WAIT,
                                        api.post::<Value>(&path, &json!({"session": session})),
                                    )
                                    .await
                                };
                                let r = crate::runtime::run(ask).await;
                                r.ok()
                                    .and_then(Result::ok)
                                    .and_then(Result::ok)
                                    .and_then(|v| v["launch_token"].as_str().map(str::to_owned))
                            }
                            None => None,
                        };
                        let v = ui(|u| {
                            (u.turn == turn).then(|| {
                                u.session
                                    .as_mut()?
                                    .bridge
                                    .as_mut()?
                                    .token_answer(nonce.as_deref(), token)
                            })?
                        });
                        if let Some(v) = v {
                            let _ = cx.update(|cx| later(cx, move || host::post(&v)));
                        }
                    })
                    .detach();
                }
                Some(bridge::Do::Ask { nonce, permissions }) => {
                    let (tell, answer) = Reply::new();
                    // without the box nothing is allowed
                    if let (Some(ask), Some((room, app, session))) = (ASK_MORE.get(), running_app())
                    {
                        ask(state, &room, &app, &session, permissions, tell, cx);
                    }
                    cx.spawn(async move |cx| {
                        let Some(allowed) = ended(turn, bridge::Box_::Permissions, answer).await
                        else {
                            return;
                        };
                        let out = ui(|u| {
                            Some(
                                u.session
                                    .as_mut()?
                                    .bridge
                                    .as_mut()?
                                    .ask_answer(&nonce, allowed),
                            )
                        });
                        if let Some(out) = out {
                            let _ =
                                cx.update(|cx| later(cx, move || out.iter().for_each(host::post)));
                        }
                    })
                    .detach();
                }
                Some(bridge::Do::SignIn {
                    nonce,
                    scopes,
                    challenge,
                }) => sign_in(state, turn, nonce, scopes, challenge, cx),
                Some(bridge::Do::Check { nonce, token }) => {
                    let Some(api) = state.read(cx).api.clone() else {
                        return;
                    };
                    let Some((room, app, session)) = running_app() else {
                        return;
                    };
                    cx.spawn(async move |cx| {
                        let shown = token.0.clone();
                        let r = crate::runtime::run(async move {
                            api.authenticate_room_app(&room, &app, &session, &shown)
                                .await
                        })
                        .await;
                        let v = ui(|u| {
                            let name = mine(u)
                                .and_then(|a| a.app.as_ref())
                                .map(|a| a.name.clone())
                                .unwrap_or_default();
                            let s = u.session.as_mut().filter(|_| u.turn == turn)?;
                            let known = r.ok().and_then(Result::ok).map(|k| bridge::Known {
                                token,
                                user: k.user,
                                scopes: k.scopes,
                                until: k.expires_at,
                                name,
                            });
                            s.bridge.as_mut()?.token_checked(&nonce, known)
                        });
                        if let Some(v) = v {
                            let _ = cx.update(|cx| later(cx, move || host::post(&v)));
                        }
                    })
                    .detach();
                }
                Some(bridge::Do::Invite { answer }) => {
                    let (reply, closed) = Reply::new();
                    invite_here(state, Some(reply), cx);
                    cx.spawn(async move |_| drop(ended(turn, bridge::Box_::Invite, closed).await))
                        .detach();
                    later(cx, move || host::post(&answer));
                }
                Some(bridge::Do::Close) => leave(state, cx),
                None => {}
            },
            Some(Kind::Watch) => {
                if let Some(said) = watch::heard(&m.text) {
                    page_said(state, said, cx);
                }
            }
            None => {}
        },
    }
}

/// "Watch on YouTube" in its player: the person's browser, YouTube only and
/// at most every two seconds.
#[cfg(windows)]
fn open_link(to: &str, cx: &mut App) {
    static LAST: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);
    let hosts = ["*.youtube.com".to_owned(), "youtu.be".to_owned()];
    if !to.starts_with("https://") || !host::known_host(to, &hosts) {
        return;
    }
    if LAST
        .lock()
        .replace(Instant::now())
        .is_some_and(|l| l.elapsed() < Duration::from_secs(2))
    {
        return;
    }
    if let Some(main) = crate::parity::popout::window_of_call(cx) {
        let to = to.to_owned();
        let _ = main.update(cx, |_, window, cx| {
            crate::ui::link_open::open_user_link(&to, &to, window, cx)
        });
    }
}

// ------------------------------------------------------- watch together

/// May you change what plays?
fn may_steer(u: &Ui, me: &str) -> bool {
    mine(u).is_some_and(|a| a.host == me || a.watch.as_ref().is_some_and(|w| !w.host_only))
}

/// The page gets the state as it is now.
fn tell_page(state: &Entity<AppState>, cx: &mut App) {
    let now = server_now();
    let s = state.read(cx);
    let files = s.config.as_ref().and_then(|c| c.files_url());
    let me = s.store.me.clone().unwrap_or_default();
    let v = ui(|u| {
        if let Some(a) = mine(u).filter(|a| a.kind == Kind::App) {
            let people = known_people(a);
            return Some(u.session.as_mut()?.bridge.as_mut()?.set_people(people));
        }
        let session = u
            .session
            .as_ref()
            .filter(|s| s.kind == Kind::Watch && s.loaded)?;
        Some(vec![watch::for_page(
            watch_state(u)?,
            now,
            may_steer(u, &me),
            files.as_deref(),
            zrzur_i18n::locale().code(),
            session.volume,
        )])
    });
    #[cfg(windows)]
    if let Some(v) = v.filter(|v| !v.is_empty()) {
        later(cx, move || v.iter().for_each(host::post));
    }
    #[cfg(not(windows))]
    let _ = v;
}

#[cfg(windows)]
fn page_said(state: &Entity<AppState>, said: watch::Said, cx: &mut App) {
    use watch::Said;
    let current = |u: &Ui| {
        watch_state(u)
            .and_then(|w| w.current.as_ref())
            .map(|c| c.id.clone())
    };
    match said {
        Said::Ready => {
            ui(|u| u.session.iter_mut().for_each(|s| s.loaded = true));
            tell_page(state, cx);
        }
        Said::Length(id, ms) => {
            ui(|u| {
                u.session
                    .iter_mut()
                    .for_each(|s| s.length = Some((id.clone(), ms)))
            });
            refresh(cx);
        }
        Said::Play(ms) => steer(state, json!({"do": "play", "position_ms": ms}), cx),
        Said::Pause(ms) => steer(state, json!({"do": "pause", "position_ms": ms}), cx),
        // everybody's app says so; the server moves on once
        Said::Ended(id) => {
            let me = state.read(cx).store.me.clone().unwrap_or_default();
            if ui(|u| current(u).as_deref() == Some(&id) && may_steer(u, &me)) {
                steer(state, json!({"do": "next", "id": id}), cx);
            }
        }
        Said::Failed(id) => {
            ui(|u| {
                if current(u).as_deref() == Some(&id) {
                    u.session
                        .iter_mut()
                        .for_each(|s| s.failed = Some(id.clone()));
                }
            });
            refresh(cx);
        }
        Said::Drift(ms) => log::info!("activity: {ms} ms from the others"),
    }
}

/// One step for everybody; the answer is the new state.
fn steer(state: &Entity<AppState>, step: Value, cx: &mut App) {
    let Some(channel) = ui(|u| u.session.as_ref().map(|s| s.channel.clone())) else {
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let (st, ch) = (state.clone(), channel.clone());
    cx.spawn(async move |cx| {
        let since = Instant::now();
        let r = crate::runtime::run(async move { api.steer_watch(&ch, &step).await }).await;
        let took = since.elapsed().as_millis() as u64;
        let _ = cx.update(|cx| {
            ui(|u| u.session.iter_mut().for_each(|s| s.seeking = None));
            match r {
                Ok(Ok(info)) => {
                    ui(|u| u.error = None);
                    take(&st, &channel, info, took, cx);
                }
                Ok(Err(e)) => {
                    fail(&channel, problem(e.kind().as_deref()));
                    // the page goes back to what everybody sees
                    tell_page(&st, cx);
                }
                Err(_) => fail(&channel, problem(None)),
            }
            refresh(cx);
        });
    })
    .detach();
}

fn add_link(
    state: &Entity<AppState>,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) {
    let link = input.read(cx).value().trim().to_owned();
    if link.is_empty() {
        return;
    }
    input.update(cx, |i, cx| i.set_value("", window, cx));
    steer(state, json!({"do": "add", "link": link}), cx);
}

/// The slider moves: everybody jumps once it rests.
fn seek(state: &Entity<AppState>, to: u64, cx: &mut App) {
    let mark = ui(|u| {
        let s = u.session.as_mut()?;
        let mark = s.seeking.map_or(0, |(_, m)| m) + 1;
        s.seeking = Some((to, mark));
        Some(mark)
    });
    let Some(mark) = mark else { return };
    refresh(cx);
    let st = state.clone();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        if ui(|u| {
            u.session
                .as_ref()
                .is_some_and(|s| s.seeking == Some((to, mark)))
        }) {
            let _ = cx.update(|cx| steer(&st, json!({"do": "seek", "position_ms": to}), cx));
        }
    })
    .detach();
}

fn set_volume(state: &Entity<AppState>, to: f32, cx: &mut App) {
    ui(|u| {
        u.session
            .iter_mut()
            .for_each(|s| s.volume = to.clamp(0., 1.))
    });
    tell_page(state, cx);
    refresh(cx);
}

/// The app's language changed.
pub fn language_changed(cx: &mut App) {
    let code = zrzur_i18n::locale().code();
    let v = ui(|u| u.session.as_mut()?.bridge.as_mut()?.set_language(code));
    #[cfg(windows)]
    if let Some(v) = v {
        later(cx, move || host::post(&v));
    }
    #[cfg(not(windows))]
    let _ = (v, cx);
}

/// Every frame of the main window: a page not drawn in it hides.
pub fn after_frame(window: &mut Window) {
    #[cfg(windows)]
    host::after_frame(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// Development builds: `activity join draw|watch`, `activity leave`,
/// `activity add <link>`, `activity do <json>`, `activity open`, `activity
/// js <script>`, `activity click <x> <y>`, `activity shot <file>`,
/// `activity say` (the state, to the log).
#[cfg(debug_assertions)]
pub fn dev(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let rest = rest.trim().to_owned();
    match what {
        "join" => {
            // the chat on screen, else the call's room
            let chat = state
                .read(cx)
                .current_channel()
                .filter(|c| chat::may_be_here(state.read(cx), c));
            if let Some(room) = chat.or_else(|| voice::current_channel(cx)) {
                join(
                    state,
                    &room,
                    if rest == "draw" {
                        Kind::Draw
                    } else {
                        Kind::Watch
                    },
                    cx,
                )
            }
        }
        "leave" => leave(state, cx),
        "invite" => invite_here(state, None, cx),
        "add" => steer(state, json!({"do": "add", "link": rest}), cx),
        "do" => match serde_json::from_str(&rest) {
            Ok(v) => steer(state, v, cx),
            Err(e) => log::warn!("activity do: {e}"),
        },
        "crowd" => crowd::dev(state, &rest, cx),
        #[cfg(windows)]
        "full" => full::toggle(cx),
        // `turn <x> <y>`: as if the mouse had gone so far (ZRZUR_GAME_MOUSE=own)
        #[cfg(windows)]
        "turn" => later(cx, move || host::dev::turn(&rest)),
        "open" => {
            if let Some(main) = crate::redraw::main_handle(cx) {
                let st = state.clone();
                let Some(room) = voice::current_channel(cx) else {
                    return;
                };
                let _ = main.update(cx, |_, window, cx| {
                    crate::ui::room_apps::open_shelf(&st, &room, window, cx)
                });
            }
        }
        "say" => ui(|u| {
            log::info!(
                "activity state: available {:?}, room {:?}, tests {:?}, in {:?}, error {:?}, clock {:?}",
                u.available,
                u.rooms,
                u.tests,
                u.session
                    .as_ref()
                    .map(|s| (&s.id, s.loaded, &s.length, &s.failed, s.memory)),
                u.error,
                u.clock
            );
        }),
        #[cfg(windows)]
        "js" => later(cx, move || host::dev::run(&rest)),
        #[cfg(windows)]
        "shot" => later(cx, move || host::dev::capture(&rest)),
        #[cfg(windows)]
        "click" => later(cx, move || {
            if let Some((x, y)) = rest.split_once(' ') {
                host::dev::click(x, y)
            }
        }),
        // `front on|off`: as if the person were in the page; `front`: what is
        // so, after the page got the keys
        #[cfg(windows)]
        "front" => later(cx, move || host::dev::front(&rest)),
        // the button; `stream save <png>`: the picture the others get, at once
        "stream" if rest.is_empty() => stream::toggle(state, cx),
        #[cfg(windows)]
        "stream" => stream::save(rest.trim_start_matches("save ").to_owned(), cx),
        "watch" => voice::watch(&rest, cx),
        #[cfg(windows)]
        "cursor" => later(cx, host::dev::cursor),
        #[cfg(windows)]
        "scale" => later(cx, move || host::dev::scale(&rest)),
        // a driven run plays nothing aloud: only a page with a tone nobody hears
        #[cfg(windows)]
        "aloud" => later(cx, host::dev::aloud),
        #[cfg(windows)]
        "drop" => later(cx, move || host::dev::drop_text(&rest)),
        _ => log::warn!("activity: {what}?"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_state_changes_nothing() {
        let a = |id: &str, revision| RoomActivity {
            id: id.into(),
            kind: Kind::Watch,
            place: None,
            ends_at: None,
            host: "u".into(),
            people: vec![],
            revision,
            watch: None,
            app: None,
        };
        assert!(
            newer(None, &a("x", 0))
                && newer(Some(&a("x", 3)), &a("x", 4))
                && newer(Some(&a("x", 9)), &a("y", 0))
        );
        // the whole of it after the short form everybody gets
        let whole = RoomActivity {
            watch: Some(WatchState::default()),
            ..a("x", 3)
        };
        assert!(
            newer(Some(&a("x", 3)), &whole)
                && !newer(Some(&whole), &whole)
                && !newer(Some(&whole), &a("x", 3))
        );
        assert!(!newer(Some(&a("x", 3)), &a("x", 3)) && !newer(Some(&a("x", 3)), &a("x", 2)));
    }

    #[test]
    fn a_short_form_never_empties_the_pages_list() {
        let app = |known: serde_json::Value, people: &[&str]| -> RoomActivity {
            serde_json::from_value(json!({"_id": "x", "kind": "app", "host": "u", "people": people, "revision": 2,
                "app": {"app_id": "b", "name": "Chess", "developer": "S", "server": "s", "max_people": 4, "known_as": known}})).unwrap()
        };
        let lina = json!({"u": {"id": "7", "name": "Lina"}});
        // in it and nobody known: not the whole
        assert!(partial(&app(json!({}), &["u", "v"]), "u"));
        assert!(!partial(&app(lina.clone(), &["u", "v"]), "u"));
        // not in it (any more): this form is all there is, and it counts
        assert!(!partial(&app(json!({}), &["v"]), "u"));
        // the field may be missing altogether
        let mut v = serde_json::to_value(app(lina, &["u"])).unwrap();
        v["app"].as_object_mut().unwrap().remove("known_as");
        assert!(partial(&serde_json::from_value(v).unwrap(), "u"));
        let draw = RoomActivity {
            id: "x".into(),
            kind: Kind::Draw,
            place: None,
            ends_at: None,
            host: "u".into(),
            people: vec!["u".into()],
            revision: 1,
            watch: None,
            app: None,
        };
        assert!(!partial(&draw, "u"));
    }

    #[test]
    fn the_clock_believes_the_quicker_answer() {
        let mut u = Ui::default();
        learn_clock(&mut u, 1_000_000, None);
        learn_clock(&mut u, 2_000_000, Some(40));
        let good = u.clock.unwrap().0;
        learn_clock(&mut u, 5_000_000, Some(900));
        learn_clock(&mut u, 5_000_000, None);
        assert_eq!(u.clock.unwrap().0, good);
        assert!((good - 2_000_020).abs() < 1000);
    }

    #[test]
    fn only_the_services_address() {
        assert_eq!(
            origin_of("https://Draw.a.example/.zrzur/start?ticket=x"),
            Some((
                "https://draw.a.example/.zrzur/start?ticket=x".into(),
                "https://draw.a.example".into()
            ))
        );
        for bad in [
            "http://draw.a.example/.zrzur/start?ticket=x",
            "https://a.example/x",
            "https://u:p@a.example/.zrzur/start",
            "file:///.zrzur/start",
            "x",
        ] {
            assert_eq!(origin_of(bad), None, "{bad}");
        }
    }
}

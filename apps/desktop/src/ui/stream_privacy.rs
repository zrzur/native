//! Streamer mode's reach: which of Zrzur's windows a stream, a recording or
//! a screen share may see (Maher 2026-12-23). The mode itself is the web's
//! `privacy:streamer_mode`; this file follows it.
//!
//! Windows hides whole windows only (`WDA_EXCLUDEFROMCAPTURE`, Windows 10
//! 2004+). While a frame is built,
//! whatever draws something private calls [`private`]: the window leaves the
//! capture at once, so before that frame is presented. It comes back once a
//! frame without anything private was presented and [`LINGER`] passed.
//! In its place viewers see a calm card (`ui/stand_in.rs`), not a hole.
//!
//! That is the second choice, "no private pages". The first one, and what
//! streamer mode does unless the person says otherwise, is nothing of Zrzur
//! at all (Maher 2026-12-24): no window, menu, dialog, notification or count
//! (`ui/hide_all.rs`), whatever page is open and whatever records.
//!
//! The person's own screen stays as it is: nothing on it is covered, moved
//! or renamed. Only where the system cannot hide windows are names replaced
//! ([`masked`]).
//!
//! Off: one flag is read per frame, nothing runs. The only timer is the look
//! for streaming programs, while that choice is on.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use gpui::{App, Task, Window, WindowId};
use serde::{Deserialize, Serialize};
use zrzur_core::models as v0;

use crate::overlay::win;
use crate::state::{AppState, Route, SettingsTarget};

/// How long a window stays out after its last private frame: the window
/// manager may still be showing that frame for a moment
const LINGER: Duration = Duration::from_millis(250);
/// How often the running programs are looked at (only while chosen)
const LOOK: Duration = Duration::from_secs(5);
/// Programs that stream or record, as their files are called
const PROGRAMS: [&str; 10] = [
    "obs64.exe",
    "obs32.exe",
    "streamlabs obs.exe",
    "streamlabs desktop.exe",
    "xsplit.core.exe",
    "xsplit.broadcaster.exe",
    "vmix64.exe",
    "vmix.exe",
    "prismlivestudio.exe",
    "tiktok live studio.exe",
];

// ---------------------------------------------------------------- the rules

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Viewers {
    /// Zrzur, but no private page
    Pages,
    /// nothing of Zrzur, ever
    #[default]
    Nothing,
}

/// The person's choices, in `desktop.json`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    /// (`viewers` in the file was written by test builds with every other
    /// choice, also where nobody had chosen it)
    #[serde(rename = "show")]
    pub viewers: Viewers,
    /// mentions, saved messages, reminders are private
    pub inbox: bool,
    /// people and conversations named beside other pages (the unread ones in
    /// the server bar, tabs) are private
    pub names: bool,
    /// settings, account, invites, notes are private
    pub details: bool,
    /// servers that are private
    pub servers: Vec<String>,
    /// on while a streaming program runs
    pub programs: bool,
    /// no notifications of the system meanwhile
    pub quiet: bool,
    /// (nothing of Zrzur) no button on the taskbar either
    pub taskbar: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            viewers: Viewers::Nothing,
            inbox: true,
            names: true,
            details: true,
            servers: vec![],
            programs: false,
            quiet: false,
            taskbar: false,
        }
    }
}

/// Something that may be private
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Private {
    /// direct messages, groups, friends, and every list of them: always
    Conversations,
    /// a conversation named beside another page
    Names,
    Inbox,
    Details,
    Server(String),
}

impl Choice {
    pub fn counts(&self, what: &Private) -> bool {
        match what {
            Private::Conversations => true,
            Private::Names => self.names,
            Private::Inbox => self.inbox,
            Private::Details => self.details,
            Private::Server(id) => self.servers.contains(id),
        }
    }
}

/// What a notification of the system may say
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Full,
    /// that there is one, not from whom
    Bare,
    None,
}

fn notice_rule(on: bool, choice: &Choice, about: &Private) -> Notice {
    if !on {
        Notice::Full
    } else if choice.quiet || choice.viewers == Viewers::Nothing {
        Notice::None
    } else if choice.counts(about) {
        Notice::Bare
    } else {
        Notice::Full
    }
}

/// What a page shows. Beside every page that is not a server's and not a
/// whole-width one stands the list of conversations.
fn of_route(route: &Route) -> Option<Private> {
    match route {
        Route::Channel { server, .. }
        | Route::Server(server)
        | Route::ServerEvents { server, .. }
        | Route::ServerTournaments { server, .. }
        | Route::ServerApplications { server, .. }
        | Route::Lobby { server } => Some(Private::Server(server.clone())),
        // no list beside these (`full_page` in shell.rs)
        Route::Discover | Route::Designs { .. } | Route::Badges | Route::Video { .. } => None,
        // tokens and addresses of the person's bots
        Route::Developers { .. } => Some(Private::Details),
        _ => Some(Private::Conversations),
    }
}

fn of_channel(store: &zrzur_core::store::Store, channel: &str) -> Private {
    match store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Private::Server(server.clone()),
        // an unknown one too: rather once too often
        _ => Private::Conversations,
    }
}

/// One window and its place in the capture
#[derive(Default)]
struct Veil {
    hwnd: isize,
    out: bool,
    /// something private was drawn since the last presented frame
    seen: bool,
    /// kept out whatever the mode (recovery words)
    held: bool,
    /// the page itself is private (also while the mode is off)
    page: bool,
    watching: bool,
    /// frames begun; the first one that may bring the window back
    frames: u64,
    first: u64,
    /// changes with every reason to stay out: an older timer is void
    turn: u64,
    waiting: Option<u64>,
}

impl Veil {
    /// Private content is about to be drawn. True: take the window out now.
    fn mark(&mut self) -> bool {
        self.seen = true;
        self.turn += 1;
        !std::mem::replace(&mut self.out, true)
    }

    /// Out until a frame begun from now on was presented without anything
    /// private (what is on screen now was drawn by older rules)
    fn cover(&mut self) -> bool {
        self.turn += 1;
        self.first = self.frames + 1;
        !std::mem::replace(&mut self.out, true)
    }

    /// The frame was presented. A turn: the window may come back when the
    /// linger is over, unless there is a newer turn by then.
    fn presented(&mut self, always: bool) -> Option<u64> {
        self.watching = false;
        let seen = std::mem::take(&mut self.seen);
        if !self.out
            || seen
            || always
            || self.held
            || self.frames < self.first
            || self.waiting == Some(self.turn)
        {
            return None;
        }
        self.waiting = Some(self.turn);
        self.waiting
    }

    /// The linger is over. True: let the window into the capture.
    fn over(&mut self, turn: u64) -> bool {
        if self.waiting == Some(turn) {
            self.waiting = None;
        }
        self.out && !self.held && self.turn == turn && {
            self.out = false;
            true
        }
    }
}

/// The mode follows a reason to be on (a share, a streaming program): on
/// when one begins, off when the last one ends, unless the person took over
fn follow(mode: bool, automatic: bool, was: bool, now: bool) -> Option<bool> {
    match (was, now) {
        (false, true) if !mode => Some(true),
        (true, false) if mode && automatic => Some(false),
        _ => None,
    }
}

// -------------------------------------------------------------- the windows

#[derive(Default)]
struct Guard {
    on: bool,
    choice: Option<Choice>,
    windows: HashMap<WindowId, Veil>,
    failed: bool,
    /// (the system's own title bar) the title names streamer mode
    titled: bool,
    /// the last reminder shown inside the app
    reminder: Option<u64>,
    sharing: bool,
    program: bool,
    reason: bool,
    look: Option<Task<()>>,
}

thread_local! {
    static GUARD: RefCell<Guard> = RefCell::new(Guard::default());
}

fn with<T>(f: impl FnOnce(&mut Guard) -> T) -> T {
    GUARD.with(|g| f(&mut g.borrow_mut()))
}

impl Guard {
    fn choice(&mut self) -> &Choice {
        self.choice
            .get_or_insert_with(|| crate::desktop::current().streaming)
    }

    fn always(&mut self) -> bool {
        self.on && self.choice().viewers == Viewers::Nothing
    }
}

/// Windows can leave windows out of a capture since 10 2004 (build 19041).
/// Before that it would paint them black or refuse.
pub fn supported() -> bool {
    // (tests) as on an older Windows
    #[cfg(debug_assertions)]
    if std::env::var_os("ZRZUR_CAST_OLD").is_some() {
        return false;
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Version {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            text: [u16; 128],
        }
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn RtlGetVersion(v: *mut Version) -> i32;
        }
        static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *BUILD.get_or_init(|| {
            let mut v = Version {
                size: std::mem::size_of::<Version>() as u32,
                major: 0,
                minor: 0,
                build: 0,
                platform: 0,
                text: [0; 128],
            };
            // SAFETY: a correctly sized OSVERSIONINFOW
            unsafe { RtlGetVersion(&mut v) };
            v.build
        }) >= 19041
    }
    #[cfg(not(windows))]
    false
}

/// Can this system keep all of Zrzur from viewers? Windows before 10 2004
/// too: they see a black window then.
pub fn hides_all() -> bool {
    cfg!(windows)
}

fn hides(choice: &Choice) -> bool {
    supported() || (choice.viewers == Viewers::Nothing && hides_all())
}

/// Takes a window out of the capture or lets it in; false when Windows
/// would not
fn apply(hwnd: isize, out: bool) -> bool {
    // (test pictures only: PrintWindow gives black for a window left out)
    #[cfg(debug_assertions)]
    if std::env::var_os("ZRZUR_CAST_PICTURES").is_some() {
        return true;
    }
    let done = hides_all() && win::capture_hwnd(hwnd, !out);
    if done && out {
        super::hide_all::wipe(hwnd);
    }
    done
}

/// The card viewers see in the window's place, there or gone. "Nothing of
/// Zrzur" means nothing, and Zrzur Voice's window tucks itself away.
fn stand_in(g: &mut Guard, id: WindowId) {
    let wanted = g.on && g.choice().viewers == Viewers::Pages && !super::voice_mode::on();
    let Some(v) = g.windows.get(&id) else { return };
    if wanted && v.out {
        super::stand_in::show(
            v.hwnd,
            "Zrzur",
            &zrzur_i18n::t("Something private is open"),
            super::is_rtl(),
        );
    } else {
        super::stand_in::hide(v.hwnd);
    }
}

fn take_out(g: &mut Guard, id: WindowId) {
    stand_in(g, id);
    let able = hides(g.choice());
    let Some(v) = g.windows.get_mut(&id) else {
        return;
    };
    let done = able && apply(v.hwnd, true);
    if !done {
        // tried again with the next frame; the sign says it meanwhile
        v.out = false;
    }
    g.failed = !done;
}

/// First thing in every window's root, each frame: `shows` is what the page
/// itself holds. Popups and lists add theirs with [`private`].
pub fn begin(shows: &[Private], window: &mut Window) {
    let on = super::voice::streamer::on();
    let id = window.window_handle().window_id();
    let hwnd = win::hwnd_of(window);
    let (watch, no_button) = with(|g| {
        g.on = on;
        let choice = g.choice();
        let page = shows.iter().any(|p| choice.counts(p));
        let nothing = choice.viewers == Viewers::Nothing;
        let v = g.windows.entry(id).or_default();
        v.hwnd = hwnd;
        v.page = page;
        v.frames += 1;
        let fresh = v.frames == 1;
        let go = on && (page || nothing) && v.mark();
        if go {
            take_out(g, id);
        }
        stand_in(g, id);
        let no_button = fresh && on && nothing && g.choice().taskbar;
        #[cfg(target_os = "macos")]
        if fresh {
            drop(super::hide_all::thread());
        }
        (
            g.windows
                .get_mut(&id)
                .is_some_and(|v| v.out && !std::mem::replace(&mut v.watching, true)),
            no_button,
        )
    });
    if no_button {
        // (a window opened meanwhile) once it is there for the taskbar
        window.on_next_frame(|_, _| taskbar());
    }
    if watch {
        window.on_next_frame(presented);
    }
}

/// `what` is about to be drawn in this window (call it while rendering)
pub fn private(what: Private, window: &mut Window) {
    let id = window.window_handle().window_id();
    let (fresh, watch) = with(|g| {
        if !g.on || !g.choice().counts(&what) {
            return (false, false);
        }
        let Some(v) = g.windows.get_mut(&id) else {
            return (false, false);
        };
        let fresh = v.mark();
        if fresh {
            take_out(g, id);
        }
        (
            fresh,
            g.windows
                .get_mut(&id)
                .is_some_and(|v| v.out && !std::mem::replace(&mut v.watching, true)),
        )
    });
    if watch {
        window.on_next_frame(presented);
    }
    if fresh {
        // the sign was drawn before this was known
        window.on_next_frame(|window, _| window.refresh());
    }
}

fn presented(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let turn = with(|g| {
        let always = g.always();
        g.windows.get_mut(&id).and_then(|v| v.presented(always))
    });
    let Some(turn) = turn else { return };
    let handle = window.window_handle();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor().timer(LINGER).await;
        let _ = handle.update(cx, |_, window, _| {
            let back = with(|g| {
                g.windows
                    .get_mut(&id)
                    .and_then(|v| v.over(turn).then_some(v.hwnd))
            });
            if let Some(hwnd) = back {
                apply(hwnd, false);
                super::stand_in::hide(hwnd);
                window.refresh();
            }
        });
    })
    .detach();
}

/// Every window out now, back by the usual rule: something about the rules
/// changed and what is on screen was drawn by the old ones
fn cover_all(cx: &mut App) {
    with(|g| {
        g.on = super::voice::streamer::on();
        everything(g);
        if g.on {
            let ids: Vec<WindowId> = g
                .windows
                .iter_mut()
                .filter_map(|(id, v)| v.cover().then_some(*id))
                .collect();
            for id in ids {
                take_out(g, id);
            }
        }
    });
    taskbar();
    if let Some(controls) = crate::controls::get(cx) {
        controls.read(cx).again();
    }
    cx.refresh_windows();
}

/// Nothing of Zrzur: also what no page draws, or all of that back
fn everything(g: &mut Guard) {
    let on = g.always();
    let own: Vec<isize> = g.windows.values().map(|v| v.hwnd).collect();
    super::hide_all::set(on, &own);
}

/// The taskbar's side of it. Not inside [`with`]: the taskbar is another
/// process, and while it answers this one may draw.
fn taskbar() {
    let (on, no_button, own) = with(|g| {
        (
            g.always(),
            g.choice().taskbar,
            g.windows.values().map(|v| v.hwnd).collect::<Vec<_>>(),
        )
    });
    crate::parity::taskbar::hide(on);
    for h in own {
        crate::parity::taskbar::button(h, !(on && no_button));
    }
}

/// Before the first window opens: it must not be seen for a moment either
pub fn early() {
    // (tests) on since the last time, without writing it down
    #[cfg(debug_assertions)]
    if std::env::var_os("ZRZUR_CAST_START").is_some() {
        keep(|s| s.set_streamer_mode(true));
    }
    with(|g| {
        g.on = super::voice::streamer::on();
        if g.always() {
            super::hide_all::set(true, &[]);
        }
    });
}

/// The main window came back from the tray: Windows gives it its button again
pub fn shown_again() {
    if with(|g| g.always() && g.choice().taskbar) {
        taskbar();
    }
}

/// Recovery words on screen: this window stays out, streamer mode or not
pub fn hold(on: bool, window: &mut Window) {
    let id = window.window_handle().window_id();
    let hwnd = win::hwnd_of(window);
    with(|g| {
        let v = g.windows.entry(id).or_default();
        v.hwnd = hwnd;
        v.held = on;
        if on && v.mark() {
            take_out(g, id);
        }
    });
}

/// The end of [`hold`] where the window is not at hand. The next frame
/// brings it back.
pub fn release(id: WindowId) {
    with(|g| {
        if let Some(v) = g.windows.get_mut(&id) {
            v.held = false;
        }
    });
}

/// Names on the page are replaced: only while the system cannot hide windows
pub fn masked() -> bool {
    super::voice::streamer::on() && !with(|g| hides(g.choice()))
}

/// A reminder's words are on screen until its message goes
pub fn reminder_shown(id: u64) {
    with(|g| g.reminder = Some(id));
}

/// The page in this window is private (a video opened from it is too)
pub fn page_private(window: &Window) -> bool {
    let id = window.window_handle().window_id();
    with(|g| g.windows.get(&id).is_some_and(|v| v.page))
}

/// A window of this app (the share picker lists them)
pub fn own_window(id: u64) -> bool {
    with(|g| g.windows.values().any(|v| v.hwnd as u64 == id))
}

/// What the sign says about this window
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// viewers do not see it
    Out,
    /// viewers see it, nothing private on it
    Seen,
    /// Windows cannot or would not hide it
    Bare,
}

pub fn sign(window: &Window) -> Sign {
    let id = window.window_handle().window_id();
    with(|g| {
        if !hides(g.choice()) || g.failed {
            Sign::Bare
        } else if g.windows.get(&id).is_some_and(|v| v.out) {
            Sign::Out
        } else {
            Sign::Seen
        }
    })
}

// ------------------------------------------------------------- the app's own

/// What the main window shows this frame
pub fn main_window(s: &AppState, window: &mut Window, cx: &App) {
    // without our title bar there is no eye in it: the title says it
    if !crate::desktop::started().custom_frame {
        let on = super::voice::streamer::on();
        if with(|g| std::mem::replace(&mut g.titled, on)) != on {
            let title = if on {
                format!("Zrzur · {}", zrzur_i18n::t("Streamer mode"))
            } else {
                "Zrzur".into()
            };
            window.set_window_title(&title);
        }
    }
    let mut shows = Vec::with_capacity(3);
    match &s.settings {
        _ if s.phase == crate::state::Phase::SignedOut => shows.push(Private::Details),
        Some(SettingsTarget::Server { server, .. }) => {
            shows.extend([Private::Details, Private::Server(server.clone())])
        }
        Some(SettingsTarget::Channel { channel, .. }) => {
            shows.extend([Private::Details, of_channel(&s.store, channel)])
        }
        Some(SettingsTarget::User(_)) => shows.push(Private::Details),
        // Zrzur Voice shows voice rooms and the call, not the page behind it
        None if super::voice_mode::on() => {}
        None => shows.extend(of_route(&s.route)),
    }
    shows.extend(call(s, cx));
    if names_beside(s) {
        shows.push(Private::Names);
    }
    if with(|g| g.reminder).is_some_and(|id| super::kit::snackbar::Snackbars::holds(id, cx)) {
        shows.push(Private::Inbox);
    }
    begin(&shows, window);
}

/// The server bar shows an unread conversation, or a tab names one
fn names_beside(s: &AppState) -> bool {
    if s.settings.is_some() || super::voice_mode::on() || s.phase == crate::state::Phase::SignedOut
    {
        return false;
    }
    let unread = s.store.conversations().into_iter().any(|c| match c {
        v0::Channel::DirectMessage { id, .. } | v0::Channel::Group { id, .. } => {
            s.store.is_unread(id)
        }
        _ => false,
    });
    unread
        || super::tabs::tabs()
            .is_some_and(|t| t.tabs.iter().any(|tab| matches!(super::tabs::path_route(zrzur_logic::state::tabs_logic::tab_path(tab)), Route::Conversation(_))))
        // the tall layout names the conversations wherever no server is open
        || (super::screen_parts::on_for(&s.route) && s.current_server().is_none())
}

/// The call you are in, or one that rings
pub fn call(s: &AppState, cx: &App) -> Option<Private> {
    if crate::voice::get(cx).is_some_and(|v| !v.read(cx).session.rings.is_empty()) {
        return Some(Private::Conversations);
    }
    crate::voice::current_channel(cx).map(|c| of_channel(&s.store, &c))
}

/// What the page at `path` shows, for a page beside another or in a window
/// of its own. It brings no list of conversations with it.
pub fn place(path: &str) -> Option<Private> {
    match super::tabs::path_route(path) {
        Route::Teams | Route::Leagues { .. } | Route::Browse { .. } | Route::MyEvents => None,
        route => of_route(&route),
    }
}

/// What a notification about `channel` may say now
pub fn notice(store: &zrzur_core::store::Store, channel: &str) -> Notice {
    let on = super::voice::streamer::on();
    with(|g| notice_rule(on, g.choice(), &of_channel(store, channel)))
}

/// May a notification with the person's own words (a reminder) be shown?
pub fn notice_own() -> Notice {
    let on = super::voice::streamer::on();
    with(|g| notice_rule(on, g.choice(), &Private::Inbox))
}

// ------------------------------------------------------------------ on, off

pub fn choice() -> Choice {
    with(|g| g.choice().clone())
}

/// A choice changed: kept, and in force at once
pub fn change(f: impl FnOnce(&mut Choice), cx: &mut App) {
    let mut c = crate::desktop::current();
    f(&mut c.streaming);
    crate::desktop::keep(&c);
    with(|g| g.choice = Some(c.streaming));
    cover_all(cx);
    look(cx);
    reasons(cx);
}

/// Into the settings store; a test run in the person's data folder
/// (`keep_place`) only changes this run
fn keep(f: impl FnOnce(&mut zrzur_logic::state::settings::Settings)) {
    let mut stores = crate::logic::stores().lock();
    if crate::state::keep_place() {
        f(&mut stores.settings);
    } else {
        stores.update("settings", |s| f(&mut s.settings));
    }
}

/// "Turn on while sharing your screen"
pub fn on_share() -> bool {
    crate::logic::stores().lock().settings.streamer_on_share == Some(true)
}

pub fn toggle_on_share(cx: &mut App) {
    let on = on_share();
    keep(|s| {
        s.set_bool("privacy:streamer_on_share", !on);
    });
    reasons(cx);
    cx.refresh_windows();
}

/// By hand: the button, the sign, the settings, a key
pub fn toggle(cx: &mut App) {
    let on = super::voice::streamer::on();
    log::info!("[streamer mode] {} by hand", if on { "off" } else { "on" });
    keep(|s| s.set_streamer_mode(!on));
    cover_all(cx);
    crate::desktop::tray::refresh();
}

/// By the key: in a game nothing of Zrzur may be in sight, so it is heard
pub fn toggle_by_key(cx: &mut App) {
    toggle(cx);
    if cx.active_window().is_none() {
        use zrzur_logic::state::sounds::SoundKey;
        let sound = if super::voice::streamer::on() {
            SoundKey::StreamStart
        } else {
            SoundKey::StreamEnd
        };
        crate::logic::sounds::play(sound, false, cx);
    }
}

/// Your screen share begins (before its first picture) or ended
pub fn sharing(on: bool, cx: &mut App) {
    with(|g| g.sharing = on);
    reasons(cx);
}

/// A reason to be on by itself began or ended
fn reasons(cx: &mut App) {
    let (mode, automatic, on_share) = {
        let s = crate::logic::stores().lock();
        (
            s.settings.streamer_mode(),
            s.settings.streamer_by_share == Some(true),
            s.settings.streamer_on_share == Some(true),
        )
    };
    let to = with(|g| {
        let programs = g.choice().programs;
        let now = (g.sharing && on_share) || (g.program && programs);
        let was = std::mem::replace(&mut g.reason, now);
        follow(mode, automatic, was, now)
    });
    if let Some(on) = to {
        log::info!(
            "[streamer mode] {} by itself",
            if on { "on" } else { "off" }
        );
        keep(|s| {
            s.set_streamer_mode(on);
            // (streamerShare.ts BY_SHARE) not by hand: it goes off by itself
            s.streamer_by_share = Some(on);
        });
        cover_all(cx);
        crate::desktop::tray::refresh();
    }
}

/// Once, with the main window
pub fn start(cx: &mut App) {
    cx.on_window_closed(|_, id| {
        if let Some(v) = with(|g| g.windows.remove(&id)) {
            super::stand_in::hide(v.hwnd);
        }
    })
    .detach();
    with(everything);
    taskbar();
    look(cx);
}

/// Looks for streaming programs while that is chosen; else nothing runs
fn look(cx: &mut App) {
    let want = with(|g| g.choice().programs) && cfg!(windows);
    if !want {
        with(|g| {
            g.look = None;
            g.program = false;
        });
        return;
    }
    if with(|g| g.look.is_some()) {
        return;
    }
    let task = cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        loop {
            let running = cx
                .background_executor()
                .spawn(async { crate::overlay::activity::running(&PROGRAMS) })
                .await;
            if with(|g| std::mem::replace(&mut g.program, running) != running) {
                cx.update(reasons);
            }
            cx.background_executor().timer(LOOK).await;
        }
    });
    with(|g| g.look = Some(task));
}

/// `cast on|off|pages|nothing|taskbar|programs|server <id>|key <bind> <times>`
#[cfg(debug_assertions)]
pub fn dev(arg: &str, cx: &mut App) {
    let (name, rest) = arg.trim().split_once(' ').unwrap_or((arg.trim(), ""));
    match name {
        "on" | "off" => {
            if super::voice::streamer::on() != (name == "on") {
                toggle(cx);
            }
        }
        "pages" => change(|c| c.viewers = Viewers::Pages, cx),
        "nothing" => change(|c| c.viewers = Viewers::Nothing, cx),
        "taskbar" => change(|c| c.taskbar = !c.taskbar, cx),
        "programs" => change(|c| c.programs = !c.programs, cx),
        "server" => change(|c| c.servers = vec![rest.to_owned()], cx),
        // the system's own windows, for a look at what a capture sees of them
        "dialog" => {
            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            cx.spawn(async move |_: &mut gpui::AsyncApp| drop(rx.await))
                .detach();
        }
        "menu" => crate::desktop::tray::dev_menu(rest),
        "key" => {
            let (key, times) = rest.split_once(' ').unwrap_or((rest, "1"));
            let mut c = crate::desktop::current();
            c.voice_keys.hide = Some(super::voice_switch::Presses {
                key: key.into(),
                times: times.parse().unwrap_or(1),
            });
            crate::desktop::keep(&c);
            log::warn!("cast key refused: {:?}", super::voice_switch::listen());
        }
        _ => {}
    }
    log::warn!(
        "cast {arg}: mode {}, {:?}",
        super::voice::streamer::on(),
        with(|g| g
            .windows
            .values()
            .map(|v| (v.out, v.page))
            .collect::<Vec<_>>())
    );
}

/// (tests) a mark in the corner of the frame itself: red on a private page,
/// green on any other, so a capture can tell which frame it caught
#[cfg(debug_assertions)]
pub fn test_mark(window: &Window) -> Option<gpui::AnyElement> {
    use gpui::{IntoElement as _, Styled as _};
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ASKED.get_or_init(|| std::env::var_os("ZRZUR_CAST_MARK").is_some()) {
        return None;
    }
    let colour = if page_private(window) {
        0xff0000
    } else {
        0x00ff00
    };
    Some(
        gpui::deferred(
            gpui::div()
                .absolute()
                .bottom_0()
                .left(gpui::px(40.))
                .size(gpui::px(24.))
                .bg(gpui::rgb(colour)),
        )
        .with_priority(3000)
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_counts_is_the_persons_choice() {
        let mut c = Choice::default();
        assert!(
            c.counts(&Private::Conversations)
                && c.counts(&Private::Inbox)
                && c.counts(&Private::Details)
        );
        assert!(!c.counts(&Private::Server("a".into())));
        assert!(c.counts(&Private::Names));
        c.names = false;
        c.inbox = false;
        c.details = false;
        c.servers = vec!["a".into()];
        assert!(
            c.counts(&Private::Conversations)
                && !c.counts(&Private::Inbox)
                && !c.counts(&Private::Details)
                && !c.counts(&Private::Names)
        );
        assert!(c.counts(&Private::Server("a".into())) && !c.counts(&Private::Server("b".into())));
    }

    #[test]
    fn all_of_zrzur_is_hidden_unless_someone_chose_otherwise() {
        assert_eq!(Choice::default().viewers, Viewers::Nothing);
        // what test builds wrote for everyone is no choice
        let old: Choice = serde_json::from_str(r#"{"viewers":"pages","quiet":true}"#).unwrap();
        assert_eq!((old.viewers, old.quiet), (Viewers::Nothing, true));
        let chosen = Choice {
            viewers: Viewers::Pages,
            ..Choice::default()
        };
        let kept: Choice = serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
        assert_eq!(kept, chosen);
        // an older Windows can hide all of it (black), not single pages
        assert_eq!(hides(&Choice::default()), cfg!(windows));
        assert_eq!(hides(&chosen), supported());
    }

    #[test]
    fn pages_and_what_they_show() {
        assert_eq!(
            of_route(&Route::Conversation("d".into())),
            Some(Private::Conversations)
        );
        assert_eq!(of_route(&Route::Friends), Some(Private::Conversations));
        // the list of conversations stands beside them
        assert_eq!(of_route(&Route::Home), Some(Private::Conversations));
        assert_eq!(of_route(&Route::Teams), Some(Private::Conversations));
        assert_eq!(of_route(&Route::Discover), None);
        assert_eq!(
            of_route(&Route::Channel {
                server: "s".into(),
                channel: "c".into()
            }),
            Some(Private::Server("s".into()))
        );
        // in a window of its own there is no list
        assert_eq!(place("/teams"), None);
        assert_eq!(place("/channel/d"), Some(Private::Conversations));
    }

    #[test]
    fn a_private_frame_takes_the_window_out_before_it_shows() {
        let mut v = Veil {
            frames: 1,
            ..Default::default()
        };
        assert!(v.mark());
        assert!(v.out);
        // more of it: nothing to do
        assert!(!v.mark());
        // that frame was presented: still private
        assert_eq!(v.presented(false), None);
        // a clean one was: back when the linger is over
        v.frames += 1;
        let turn = v.presented(false).unwrap();
        assert!(v.out);
        assert!(v.over(turn));
        assert!(!v.out);
    }

    #[test]
    fn a_private_page_again_during_the_linger_stays_out() {
        let mut v = Veil {
            frames: 1,
            ..Default::default()
        };
        v.mark();
        v.presented(false);
        let turn = v.presented(false).unwrap();
        // one timer is enough for several clean frames
        assert_eq!(v.presented(false), None);
        v.mark();
        assert!(!v.over(turn));
        assert!(v.out);
        v.presented(false);
        let turn = v.presented(false).unwrap();
        assert!(v.over(turn));
    }

    #[test]
    fn turned_on_waits_for_a_frame_drawn_by_the_new_rules() {
        let mut v = Veil {
            frames: 5,
            ..Default::default()
        };
        assert!(v.cover());
        // the frame of before
        assert_eq!(v.presented(false), None);
        assert!(v.out);
        v.frames += 1;
        let turn = v.presented(false).unwrap();
        assert!(v.over(turn));
    }

    #[test]
    fn nothing_of_zrzur_and_recovery_words_never_come_back() {
        let mut v = Veil {
            frames: 1,
            ..Default::default()
        };
        v.mark();
        v.presented(true);
        assert_eq!(v.presented(true), None);
        v.held = true;
        assert_eq!(v.presented(false), None);
        v.held = false;
        let turn = v.presented(false).unwrap();
        v.held = true;
        assert!(!v.over(turn));
    }

    #[test]
    fn automatic_goes_off_by_itself_and_by_hand_does_not() {
        assert_eq!(follow(false, false, false, true), Some(true));
        assert_eq!(follow(true, true, true, false), Some(false));
        // it was on by hand already
        assert_eq!(follow(true, false, false, true), None);
        assert_eq!(follow(true, false, true, false), None);
        // turned off by hand meanwhile
        assert_eq!(follow(false, false, true, true), None);
        assert_eq!(follow(false, false, true, false), None);
    }

    #[test]
    fn notifications_say_no_more_than_the_window() {
        let mut c = Choice {
            viewers: Viewers::Pages,
            ..Choice::default()
        };
        let (dm, server) = (Private::Conversations, Private::Server("s".into()));
        assert_eq!(notice_rule(false, &c, &dm), Notice::Full);
        assert_eq!(notice_rule(true, &c, &dm), Notice::Bare);
        assert_eq!(notice_rule(true, &c, &server), Notice::Full);
        c.servers.push("s".into());
        assert_eq!(notice_rule(true, &c, &server), Notice::Bare);
        c.quiet = true;
        assert_eq!(notice_rule(true, &c, &server), Notice::None);
        c.quiet = false;
        c.viewers = Viewers::Nothing;
        assert_eq!(notice_rule(true, &c, &dm), Notice::None);
    }
}

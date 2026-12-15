//! (lane setx) The voice choices of [`super::voice_prefs`] put to work, as
//! the web's `rtc/gameKeysWiring.ts`, `talkGate.ts` and `VoiceProcessor`
//! `gateConfig()` do:
//! - input mode push to talk: the microphone sends only while the talk key
//!   is held, plus the release delay (`pttReleaseDelay`);
//! - manual sensitivity: [`zrzur_voice::Shared::set_threshold`];
//! - keys in games: a global keyboard and mouse hook
//!   ([`zrzur_voice::keys`]) only while you are in a call (or testing the
//!   keys) and "Keys work in games" is on: talk, push to mute, mute or
//!   unmute, deafen or undeafen.
//!
//! [`start`] runs once after sign-in; it checks ten times a second whether
//! anything changed (cheap: a few comparisons) and applies it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::{App, AsyncApp, Entity, Global};
use parking_lot::Mutex;
use zrzur_voice::keys::{self, Bind, KeyHook};

use super::voice_prefs;
use crate::state::AppState;

/// The four actions, in the web's order.
pub const ACTIONS: [&str; 4] = ["talk", "mute", "toggleMute", "toggleDeafen"];

/// Where a key was heard during the test: in another window or only here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heard {
    Away,
    Here,
}

struct Live {
    hook: Option<KeyHook>,
    /// the binds the hook listens for now
    hooked: Vec<(String, String)>,
    /// `None` nothing tried, `Some(Err)` the hook could not start
    status: Option<Result<(), String>>,
    testing: bool,
    heard: BTreeMap<String, Heard>,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    hook: None,
    hooked: Vec::new(),
    status: None,
    testing: false,
    heard: BTreeMap::new(),
});

struct Started;
impl Global for Started {}

/// `activeBinds`: mute, toggleMute, toggleDeafen always; talk only with
/// push to talk (its own bind, else the push-to-talk key of Keybinds).
pub fn active_binds(prefs: &voice_prefs::VoicePrefs, ptt: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for action in ["mute", "toggleMute", "toggleDeafen"] {
        if let Some(b) = prefs.game_binds.get(action).filter(|b| Bind::parse(b).is_some()) {
            out.push((action.into(), b.clone()));
        }
    }
    if ptt {
        let talk = prefs
            .game_binds
            .get("talk")
            .filter(|b| Bind::parse(b).is_some())
            .cloned()
            .or_else(|| crate::logic::stores().lock().keybinds.ptt_key().filter(|k| Bind::parse(k).is_some()).map(str::to_owned));
        if let Some(t) = talk.filter(|t| !out.iter().any(|(_, b)| b == t)) {
            out.push(("talk".into(), t));
        }
    }
    out
}

/// The hook's state for the Keys in games page: `None` not listening,
/// `Some(Ok)` listening now, `Some(Err(detail))` it could not start.
pub fn status() -> Option<Result<(), String>> {
    let live = LIVE.lock();
    if live.hook.is_some() { Some(Ok(())) } else { live.status.clone().filter(|s| s.is_err()) }
}

/// "Test your keys": listen even outside a call, and note what is heard.
pub fn set_testing(on: bool) {
    let mut live = LIVE.lock();
    live.testing = on;
    live.heard.clear();
}

pub fn testing() -> bool {
    LIVE.lock().testing
}

pub fn heard(action: &str) -> Option<Heard> {
    LIVE.lock().heard.get(action).copied()
}

enum Event {
    ToggleMute,
    ToggleDeafen,
}

/// Starts applying the voice choices (once; later calls do nothing).
pub fn start(state: &Entity<AppState>, cx: &mut App) {
    if cx.has_global::<Started>() {
        return;
    }
    cx.set_global(Started);
    let state = state.clone();
    let (tx, rx) = std::sync::mpsc::channel::<Event>();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut last: Option<(bool, u32, Option<i32>)> = None;
        loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            cx.update(|cx| {
                tick(&mut last, &tx, cx);
                while let Ok(ev) = rx.try_recv() {
                    match ev {
                        Event::ToggleMute => crate::voice::toggle_mute(&state, cx),
                        Event::ToggleDeafen => crate::voice::toggle_deafen(&state, cx),
                    }
                }
            });
        }
    })
    .detach();
}

fn tick(last: &mut Option<(bool, u32, Option<i32>)>, tx: &std::sync::mpsc::Sender<Event>, cx: &mut App) {
    let Some(voice) = crate::voice::get(cx) else { return };
    let shared = voice.read(cx).shared();
    let in_call = crate::voice::current_channel(cx).is_some();
    let prefs = voice_prefs::get();
    let ptt = prefs.input_mode == "ptt";
    // the microphone: push to talk and the manual threshold
    let threshold = (!prefs.input_sensitivity_auto).then_some(prefs.input_threshold);
    let now = (ptt, prefs.ptt_release_delay, threshold.map(|t| (t * 10.) as i32));
    if *last != Some(now) {
        shared.set_push_to_talk(ptt, prefs.ptt_release_delay);
        shared.set_threshold(threshold);
        *last = Some(now);
    }
    // the hook: only in a call (or the test), only with "Keys work in games"
    let mut live = LIVE.lock();
    let wanted = if prefs.game_keys && (in_call || live.testing) { active_binds(&prefs, ptt || live.testing) } else { vec![] };
    if wanted == live.hooked && (live.hook.is_some() || wanted.is_empty() || live.status.as_ref().is_some_and(|s| s.is_err())) {
        return;
    }
    // stop the old hook first (it lets go of held keys)
    live.hook = None;
    live.hooked = wanted.clone();
    if wanted.is_empty() {
        live.status = None;
        shared.set_talk_key(false);
        shared.mute_held.store(false, Ordering::Relaxed);
        return;
    }
    let binds: Vec<(String, Bind)> = wanted.iter().filter_map(|(a, b)| Bind::parse(b).map(|b| (a.clone(), b))).collect();
    let tx = tx.clone();
    let sh: Arc<zrzur_voice::Shared> = shared.clone();
    let on = move |action: &str, down: bool, away: bool| {
        if down && let Some(mut live) = LIVE.try_lock() && live.testing {
            let mark = if away { Heard::Away } else { Heard::Here };
            // once heard in another window, that stays
            let e = live.heard.entry(action.to_owned()).or_insert(mark);
            if mark == Heard::Away {
                *e = Heard::Away;
            }
        }
        match action {
            "talk" => sh.set_talk_key(down),
            "mute" => sh.mute_held.store(down, Ordering::Relaxed),
            "toggleMute" if down => {
                let _ = tx.send(Event::ToggleMute);
            }
            "toggleDeafen" if down => {
                let _ = tx.send(Event::ToggleDeafen);
            }
            _ => {}
        }
    };
    // the hook's own drop takes LIVE: start it outside the lock
    drop(live);
    let result = keys::start(binds, on);
    let mut live = LIVE.lock();
    match result {
        Ok(hook) => {
            live.hook = Some(hook);
            live.status = Some(Ok(()));
        }
        Err(e) => {
            log::warn!("game keys: {e}");
            live.status = Some(Err(e.to_string()));
        }
    }
}

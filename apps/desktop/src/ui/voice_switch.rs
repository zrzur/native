//! Keys that work everywhere, in a game too, to go between the whole Zrzur
//! and Zrzur Voice, to show or hide the voice window, and to hide what is
//! private from viewers (`ui/stream_privacy.rs`) (Maher 2026-12-23).
//! The person picks the key and how many presses it takes: one, two or
//! three. None is set until then.
//!
//! The system hands over only the chosen key (`RegisterHotKey`, as the
//! overlay's): nothing else that is typed is seen, and there is no keyboard
//! hook for a game to mind. The key is then ours: a game does not get it.

use std::cell::RefCell;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{AnyWindowHandle, App, Entity};
use serde::{Deserialize, Serialize};

use super::{voice_edge, voice_mode};
use crate::overlay::win::{HotKey, KeyBind};
use crate::state::AppState;

pub const SUPPORTED: bool = cfg!(windows);
/// Two presses farther apart than this are two single ones
const GAP: Duration = Duration::from_millis(350);
pub const MOST: u8 = 3;

/// A key and its presses: "Ctrl+Shift+KeyV" twice
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presses {
    pub key: String,
    pub times: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    /// the whole Zrzur ↔ Zrzur Voice
    pub switch: Option<Presses>,
    /// the voice window out ↔ its arrow
    pub show: Option<Presses>,
    /// streamer mode on ↔ off
    pub hide: Option<Presses>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Switch,
    Show,
    Hide,
}

impl Keys {
    pub fn get(&self, action: Action) -> Option<&Presses> {
        match action {
            Action::Switch => self.switch.as_ref(),
            Action::Show => self.show.as_ref(),
            Action::Hide => self.hide.as_ref(),
        }
    }

    pub fn set(&mut self, action: Action, to: Option<Presses>) {
        match action {
            Action::Switch => self.switch = to,
            Action::Show => self.show = to,
            Action::Hide => self.hide = to,
        }
    }

    fn all(&self) -> impl Iterator<Item = (Action, &Presses)> {
        [Action::Switch, Action::Show, Action::Hide]
            .into_iter()
            .filter_map(|a| self.get(a).map(|p| (a, p)))
    }

    /// Another action has this very key and number of presses
    pub fn clash(&self, action: Action, p: &Presses) -> bool {
        self.all().any(|(a, o)| a != action && o == p)
    }

    /// A number of presses `key` can still take for `action`
    pub fn free_times(&self, action: Action, key: &str, wish: u8) -> u8 {
        let free = |n: &u8| {
            !self.clash(
                action,
                &Presses {
                    key: key.into(),
                    times: *n,
                },
            )
        };
        Some(wish)
            .filter(free)
            .or_else(|| (1..=MOST).find(free))
            .unwrap_or(1)
    }
}

/// Can the whole computer give this key up? Alone only keys that neither
/// type nor edit; anything else needs Alt or Ctrl+Shift, so that copying,
/// writing and the like keep working in every program.
pub fn allowed(code: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
    if zrzur_voice::keys::vk_of(code).is_none() || (alt && matches!(code, "Tab" | "F4" | "Space")) {
        return false;
    }
    let alone = code == "Insert"
        || code
            .strip_prefix('F')
            .is_some_and(|n| n.parse::<u8>().is_ok());
    alone || (alt && !matches!(code, "Enter" | "ArrowLeft" | "ArrowRight")) || (ctrl && shift)
}

fn bind(text: &str) -> Option<KeyBind> {
    let b = zrzur_voice::keys::Bind::parse(text)?;
    if b.meta || !allowed(&b.code, b.ctrl, b.alt, b.shift) {
        return None;
    }
    Some(KeyBind {
        vk: zrzur_voice::keys::vk_of(&b.code)?,
        ctrl: b.ctrl,
        shift: b.shift,
        alt: b.alt,
    })
}

/// Counts the presses of one key after another
#[derive(Default)]
struct Counter {
    key: String,
    count: u8,
}

impl Counter {
    /// A press: the action to do now, when no more presses could mean
    /// another one
    fn press(&mut self, key: &str, keys: &Keys) -> Option<Action> {
        if self.key != key {
            *self = Counter {
                key: key.into(),
                count: 0,
            };
        }
        self.count += 1;
        let most = keys
            .all()
            .filter(|(_, p)| p.key == key)
            .map(|(_, p)| p.times)
            .max()
            .unwrap_or(0);
        if self.count >= most {
            self.end(keys)
        } else {
            None
        }
    }

    /// No further press came
    fn end(&mut self, keys: &Keys) -> Option<Action> {
        let Counter { key, count } = std::mem::take(self);
        keys.all()
            .find(|(_, p)| p.key == key && p.times == count)
            .map(|(a, _)| a)
    }

    fn waits(&self) -> bool {
        self.count > 0
    }
}

struct Running {
    tx: UnboundedSender<String>,
    hot: Vec<(String, HotKey)>,
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
}

/// `text`, and the key that does the same: "Open the whole Zrzur · F8 ×2"
pub fn hint(text: String, action: Action) -> String {
    match keys().get(action) {
        Some(p) => {
            let key = super::settings::key_name(&p.key);
            let times = if p.times > 1 {
                format!(" ×{}", p.times)
            } else {
                String::new()
            };
            format!("{text} · \u{2066}{key}{times}\u{2069}")
        }
        None => text,
    }
}

fn keys() -> Keys {
    let mut keys = crate::desktop::current().voice_keys;
    // Zrzur Voice turned off: its keys are the games' again
    if !voice_mode::wanted() {
        keys.switch = None;
        keys.show = None;
    }
    keys
}

/// Once, with the main window
pub fn start(window: AnyWindowHandle, state: Entity<AppState>, cx: &mut App) {
    if !SUPPORTED {
        return;
    }
    let (tx, mut rx) = unbounded::<String>();
    RUNNING.with(|r| *r.borrow_mut() = Some(Running { tx, hot: vec![] }));
    listen();
    // `keypress F8`, `keyset switch F8 2` (for this run only)
    #[cfg(debug_assertions)]
    cx.subscribe(&state, |_, ev: &crate::state::StateEvent, _| {
        let crate::state::StateEvent::Dev(d) = ev else {
            return;
        };
        match (
            d.name.as_str(),
            d.arg.split_whitespace().collect::<Vec<_>>().as_slice(),
        ) {
            ("keypress", [key]) => dev_press(key),
            ("keyset", [action, key, times]) => {
                let mut c = crate::desktop::current();
                let to = Presses {
                    key: key.to_string(),
                    times: times.parse().unwrap_or(1),
                };
                c.voice_keys.set(
                    if *action == "show" {
                        Action::Show
                    } else {
                        Action::Switch
                    },
                    Some(to),
                );
                crate::desktop::keep(&c);
                log::info!("[voice switch] refused: {:?}", listen());
            }
            _ => {}
        }
    })
    .detach();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let mut counter = Counter::default();
        loop {
            let press = if counter.waits() {
                let timer = cx.background_executor().timer(GAP);
                futures::pin_mut!(timer);
                match futures::future::select(rx.next(), timer).await {
                    futures::future::Either::Left((press, _)) => press.map(Some),
                    futures::future::Either::Right(_) => Some(None),
                }
            } else {
                rx.next().await.map(Some)
            };
            #[cfg(debug_assertions)]
            log::info!("[voice switch] press {press:?} after {}", counter.count);
            let action = match press {
                None => break,
                Some(Some(key)) => counter.press(&key, &keys()),
                Some(None) => counter.end(&keys()),
            };
            if let Some(action) = action {
                cx.update(|cx| run(action, window, &state, cx));
            }
        }
    })
    .detach();
}

/// Take the chosen keys from the system; the ones it would not give (another
/// program has them) come back.
pub fn listen() -> Vec<String> {
    let keys = keys();
    let mut refused = vec![];
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let Some(r) = r.as_mut() else { return };
        for (_, k) in r.hot.drain(..) {
            k.end();
        }
        for (_, p) in keys.all() {
            if r.hot.iter().any(|(k, _)| *k == p.key) || refused.contains(&p.key) {
                continue;
            }
            let (tx, name) = (r.tx.clone(), p.key.clone());
            match bind(&p.key)
                .and_then(|b| HotKey::start(b, move || drop(tx.unbounded_send(name.clone()))))
            {
                Some(hot) => r.hot.push((p.key.clone(), hot)),
                None => refused.push(p.key.clone()),
            }
        }
    });
    refused
}

/// While a new key is being chosen the old ones are let go, so they can be
/// pressed for it too
pub fn pause() {
    RUNNING.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            for (_, k) in r.hot.drain(..) {
                k.end();
            }
        }
    });
}

/// As if the key had been pressed (tests)
#[cfg(debug_assertions)]
pub fn dev_press(key: &str) {
    RUNNING.with(|r| {
        if let Some(r) = r.borrow().as_ref() {
            let _ = r.tx.unbounded_send(key.into());
        }
    });
}

fn run(action: Action, window: AnyWindowHandle, state: &Entity<AppState>, cx: &mut App) {
    let started = std::time::Instant::now();
    if action == Action::Hide {
        super::stream_privacy::toggle_by_key(cx);
        log::debug!(
            "[voice switch] {action:?} in {} ms",
            started.elapsed().as_millis()
        );
        return;
    }
    // the sign-in page has neither
    if state.read(cx).store.me.is_none() {
        return;
    }
    let mut front = false;
    let _ = window.update(cx, |_, window, cx| match (action, voice_mode::on()) {
        (Action::Switch, true) => {
            voice_mode::set(false, state, window, cx);
            front = true;
        }
        (Action::Show, true)
            if voice_edge::shown() == voice_edge::Shown::Out
                || (voice_edge::shown() == voice_edge::Shown::Free
                    && window.is_window_active()) =>
        {
            voice_edge::tuck(state, window, cx)
        }
        (Action::Show, true) => voice_edge::pull(window, cx),
        (Action::Hide, _) => {}
        // in a game: the voice window comes over it and the game keeps the
        // keyboard; in Zrzur it is an ordinary window
        (_, false) => {
            let game = !window.is_window_active();
            voice_mode::set(true, state, window, cx);
            if game {
                super::screens::monitors::show_quietly(crate::overlay::win::hwnd_of(window));
                voice_edge::pull(window, cx);
            }
        }
    });
    if front {
        crate::desktop::tray::show(window, cx);
    }
    log::info!(
        "[voice switch] {action:?} in {} ms",
        started.elapsed().as_millis()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(key: &str, times: u8) -> Option<Presses> {
        Some(Presses {
            key: key.into(),
            times,
        })
    }

    #[test]
    fn one_press_acts_at_once() {
        let keys = Keys {
            switch: p("F8", 1),
            show: p("F9", 1),
            ..Default::default()
        };
        let mut c = Counter::default();
        assert_eq!(c.press("F8", &keys), Some(Action::Switch));
        assert_eq!(c.press("F9", &keys), Some(Action::Show));
        assert!(!c.waits());
    }

    #[test]
    fn two_and_three_presses() {
        let keys = Keys {
            switch: p("F8", 3),
            show: p("F9", 2),
            ..Default::default()
        };
        let mut c = Counter::default();
        assert_eq!(c.press("F8", &keys), None);
        assert_eq!(c.press("F8", &keys), None);
        assert_eq!(c.press("F8", &keys), Some(Action::Switch));
        // too few, then the time is over: nothing, and the count starts again
        assert_eq!(c.press("F9", &keys), None);
        assert_eq!(c.end(&keys), None);
        assert_eq!(c.press("F9", &keys), None);
        assert_eq!(c.press("F9", &keys), Some(Action::Show));
    }

    #[test]
    fn one_key_for_both() {
        let keys = Keys {
            switch: p("F8", 2),
            show: p("F8", 1),
            ..Default::default()
        };
        let mut c = Counter::default();
        assert_eq!(c.press("F8", &keys), None);
        assert_eq!(c.end(&keys), Some(Action::Show));
        assert_eq!(c.press("F8", &keys), None);
        assert_eq!(c.press("F8", &keys), Some(Action::Switch));
        assert!(keys.clash(
            Action::Show,
            &Presses {
                key: "F8".into(),
                times: 2
            }
        ));
        assert_eq!(keys.free_times(Action::Show, "F8", 2), 1);
    }

    #[test]
    fn hiding_shares_a_key_by_its_presses() {
        let keys = Keys {
            switch: p("F8", 1),
            show: p("F8", 2),
            hide: p("F8", 3),
        };
        let mut c = Counter::default();
        assert_eq!(c.press("F8", &keys), None);
        assert_eq!(c.end(&keys), Some(Action::Switch));
        c.press("F8", &keys);
        c.press("F8", &keys);
        assert_eq!(c.press("F8", &keys), Some(Action::Hide));
        // nothing free: it says one, and the clash is seen
        assert!(keys.clash(
            Action::Hide,
            &Presses {
                key: "F8".into(),
                times: 1
            }
        ));
        // keys kept before there was a third action still load
        let old: Keys =
            serde_json::from_str(r#"{"switch":{"key":"F8","times":2},"show":null}"#).unwrap();
        assert_eq!((old.switch, old.hide), (p("F8", 2), None));
    }

    #[test]
    fn another_key_between_starts_again() {
        let keys = Keys {
            switch: p("F8", 2),
            show: p("F9", 2),
            ..Default::default()
        };
        let mut c = Counter::default();
        c.press("F8", &keys);
        assert_eq!(c.press("F9", &keys), None);
        assert_eq!(c.press("F8", &keys), None);
    }

    #[test]
    fn keys_everyone_needs_stay_free() {
        for (code, ctrl, alt, shift) in [
            ("KeyV", true, false, false),
            ("KeyV", false, false, true),
            ("Space", false, false, false),
            ("Tab", false, true, false),
            ("F4", false, true, false),
            ("Enter", false, false, false),
            ("Delete", false, false, false),
        ] {
            assert!(!allowed(code, ctrl, alt, shift), "{code}");
        }
        for (code, ctrl, alt, shift) in [
            ("F8", false, false, false),
            ("Insert", false, false, false),
            ("KeyV", false, true, false),
            ("KeyV", true, false, true),
        ] {
            assert!(allowed(code, ctrl, alt, shift), "{code}");
        }
        assert!(bind("Meta+F8").is_none());
        assert!(bind("Ctrl+Shift+KeyV").is_some_and(|b| b.ctrl && b.shift && b.vk == 0x56));
    }
}

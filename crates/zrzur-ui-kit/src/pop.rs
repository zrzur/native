//! (lane motion) A small "pop" for things that change live: a reaction chip
//! that appears or whose count changes, a toast-like hop (Maher,
//! 2026-12-15: "reactions add/remove with a small pop"). The web has no
//! such keyframe (Reactions.tsx only eases colours); GPUI 0.3 cannot scale
//! a div (K29), so the pop is a fade from .35 and a 4 px hop on the bouncy
//! curve (cubic-bezier(0.3, 1.45, 0.55, 1)), 220 ms.
//!
//! It plays only for a LIVE change: the first draw of a group (a message
//! scrolled into view, a channel opened) records what is there without a
//! pop, and a pop older than 400 ms is never replayed when its row is
//! drawn again. Still under app or device reduced motion.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{AnyElement, ElementId, IntoElement, ParentElement as _, Styled, div, px};

use super::presence::{Curve, css_once, css_still};

const MS: u64 = 220;
/// a group drawn for the first time this recently counts as "already there"
const FIRST: Duration = Duration::from_millis(300);
/// a pop is drawn only this long after the change
const FRESH: Duration = Duration::from_millis(400);

#[derive(Default)]
struct Seen {
    groups: HashMap<String, Instant>,
    /// (group, key) → (value, pop round, changed at)
    values: HashMap<(String, String), (u64, u32, Option<Instant>)>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::new(Seen::default());
}

/// Wraps `e`; pops it when `(group, key)` is new in an already-drawn group,
/// or its `value` changed since the last draw.
pub fn live_pop(e: impl IntoElement, group: &str, key: &str, value: u64) -> AnyElement {
    let now = Instant::now();
    let (round, at) = change(group, key, value, now);
    let wrap = div().flex_none().child(e);
    let fresh = at.is_some_and(|at| {
        now.duration_since(at)
            < Duration::from_millis(super::motion::slow(FRESH.as_millis() as u64))
    });
    if !fresh || css_still() {
        return wrap.into_any_element();
    }
    css_once(
        wrap,
        ElementId::Name(format!("pop:{group}:{key}:{round}").into()),
        MS,
        Curve::Bouncy,
        |d, t| {
            d.opacity(0.35 + 0.65 * t.clamp(0., 1.))
                .relative()
                .top(px(4. * (1. - t)))
        },
    )
}

/// Wraps `e`; when `(group, key)` is new in an already-drawn group (someone
/// joins a call), it fades in and settles from 8 px below with a slight
/// spring, 240 ms (a voice tile joining).
pub fn live_enter(e: impl IntoElement, group: &str, key: &str) -> AnyElement {
    if GHOST.with(std::cell::Cell::get) {
        return div().flex_none().child(e).into_any_element();
    }
    let now = Instant::now();
    // someone who was away (not drawn for a second while the group was)
    // and is back counts as joining again
    let back = DRAWN.with(|d| {
        let mut d = d.borrow_mut();
        // the group's view: (shown since, last drawn); a view shown again
        // after a second away starts over, and its first 300 ms count as
        // "already there" (nobody joins on opening the call)
        let gk = format!("{group}\u{1e}");
        let since = match (d.get(&gk).copied(), d.get(group).copied()) {
            (Some(since), Some(last)) if now.duration_since(last) < Duration::from_secs(1) => since,
            _ => now,
        };
        let group_live = now.duration_since(since) > Duration::from_millis(300);
        let k = format!("{group}\u{1f}{key}");
        let away = d
            .get(&k)
            .is_none_or(|at| now.duration_since(*at) > Duration::from_secs(1));
        d.insert(gk, since);
        d.insert(group.to_owned(), now);
        d.insert(k, now);
        if d.len() > 4_000 {
            d.retain(|_, at| now.duration_since(*at) < Duration::from_secs(60));
        }
        (group_live, group_live && away)
    });
    let (group_live, back) = back;
    if back {
        forget(group, key);
    }
    if !group_live {
        // already there when the view opened: known, no entrance
        SEEN.with(|s| {
            let mut s = s.borrow_mut();
            s.groups.entry(group.to_owned()).or_insert(now);
            let e = s
                .values
                .entry((group.to_owned(), key.to_owned()))
                .or_insert((0, 0, None));
            e.2 = None;
        });
        return div().flex_none().child(e).into_any_element();
    }
    let (round, at) = change(group, key, 0, now);
    let wrap = div().flex_none().child(e);
    let fresh = at.is_some_and(|at| {
        now.duration_since(at)
            < Duration::from_millis(super::motion::slow(FRESH.as_millis() as u64))
    });
    if !fresh || css_still() {
        return wrap.into_any_element();
    }
    css_once(
        wrap,
        ElementId::Name(format!("enter:{group}:{key}:{round}").into()),
        240,
        Curve::Bezier(0.34, 1.32, 0.64, 1.),
        |d, t| d.opacity(t.clamp(0., 1.)).relative().top(px(8. * (1. - t))),
    )
}

/// Records `value` for `(group, key)`: (pop round, when it last changed live).
fn change(group: &str, key: &str, value: u64, now: Instant) -> (u32, Option<Instant>) {
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if s.values.len() > 20_000 {
            *s = Seen::default();
        }
        let first = *s.groups.entry(group.to_owned()).or_insert(now);
        let initial = now.duration_since(first) < FIRST;
        let k = (group.to_owned(), key.to_owned());
        match s.values.get_mut(&k) {
            Some((v, round, at)) => {
                if *v != value {
                    *v = value;
                    *round += 1;
                    *at = Some(now);
                }
                (*round, *at)
            }
            None => {
                let at = (!initial).then_some(now);
                s.values.insert(k, (value, u32::from(!initial), at));
                (u32::from(!initial), at)
            }
        }
    })
}

// ------------------------------------------------------------ exit hold

thread_local! {
    /// group → (last draw, key → last value as `Box<dyn Any>`, leaving: key → (value, since))
    static HELD: RefCell<HashMap<String, Held>> = RefCell::new(HashMap::new());
}

struct Held {
    drawn: Instant,
    last: HashMap<String, Box<dyn std::any::Any>>,
    leaving: Vec<(String, Box<dyn std::any::Any>, Instant)>,
}

/// The exit hold: what was in `group` at its last draw and is gone now
/// (a reaction removed, someone leaving a call) stays for `ms` so it can
/// fade out. Returns `(key, last value, t)` with `t` 0 → 1 over `ms`, and
/// asks for frames while any is leaving. A group not drawn for a second
/// (scrolled away, another channel) starts fresh: nothing leaves then.
/// Nothing is held under app or device reduced motion.
pub fn keep_leaving<T: Clone + 'static>(
    group: &str,
    present: Vec<(String, T)>,
    ms: u64,
    window: &mut gpui::Window,
) -> Vec<(String, T, f32)> {
    let now = Instant::now();
    let ms = super::motion::slow(ms);
    let still = css_still();
    let out = HELD.with(|h| {
        let mut h = h.borrow_mut();
        if h.len() > 4_000 {
            h.retain(|_, g| now.duration_since(g.drawn) < Duration::from_secs(5));
        }
        let g = h.entry(group.to_owned()).or_insert_with(|| Held {
            drawn: now,
            last: HashMap::new(),
            leaving: Vec::new(),
        });
        let fresh = now.duration_since(g.drawn) > Duration::from_secs(1);
        let keys: std::collections::HashSet<&str> =
            present.iter().map(|(k, _)| k.as_str()).collect();
        if fresh || still {
            g.leaving.clear();
        } else {
            let gone: Vec<String> = g
                .last
                .keys()
                .filter(|k| !keys.contains(k.as_str()))
                .cloned()
                .collect();
            for k in gone {
                if let Some(v) = g.last.remove(&k) {
                    g.leaving.retain(|(lk, _, _)| lk != &k);
                    g.leaving.push((k, v, now));
                }
            }
        }
        // back again: not leaving any more
        g.leaving.retain(|(k, _, at)| {
            !keys.contains(k.as_str()) && now.duration_since(*at).as_millis() < ms as u128
        });
        g.last = present
            .into_iter()
            .map(|(k, v)| (k, Box::new(v) as Box<dyn std::any::Any>))
            .collect();
        g.drawn = now;
        g.leaving
            .iter()
            .filter_map(|(k, v, at)| {
                let t = (now.duration_since(*at).as_secs_f32() * 1000. / ms as f32).clamp(0., 1.);
                v.downcast_ref::<T>().map(|v| (k.clone(), v.clone(), t))
            })
            .collect::<Vec<_>>()
    });
    if !out.is_empty() {
        // the whole window draws again next frame (a part drawn inside a
        // cached view would not see a plain animation-frame request)
        window.request_animation_frame();
        window.on_next_frame(|window, _| window.refresh());
    }
    out
}

thread_local! {
    static GHOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Draws a leaving copy: `live_enter` inside neither plays nor records.
pub fn as_ghost<R>(f: impl FnOnce() -> R) -> R {
    GHOST.with(|g| g.set(true));
    let r = f();
    GHOST.with(|g| g.set(false));
    r
}

/// Forgets `(group, key)`, so its next appearance counts as new (someone
/// who left and joins again plays the enter).
pub fn forget(group: &str, key: &str) {
    SEEN.with(|s| {
        s.borrow_mut()
            .values
            .remove(&(group.to_owned(), key.to_owned()));
    });
}

thread_local! {
    /// when a group / a group's key was last drawn (live_enter)
    static DRAWN: RefCell<HashMap<String, Instant>> = RefCell::new(HashMap::new());
}

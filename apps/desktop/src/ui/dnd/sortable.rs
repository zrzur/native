//! (lane dnd) The channel list's drag (`sidebarDrag.ts`) for any short
//! vertical list in a view: a poll's answers, and any other list that is
//! reordered by hand. Same feel as the channel list: a press on the grip
//! that moves 4 px lifts a copy (1.03 in 140 ms, raised, an accent edge),
//! its place stays open as the accent slot, the other rows glide aside
//! (180 ms, cubic-bezier(0.2, 0, 0, 1)), the copy's middle decides the place,
//! Escape puts it back, and the copy settles into its slot (170 ms) before
//! the new order is handed over. Reduced motion: no rise, glide or settle.
//!
//! Use: draw the rows in [`order`]'s order; wrap each row in [`item`], put
//! [`grip`] on the part a press starts from, and [`controller`] once beside
//! the list.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, DispatchPhase, InteractiveElement, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, SharedString, Styled,
    Subscription, Window, anchored, canvas, div, point, px,
};
use zrzur_logic::nav::sidebar_drag as logic;

use super::channels::EASE;
use super::glide::{self, Axis};
use crate::ui::frame::tok;

const LIFT_MS: u64 = 140;
const LIFT: f32 = 0.03;

#[derive(Clone)]
struct Drag {
    key: String,
    order: Vec<String>,
    home: Vec<String>,
    grab: (f32, f32),
    origin: Bounds<Pixels>,
    pointer: (f32, f32),
    started: Instant,
    released: Option<(f32, f32, Instant, bool)>,
}

#[derive(Default)]
struct List {
    press: Option<(String, f32, f32)>,
    drag: Option<Drag>,
    /// this frame's rows, in drawing order
    keys: Vec<String>,
    faces: HashMap<String, Bounds<Pixels>>,
}

thread_local! {
    static LISTS: RefCell<HashMap<String, List>> = RefCell::new(HashMap::new());
    static KEYS: RefCell<Option<Subscription>> = const { RefCell::new(None) };
    static DEV: Cell<bool> = const { Cell::new(false) };
}

fn with<R>(list: &str, f: impl FnOnce(&mut List) -> R) -> R {
    LISTS.with(|l| f(l.borrow_mut().entry(list.to_owned()).or_default()))
}

fn still() -> bool {
    crate::ui::kit::presence::css_still()
}

fn eased(t: f32) -> f32 {
    let (a, b, c, d) = EASE;
    crate::ui::kit::motion::cubic_bezier(a, b, c, d)(t.clamp(0., 1.))
}

fn ms(t: u64) -> f32 {
    crate::ui::kit::motion::slow(t) as f32
}

fn glide_key(list: &str, key: &str) -> String {
    format!("sort-{list}:{key}")
}

/// The order to draw `keys` in: as they are, or as the running drag has
/// them (indices into `keys`). Starts the frame's count of rows.
pub fn order(list: &str, keys: &[String]) -> Vec<usize> {
    with(list, |l| {
        l.keys.clear();
        let natural: Vec<usize> = (0..keys.len()).collect();
        let Some(d) = l.drag.as_ref() else {
            return natural;
        };
        // the rows changed under the drag (added, removed): drop it
        if d.order.len() != keys.len() || !d.order.iter().all(|k| keys.contains(k)) {
            l.drag = None;
            return natural;
        }
        d.order
            .iter()
            .filter_map(|k| keys.iter().position(|x| x == k))
            .collect()
    })
}

/// Whether a drag runs in this list.
pub fn active(list: &str) -> bool {
    with(list, |l| l.drag.is_some())
}

/// One row: measured, gliding when it moves, the accent slot while carried.
/// `el` must not be absolutely placed.
pub fn item(list: &str, key: &str, el: AnyElement) -> AnyElement {
    let (armed, slot) = with(list, |l| {
        l.keys.push(key.to_owned());
        (
            l.drag.is_some(),
            l.drag.as_ref().is_some_and(|d| d.key == key),
        )
    });
    let (lk, kk) = (list.to_owned(), key.to_owned());
    let probe = canvas(
        move |b, _, _| with(&lk, |l| l.faces.insert(kk.clone(), b)),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let inner = div().relative().child(probe);
    let inner = if slot {
        inner.child(div().invisible().child(el)).child(slot_mark())
    } else {
        inner.child(el)
    };
    glide::glide(
        glide_key(list, key),
        inner,
        Axis::Vertical,
        armed,
        0.,
        logic::GLIDE_MS,
        EASE,
    )
    .into_any_element()
}

/// The slot's look: 12 % accent, a 1.5 px inset ring at 55 %, radius 8.
pub fn slot_mark() -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(px(8.))
        .bg(tok::accent().opacity(0.12))
        .shadow(vec![BoxShadow {
            color: tok::accent().opacity(0.55),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.5),
            inset: true,
        }])
}

/// Where a press starts a drag of the row `key` (a handle, or the row).
pub fn grip(list: &str, key: &str, el: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    let (list, key) = (list.to_owned(), key.to_owned());
    el.cursor_grab()
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            let m = ev.modifiers;
            if !logic::mouse_may_start(0, m.control, m.platform, m.shift, m.alt) {
                return;
            }
            cx.stop_propagation();
            with(&list, |l| {
                if l.drag.is_none() {
                    l.press = Some((
                        key.clone(),
                        f32::from(ev.position.x),
                        f32::from(ev.position.y),
                    ));
                }
            });
            window.refresh();
        })
}

fn place(d: &mut Drag, list: &str) {
    let half = f32::from(d.origin.size.height) / 2.;
    let at = d.pointer.1 - d.grab.1 + half;
    let before = d
        .order
        .iter()
        .filter(|k| **k != d.key)
        .find(|k| glide::pos_of(&glide_key(list, k)).is_some_and(|(top, h)| top + h / 2. > at))
        .cloned();
    let next = d
        .order
        .iter()
        .position(|k| *k == d.key)
        .and_then(|i| d.order.get(i + 1).cloned());
    if next != before {
        logic::insert_before(&mut d.order, &d.key, before.as_deref());
    }
}

fn ghost_at(d: &Drag, faces: &HashMap<String, Bounds<Pixels>>) -> ((f32, f32), f32, bool) {
    let (dx, dy) = logic::ghost_offset(
        d.pointer,
        d.grab,
        (0., 0.),
        (f32::from(d.origin.origin.x), f32::from(d.origin.origin.y)),
    );
    let carried = (
        f32::from(d.origin.origin.x) + dx,
        f32::from(d.origin.origin.y) + dy,
    );
    let lift = if still() {
        0.
    } else {
        eased(d.started.elapsed().as_secs_f32() * 1000. / ms(LIFT_MS)) * LIFT
    };
    match d.released {
        None => (carried, 1. + lift, false),
        Some((fx, fy, at, _)) => {
            let t = if still() {
                1.
            } else {
                at.elapsed().as_secs_f32() * 1000. / ms(logic::SETTLE_MS)
            };
            let to = faces
                .get(&d.key)
                .map(|b| (f32::from(b.origin.x), f32::from(b.origin.y)))
                .unwrap_or((fx, fy));
            let e = eased(t);
            (
                (fx + (to.0 - fx) * e, fy + (to.1 - fy) * e),
                1. + LIFT * (1. - e),
                t >= 1.,
            )
        }
    }
}

fn release(list: &str, keep: bool) {
    with(list, |l| {
        let faces = l.faces.clone();
        let Some(d) = l.drag.as_mut() else { return };
        if d.released.is_some() {
            return;
        }
        let ((x, y), _, _) = ghost_at(d, &faces);
        if !keep {
            d.order = d.home.clone();
        }
        d.released = Some((x, y, Instant::now(), keep));
    });
}

fn on_move(list: &str, x: f32, y: f32, cx: &mut App) {
    let begin = with(list, |l| {
        if let Some(d) = l.drag.as_mut()
            && d.released.is_none()
        {
            d.pointer = (x, y);
            return false;
        }
        let Some((key, px0, py0)) = l.press.clone() else {
            return false;
        };
        if !logic::passed_drag_threshold(x - px0, y - py0) {
            return false;
        }
        l.press = None;
        let Some(face) = l.faces.get(&key).copied() else {
            return false;
        };
        l.drag = Some(Drag {
            key,
            order: l.keys.clone(),
            home: l.keys.clone(),
            grab: (
                px0 - f32::from(face.origin.x),
                py0 - f32::from(face.origin.y),
            ),
            origin: face,
            pointer: (x, y),
            started: Instant::now(),
            released: None,
        });
        true
    });
    if begin {
        let l = list.to_owned();
        let sub = cx.intercept_keystrokes(move |ev, _, cx| {
            if ev.keystroke.key == "escape"
                && with(&l, |l| {
                    l.drag.as_ref().is_some_and(|d| d.released.is_none())
                })
            {
                release(&l, false);
                cx.stop_propagation();
                cx.refresh_windows();
            }
        });
        KEYS.with(|k| *k.borrow_mut() = Some(sub));
    }
    cx.refresh_windows();
}

/// Handed the new order (row keys) when a row was let go somewhere new.
pub type OnDrop = Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>;

/// Put once beside the list: follows the hand, lets go, draws the lifted
/// copy (`ghost(key)` builds what it shows: the row's face, not its inputs).
pub fn controller(
    list: &str,
    ghost: impl Fn(&str) -> AnyElement,
    on_drop: OnDrop,
) -> Option<AnyElement> {
    let busy = with(list, |l| l.press.is_some() || l.drag.is_some());
    if !busy {
        return None;
    }
    let (drag, faces) = with(list, |l| (l.drag.clone(), l.faces.clone()));
    let settled = drag.as_ref().is_some_and(|d| ghost_at(d, &faces).2);
    let name = list.to_owned();
    let listener = canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            if settled {
                let (name, on_drop) = (name.clone(), on_drop.clone());
                let handle = window.window_handle();
                cx.defer(move |cx| {
                    let done = with(&name, |l| l.drag.take());
                    KEYS.with(|k| k.borrow_mut().take());
                    DEV.with(|c| c.set(false));
                    if let Some(d) = done
                        && d.released.is_some_and(|r| r.3)
                        && d.order != d.home
                    {
                        let _ =
                            handle.update(cx, |_, window, cx| on_drop(d.order.clone(), window, cx));
                    }
                    cx.refresh_windows();
                });
            }
            window.request_animation_frame();
            if !DEV.with(Cell::get) && !window.is_window_active() {
                release(&name, false);
            }
            // the slot finds its place for this frame's pointer
            with(&name, |l| {
                if let Some(d) = l.drag.as_mut().filter(|d| d.released.is_none()) {
                    place(d, &name);
                }
            });
            let n1 = name.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && !DEV.with(Cell::get) {
                    on_move(&n1, f32::from(ev.position.x), f32::from(ev.position.y), cx);
                }
            });
            let n2 = name.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture
                    || ev.button != MouseButton::Left
                    || DEV.with(Cell::get)
                {
                    return;
                }
                let dragging = with(&n2, |l| {
                    l.press = None;
                    l.drag.as_ref().is_some_and(|d| d.released.is_none())
                });
                if dragging {
                    release(&n2, true);
                    cx.stop_propagation();
                    cx.refresh_windows();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0();
    let ghost_el = drag.as_ref().map(|d| {
        let ((x, y), scale, _) = ghost_at(d, &faces);
        let (w, h) = (
            f32::from(d.origin.size.width),
            f32::from(d.origin.size.height),
        );
        let (sw, sh) = (w * scale, h * scale);
        let on = if d.released.is_some() {
            1.
        } else {
            ((scale - 1.) / LIFT).clamp(0., 1.)
        };
        // drawn after the rows (not deferred: a list in a dialog is itself
        // drawn in a deferred layer, and a deferred inside one is lost)
        anchored()
            .position(point(px(x - (sw - w) / 2.), px(y - (sh - h) / 2.)))
            .child(
                div()
                    .w(px(sw))
                    .h(px(sh))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(tok::bg_raised())
                    .flex()
                    .items_center()
                    .shadow(vec![
                        BoxShadow {
                            color: gpui::black().opacity(0.32 * on),
                            offset: point(px(0.), px(10. * on)),
                            blur_radius: px(28.),
                            spread_radius: px(0.),
                            inset: false,
                        },
                        BoxShadow {
                            color: tok::accent().opacity(0.45),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(1.),
                            inset: false,
                        },
                    ])
                    .child(
                        div()
                            .w_full()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(ghost(&d.key)),
                    ),
            )
    });
    // out of the list's flow: the rows keep their places and gaps
    Some(
        div()
            .id(SharedString::from(format!("sort-ctl:{list}")))
            .absolute()
            .top_0()
            .left_0()
            .size_0()
            .child(listener)
            .children(ghost_el)
            .into_any_element(),
    )
}

/// Dev: `dnd-sort-press <list> <row n>`, `dnd-sort-move <list> <dx> <dy>`,
/// `dnd-sort-up <list>`, `dnd-sort-esc <list>`.
pub fn dev(cmd: &str, rest: &str, cx: &mut App) {
    thread_local! {
        static AT: Cell<(f32, f32)> = const { Cell::new((0., 0.)) };
    }
    let mut it = rest.split_whitespace();
    let list = it.next().unwrap_or_default().to_owned();
    match cmd {
        "dnd-sort-press" => {
            let n: usize = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            with(&list, |l| {
                let Some(key) = l.keys.get(n).cloned() else {
                    return;
                };
                let Some(b) = l.faces.get(&key).copied() else {
                    return;
                };
                let (x, y) = (
                    f32::from(b.origin.x + b.size.width / 2.),
                    f32::from(b.origin.y + b.size.height / 2.),
                );
                AT.with(|c| c.set((x, y)));
                DEV.with(|c| c.set(true));
                l.press = Some((key, x, y));
            });
        }
        "dnd-sort-move" => {
            let n: Vec<f32> = it.filter_map(|x| x.parse().ok()).collect();
            let (x, y) = AT.with(Cell::get);
            if let [dx, dy] = n[..] {
                on_move(&list, x + dx, y + dy, cx);
            }
        }
        "dnd-sort-up" => {
            with(&list, |l| l.press = None);
            release(&list, true);
        }
        "dnd-sort-esc" => release(&list, false),
        _ => {}
    }
    cx.refresh_windows();
}

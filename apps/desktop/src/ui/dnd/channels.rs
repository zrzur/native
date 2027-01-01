//! (lane dnd) Moving channels and categories in a server's channel list by
//! hand: the drawing half of the web's `sidebarDrag.ts` (the placing rules
//! and what is saved live in `zrzur_logic::nav::sidebar_drag`, the
//! `ServerSidebar.tsx` `drop` glue in [`apply_drop`]).
//!
//! - a mouse drags once it moved 4 px (`MOUSE_DRAG_PX`), main button and no
//!   modifier; only with Manage Channels (`noOrdering`);
//! - a lifted copy of the row follows the hand (up and down, sideways only
//!   ±10 px), rising to 1.03 in 140 ms; its place stays open as the accent
//!   slot (12 % accent, 1.5 px inset ring at 55 %, radius 8, exactly the
//!   row's size), and the rows around it glide aside (180 ms,
//!   cubic-bezier(0.2, 0, 0, 1)) instead of jumping;
//! - the copy's middle decides the place; a channel goes anywhere (another
//!   category, or none: the server's own group shows while one moves);
//! - a category moves by its name, and while it moves every category folds
//!   to its name;
//! - near the top or bottom edge (56 px) the list scrolls by itself (at
//!   most 16 px a frame); Escape puts it back;
//! - let go, the copy settles into its slot (170 ms), then the new order is
//!   saved (`PATCH /servers/:id { categories }`): shown at once, put back
//!   with the error if the server refuses. A drop into a closed category
//!   opens it. The click that ends a drag does not open the row.
//! - reduced motion (device or app): no rise, glide or settle.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, DispatchPhase, Entity, InteractiveElement, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, ScrollHandle, SharedString,
    Styled, Subscription, anchored, canvas, deferred, div, point, prelude::FluentBuilder, px,
};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, Perms};
use zrzur_logic::nav::ordering::{Category, DEFAULT_ID};
use zrzur_logic::nav::sidebar_drag::{
    self as logic, Accepts, CategoryBox, DragKind, RowBox, SectionBox, SidebarDrop,
};

use super::glide::{self, Axis};
use crate::state::AppState;
use crate::ui::frame::tok;

/// `EASE` of sidebarDrag.ts
pub const EASE: (f32, f32, f32, f32) = (0.2, 0., 0., 1.);
/// the lift: `scale(1) → scale(1.03)` in 140 ms
const LIFT_MS: u64 = 140;
const LIFT: f32 = 0.03;

struct Press {
    server: String,
    kind: DragKind,
    id: String,
    x: f32,
    y: f32,
}

#[derive(Clone)]
struct Release {
    /// the copy's top-left when let go
    from: (f32, f32),
    at: Instant,
    keep: bool,
}

#[derive(Clone)]
struct Drag {
    server: String,
    kind: DragKind,
    id: String,
    home_list: String,
    home_next: Option<String>,
    /// the lists as drawn, the slot where it is now
    lists: Vec<(String, Vec<String>)>,
    /// the movable categories as drawn, the dragged one where it is now
    cats: Vec<String>,
    /// both as they were when picked up (Escape)
    home_lists: Vec<(String, Vec<String>)>,
    home_cats: Vec<String>,
    /// where the pointer holds the copy, from the copy's top-left
    grab: (f32, f32),
    /// the copy's box when picked up (window)
    origin: Bounds<Pixels>,
    pointer: (f32, f32),
    started: Instant,
    released: Option<Release>,
}

#[derive(Default)]
struct St {
    server: String,
    enabled: bool,
    press: Option<Press>,
    drag: Option<Drag>,
    keys: Option<Subscription>,
    /// this frame's lists and categories, in drawing order
    lists: Vec<(String, Vec<String>)>,
    cats: Vec<String>,
    /// sections: list id → (top in the content, height)
    sections: HashMap<String, (f32, f32)>,
    /// faces (row button, category name): key → bounds in the window
    faces: HashMap<String, Bounds<Pixels>>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
}

fn with<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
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

fn face_key(kind: DragKind, id: &str) -> String {
    match kind {
        DragKind::Channel => format!("ch:{id}"),
        DragKind::Category => format!("cat:{id}"),
    }
}

/// The glide keys (prefix `dnd-`).
fn glide_key(kind: DragKind, id: &str) -> String {
    format!("dnd-{}", face_key(kind, id))
}

/// How this frame draws the list.
pub struct Frame {
    /// rows and names glide when they move
    pub armed: bool,
    /// a category moves: the categories fold to their names
    pub folded: bool,
    /// a channel moves: the server's own group shows even when empty
    pub show_empty_default: bool,
    /// the list's scroll offset (subtracted from places)
    pub reference: f32,
}

/// Whether the person may move channels here (`noOrdering`): Manage
/// Channels for real (not the role the list is viewed as).
pub fn can_reorder(s: &AppState, server: &str) -> bool {
    Perms::new(&s.store).can_in_server(server, Permission::ManageChannel)
}

/// Whether a channel or category is being dragged (or still landing).
pub fn dragging() -> bool {
    with(|st| st.drag.is_some())
}

/// Start of the server list's drawing: the edge scroll and the slot's place
/// for this frame, and what the list draws.
pub fn begin_list(server: &str, enabled: bool, handle: &ScrollHandle) -> Frame {
    with(|st| {
        if st.server != server {
            st.sections.clear();
            st.faces.clear();
        }
        st.server = server.to_owned();
        st.enabled = enabled;
        st.lists.clear();
        st.cats.clear();
        let mut frame = Frame {
            armed: false,
            folded: false,
            show_empty_default: false,
            reference: 0.,
        };
        if let Some(d) = st.drag.as_mut().filter(|d| d.server == server) {
            frame.armed = true;
            frame.folded = d.kind == DragKind::Category;
            frame.show_empty_default = d.kind == DragKind::Channel;
            if d.released.is_none() {
                // near an edge the list scrolls by itself, faster the closer
                let b = handle.bounds();
                let (top, bottom) = (f32::from(b.origin.y), f32::from(b.origin.y + b.size.height));
                let speed = logic::edge_scroll_speed(d.pointer.1, top, bottom);
                if speed != 0. && bottom > top {
                    let off = handle.offset();
                    let max = f32::from(handle.max_offset().y);
                    let y = (f32::from(off.y) - speed).clamp(-max, 0.);
                    handle.set_offset(point(off.x, px(y)));
                }
            }
        }
        frame.reference = f32::from(handle.offset().y);
        if let Some(d) = st
            .drag
            .as_mut()
            .filter(|d| d.server == server && d.released.is_none())
        {
            place(d, &st.sections, frame.reference);
        }
        frame
    })
}

/// The order to draw: the server's layout, or the drag's while one runs.
pub fn order(
    server: &str,
    base: Vec<(Option<(String, String)>, Vec<String>)>,
) -> Vec<(Option<(String, String)>, Vec<String>)> {
    with(|st| {
        let Some(d) = st.drag.as_ref().filter(|d| d.server == server) else {
            return base;
        };
        let titles: HashMap<String, String> = base.iter().filter_map(|(c, _)| c.clone()).collect();
        let list = |id: &str| {
            d.lists
                .iter()
                .find(|(l, _)| l == id)
                .map(|(_, ids)| ids.clone())
                .unwrap_or_default()
        };
        let mut out = vec![(None, list(DEFAULT_ID))];
        for cat in &d.cats {
            if let Some(title) = titles.get(cat) {
                out.push((Some((cat.clone(), title.clone())), list(cat)));
            }
        }
        // a category that came while dragging stays where the server has it
        for (c, ids) in base {
            if let Some((id, _)) = &c
                && !d.cats.contains(id)
            {
                out.push((c, ids));
            }
        }
        out
    })
}

/// Whether this channel's row is the open slot of a drag (it stays drawn
/// even in a closed category).
pub fn is_slot(id: &str) -> bool {
    with(|st| {
        st.drag
            .as_ref()
            .is_some_and(|d| d.kind == DragKind::Channel && d.id == id)
    })
}

/// Put in a section before its rows: marks the section (its list id, or
/// `default` for the server's own group) and measures it. The section must
/// be `relative()`.
pub fn section_probe(list: &str, handle: &ScrollHandle) -> AnyElement {
    let list = list.to_owned();
    with(|st| st.lists.push((list.clone(), Vec::new())));
    let handle = handle.clone();
    canvas(
        move |b, _, _| {
            let rel = f32::from(b.origin.y) - f32::from(handle.offset().y);
            with(|st| {
                st.sections
                    .insert(list.clone(), (rel, f32::from(b.size.height)))
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// A channel row (with what hangs under it), as the list draws it: counted
/// in its section, and gliding when it moves.
pub fn row(id: &str, el: AnyElement, frame: &Frame) -> AnyElement {
    with(|st| {
        if let Some((_, ids)) = st.lists.last_mut() {
            ids.push(id.to_owned());
        }
    });
    glide::glide(
        glide_key(DragKind::Channel, id),
        el,
        Axis::Vertical,
        frame.armed,
        frame.reference,
        logic::GLIDE_MS,
        EASE,
    )
    .into_any_element()
}

fn probe(key: String) -> AnyElement {
    canvas(
        move |b, _, _| with(|st| st.faces.insert(key.clone(), b)),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

fn press(
    kind: DragKind,
    id: String,
) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut App) + 'static {
    move |ev, window, _| {
        let m = ev.modifiers;
        if !logic::mouse_may_start(0, m.control, m.platform, m.shift, m.alt) {
            return;
        }
        let ok = with(|st| {
            if !st.enabled || st.drag.is_some() {
                return false;
            }
            st.press = Some(Press {
                server: st.server.clone(),
                kind,
                id: id.clone(),
                x: f32::from(ev.position.x),
                y: f32::from(ev.position.y),
            });
            true
        });
        if ok {
            window.refresh();
        }
    }
}

/// The slot's look: the accent place, exactly the face's size.
fn slot_mark() -> gpui::Div {
    div()
        .absolute()
        .inset_0()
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

/// A channel's face (the row button and its tools): where a press starts a
/// drag, and the slot while it is carried.
pub fn face(id: &str, el: gpui::Div) -> AnyElement {
    let slot = is_slot(id);
    let el = el.child(probe(face_key(DragKind::Channel, id)));
    let d = div()
        .id(SharedString::from(format!("dnd-face:{id}")))
        .relative()
        .on_mouse_down(MouseButton::Left, press(DragKind::Channel, id.to_owned()));
    if slot {
        d.child(el.invisible())
            .child(slot_mark().left(px(8.)).right(px(8.)))
            .into_any_element()
    } else {
        d.child(el).into_any_element()
    }
}

/// A category's name row: a press on it moves the whole category; it glides
/// when it moves.
pub fn head(cat: &str, el: AnyElement, frame: &Frame) -> AnyElement {
    with(|st| st.cats.push(cat.to_owned()));
    let slot = with(|st| {
        st.drag
            .as_ref()
            .is_some_and(|d| d.kind == DragKind::Category && d.id == cat)
    });
    let inner = div()
        .id(SharedString::from(format!("dnd-head:{cat}")))
        .relative()
        .on_mouse_down(MouseButton::Left, press(DragKind::Category, cat.to_owned()))
        .child(probe(face_key(DragKind::Category, cat)));
    let inner = if slot {
        inner.child(div().invisible().child(el)).child(slot_mark())
    } else {
        inner.child(el)
    };
    glide::glide(
        glide_key(DragKind::Category, cat),
        inner,
        Axis::Vertical,
        frame.armed,
        frame.reference,
        logic::GLIDE_MS,
        EASE,
    )
    .into_any_element()
}

/// The lists a drag starts with. The server's own group is not drawn while
/// it is empty; a channel must still find it, or no channel could ever
/// leave its category (Maher 2026-12-22).
fn with_own_group(mut lists: Vec<(String, Vec<String>)>) -> Vec<(String, Vec<String>)> {
    if !lists.iter().any(|(l, _)| l == DEFAULT_ID) {
        lists.insert(0, (DEFAULT_ID.to_owned(), Vec::new()));
    }
    lists
}

/// The slot finds its place for the copy's middle (`placeChannel` /
/// `placeCategory`).
fn place(d: &mut Drag, sections: &HashMap<String, (f32, f32)>, reference: f32) {
    let half = f32::from(d.origin.size.height) / 2.;
    let at = logic::drop_line(d.pointer.1, d.grab.1, half, 0., -reference);
    let pos = |key: String| glide_pos(&key);
    match d.kind {
        DragKind::Channel => {
            let mut boxes: Vec<SectionBox> = d
                .lists
                .iter()
                .filter_map(|(list, ids)| {
                    let (top, height) = *sections.get(list)?;
                    Some(SectionBox {
                        list: list.clone(),
                        top,
                        height,
                        visible: true,
                        accepts: Accepts::Any,
                        rows: ids
                            .iter()
                            .filter_map(|id| {
                                pos(glide_key(DragKind::Channel, id)).map(|(top, height)| RowBox {
                                    id: id.clone(),
                                    top,
                                    height,
                                    visible: true,
                                })
                            })
                            .collect(),
                    })
                })
                .collect();
            logic::widen_own_group(&mut boxes);
            let (slot_list, slot_next) = d
                .lists
                .iter()
                .find_map(|(l, ids)| {
                    ids.iter()
                        .position(|x| *x == d.id)
                        .map(|i| (l.clone(), ids.get(i + 1).cloned()))
                })
                .unwrap_or_default();
            if let Some(p) =
                logic::place_channel(&boxes, &d.id, None, &slot_list, slot_next.as_deref(), at)
            {
                for (_, ids) in d.lists.iter_mut() {
                    ids.retain(|x| *x != d.id);
                }
                if let Some((_, ids)) = d.lists.iter_mut().find(|(l, _)| *l == p.list) {
                    logic::insert_before(ids, &d.id, p.before.as_deref());
                }
            }
        }
        DragKind::Category => {
            let boxes: Vec<CategoryBox> = d
                .cats
                .iter()
                .filter_map(|c| {
                    sections.get(c).map(|(top, height)| CategoryBox {
                        id: c.clone(),
                        top: *top,
                        height: *height,
                    })
                })
                .collect();
            let next = d
                .cats
                .iter()
                .position(|x| *x == d.id)
                .and_then(|i| d.cats.get(i + 1).cloned());
            if let Some(before) = logic::place_category(&boxes, &d.id, next.as_deref(), at) {
                logic::insert_before(&mut d.cats, &d.id, before.as_deref());
            }
        }
    }
}

/// (top in the content, height) of a gliding element, as last laid out.
fn glide_pos(key: &str) -> Option<(f32, f32)> {
    glide::pos_of(key)
}

fn begin(p: Press, pointer: (f32, f32), cx: &mut App) {
    let started = with(|st| {
        let face = *st.faces.get(&face_key(p.kind, &p.id))?;
        let lists = with_own_group(st.lists.clone());
        let cats = st.cats.clone();
        let (home_list, home_next) = match p.kind {
            DragKind::Channel => lists.iter().find_map(|(l, ids)| {
                ids.iter()
                    .position(|x| *x == p.id)
                    .map(|i| (l.clone(), ids.get(i + 1).cloned()))
            })?,
            DragKind::Category => {
                let i = cats.iter().position(|x| *x == p.id)?;
                (String::new(), cats.get(i + 1).cloned())
            }
        };
        st.drag = Some(Drag {
            server: p.server,
            kind: p.kind,
            id: p.id,
            home_list,
            home_next,
            home_lists: lists.clone(),
            home_cats: cats.clone(),
            lists,
            cats,
            grab: (
                p.x - f32::from(face.origin.x),
                p.y - f32::from(face.origin.y),
            ),
            origin: face,
            pointer,
            started: Instant::now(),
            released: None,
        });
        Some(())
    });
    if started.is_none() {
        return;
    }
    // Escape puts it back
    let sub = cx.intercept_keystrokes(|ev, _, cx| {
        if ev.keystroke.key == "escape"
            && with(|st| st.drag.as_ref().is_some_and(|d| d.released.is_none()))
        {
            release(false);
            cx.stop_propagation();
            cx.refresh_windows();
        }
    });
    with(|st| st.keys = Some(sub));
}

/// The copy's top-left now (window), and its scale.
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
    match &d.released {
        None => (carried, 1. + lift, false),
        Some(r) => {
            let t = if still() {
                1.
            } else {
                r.at.elapsed().as_secs_f32() * 1000. / ms(logic::SETTLE_MS)
            };
            let to = faces
                .get(&face_key(d.kind, &d.id))
                .map(|b| (f32::from(b.origin.x), f32::from(b.origin.y)))
                .unwrap_or(r.from);
            let e = eased(t);
            let at = (
                r.from.0 + (to.0 - r.from.0) * e,
                r.from.1 + (to.1 - r.from.1) * e,
            );
            (at, 1. + LIFT * (1. - e), t >= 1.)
        }
    }
}

/// Let go (`keep`) or put back (Escape): the copy settles into the slot.
fn release(keep: bool) {
    with(|st| {
        let faces = st.faces.clone();
        let Some(d) = st.drag.as_mut() else { return };
        if d.released.is_some() {
            return;
        }
        let (from, _, _) = ghost_at(d, &faces);
        if !keep {
            d.lists = d.home_lists.clone();
            d.cats = d.home_cats.clone();
        }
        // a glide still running on the slot ends first: the copy lands where
        // the row will be
        glide::finish(&glide_key(d.kind, &d.id));
        d.released = Some(Release {
            from,
            at: Instant::now(),
            keep,
        });
    });
}

fn on_move(x: f32, y: f32, cx: &mut App) {
    let start = with(|st| {
        if let Some(d) = st.drag.as_mut()
            && d.released.is_none()
        {
            d.pointer = (x, y);
            return None;
        }
        let p = st.press.as_ref()?;
        if !logic::passed_drag_threshold(x - p.x, y - p.y) {
            return None;
        }
        st.press.take()
    });
    if let Some(p) = start {
        begin(p, (x, y), cx);
    }
    cx.refresh_windows();
}

/// The drop, read when the copy has settled: `None` when nothing moved.
fn read_drop(d: &Drag) -> Option<SidebarDrop> {
    if !d.released.as_ref().is_some_and(|r| r.keep) {
        return None;
    }
    match d.kind {
        DragKind::Channel => {
            let (list, ids) = d.lists.iter().find(|(_, ids)| ids.contains(&d.id))?;
            logic::read_channel_drop(&d.id, &d.home_list, d.home_next.as_deref(), list, ids)
        }
        DragKind::Category => logic::read_category_drop(&d.id, d.home_next.as_deref(), &d.cats),
    }
}

/// The list's controller (put once beside the list): follows the hand,
/// lets go, and draws the lifted copy.
pub fn controller(state: &Entity<AppState>, s: &AppState, server: &str) -> Option<AnyElement> {
    let busy =
        with(|st| st.press.is_some() || st.drag.as_ref().is_some_and(|d| d.server == server));
    if !busy {
        return None;
    }
    let (drag, faces) = with(|st| {
        (
            st.drag.clone().filter(|d| d.server == server),
            st.faces.clone(),
        )
    });
    let st_done = state.clone();
    let settled = drag.as_ref().is_some_and(|d| ghost_at(d, &faces).2);
    let listener = canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            if settled {
                // the copy is in its slot: the slot becomes the row again, and
                // the new order is drawn and saved
                let st = st_done.clone();
                cx.defer(move |cx| finish(&st, cx));
            }
            window.request_animation_frame();
            if !window.is_window_active()
                && !DEV.with(std::cell::Cell::get)
                && with(|st| st.drag.as_ref().is_some_and(|d| d.released.is_none()))
            {
                release(false);
            }
            window.on_mouse_event(|ev: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && !DEV.with(std::cell::Cell::get) {
                    on_move(f32::from(ev.position.x), f32::from(ev.position.y), cx);
                }
            });
            window.on_mouse_event(|ev: &MouseUpEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture
                    || ev.button != MouseButton::Left
                    || DEV.with(std::cell::Cell::get)
                {
                    return;
                }
                let dragging = with(|st| {
                    st.press = None;
                    st.drag.as_ref().is_some_and(|d| d.released.is_none())
                });
                if dragging {
                    release(true);
                    // the click that ends a drag does not open the row under it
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
    let ghost = drag.as_ref().map(|d| ghost(s, d, &faces));
    Some(div().child(listener).children(ghost).into_any_element())
}

fn finish(state: &Entity<AppState>, cx: &mut App) {
    let done = with(|st| {
        let d = st.drag.take()?;
        st.keys = None;
        Some(d)
    });
    let Some(d) = done else { return };
    DEV.with(|c| c.set(false));
    if let Some(drop) = read_drop(&d) {
        apply_drop(state, &d.server, drop, cx);
    }
    cx.refresh_windows();
}

/// The lifted copy: the row's face, raised, a soft shadow, an accent edge.
fn ghost(s: &AppState, d: &Drag, faces: &HashMap<String, Bounds<Pixels>>) -> AnyElement {
    let ((x, y), scale, _) = ghost_at(d, faces);
    let (w, h) = (
        f32::from(d.origin.size.width),
        f32::from(d.origin.size.height),
    );
    let (sw, sh) = (w * scale, h * scale);
    let lift = ((scale - 1.) / LIFT).clamp(0., 1.);
    let shadow_on = if d.released.is_some() { 1. } else { lift };
    let content: AnyElement = match d.kind {
        DragKind::Channel => channel_face(s, &d.id),
        DragKind::Category => category_face(s, &d.server, &d.id),
    };
    deferred(
        anchored()
            .position(point(px(x - (sw - w) / 2.), px(y - (sh - h) / 2.)))
            .child(
                div()
                    .w(px(sw))
                    .h(px(sh))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(tok::bg_raised())
                    .cursor(gpui::CursorStyle::ClosedHand)
                    .flex()
                    .items_center()
                    .shadow(vec![
                        BoxShadow {
                            color: gpui::black().opacity(0.32 * shadow_on),
                            offset: point(px(0.), px(10. * shadow_on)),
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
                    .child(div().w_full().child(content)),
            ),
    )
    .with_priority(3)
    .into_any_element()
}

/// The carried row: one look, whichever row it was (no selected look, no
/// tools, no unread).
fn channel_face(s: &AppState, id: &str) -> AnyElement {
    let Some(v0::Channel::TextChannel { name, voice, .. }) = s.store.channels.get(id) else {
        return div().into_any_element();
    };
    let rtl = crate::ui::is_rtl();
    let glyph = if voice.is_some() {
        "speaker-high"
    } else {
        "hash"
    };
    crate::ui::sidebar::menu_button(
        SharedString::from(format!("dnd-ghost:{id}")),
        crate::ui::sidebar::Attention::Normal,
        crate::ui::frame::icon(glyph, 20.),
        true,
    )
    .mx_0()
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(rtl, |d| d.text_right())
            .when(crate::ui::dir_text::has_arabic(name), |d| {
                d.flex().when(rtl, |d| d.justify_end())
            })
            .child(crate::ui::dir_text::auto_one(name)),
    )
    .into_any_element()
}

/// The carried category: its name row.
fn category_face(s: &AppState, server: &str, id: &str) -> AnyElement {
    let rtl = crate::ui::is_rtl();
    let title = s
        .store
        .servers
        .get(server)
        .and_then(|sv| sv.categories.as_ref())
        .and_then(|cs| cs.iter().find(|c| c.id == id))
        .map(|c| c.title.clone())
        .unwrap_or_default();
    crate::ui::kit::hrow()
        .h(px(24.))
        .pb(px(4.))
        .when(!rtl, |d| d.pl(px(16.)).pr(px(8.)))
        .when(rtl, |d| d.pr(px(16.)).pl(px(8.)).flex_row_reverse())
        .gap(px(2.))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(tok::fg_muted())
        .child(
            crate::ui::frame::icon(if rtl { "caret-left" } else { "caret-right" }, 12.).transform(
                gpui::Transformation::rotate(gpui::radians(
                    std::f32::consts::FRAC_PI_2 * if rtl { -1. } else { 1. },
                )),
            ),
        )
        .child(div().min_w_0().truncate().child(title))
        .into_any_element()
}

/// `ServerSidebar.drop`: the new order, shown at once and saved; on failure
/// the server's order again and the error. A drop into a closed category
/// opens it.
pub fn apply_drop(state: &Entity<AppState>, server: &str, drop: SidebarDrop, cx: &mut App) {
    let Some(sv) = state.read(cx).store.servers.get(server) else {
        return;
    };
    let old = sv.categories.clone();
    let stored: Vec<Category> = old
        .iter()
        .flatten()
        .map(|c| Category {
            id: c.id.clone(),
            title: c.title.clone(),
            channels: c.channels.clone(),
        })
        .collect();
    let next = logic::categories_after_drop(Some(&stored), &sv.channels, &drop);
    // the store keeps each category's other fields (note, permissions)
    let shown: Vec<v0::Category> = next
        .iter()
        .filter_map(|c| match old.iter().flatten().find(|o| o.id == c.id) {
            Some(o) => {
                let mut o = o.clone();
                o.title = c.title.clone();
                o.channels = c.channels.clone();
                Some(o)
            }
            None => serde_json::from_value(
                serde_json::json!({ "id": c.id, "title": c.title, "channels": c.channels }),
            )
            .ok(),
        })
        .collect();
    let id = server.to_owned();
    state.update(cx, |s, cx| {
        if let Some(sv) = s.store.servers.get_mut(&id) {
            sv.categories = Some(shown.clone());
        }
        cx.notify();
    });
    if let Some(cat) = logic::category_to_open(&drop) {
        let cat = cat.to_owned();
        let open = crate::logic::stores()
            .lock()
            .layout
            .get_section_state(&cat, true);
        if !open {
            crate::logic::stores()
                .lock()
                .update("layout", |st| st.layout.set_section_state(&cat, true, true));
        }
    }
    let body = serde_json::json!({ "categories": next });
    let st = state.clone();
    let sid = id.clone();
    let same = |a: &[v0::Category], b: &[v0::Category]| {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| x.id == y.id && x.channels == y.channels)
    };
    crate::ui::messages::call(
        state,
        cx,
        move |api| async move { api.edit_server_json(&id, &body).await },
        move |r: Result<serde_json::Value, String>, cx| {
            if let Err(e) = r {
                st.update(cx, |s, cx| {
                    // the server's order again, unless something newer came
                    if let Some(sv) = s.store.servers.get_mut(&sid)
                        && sv.categories.as_deref().is_some_and(|c| same(c, &shown))
                    {
                        sv.categories = old.clone();
                    }
                    s.show_error(e, cx);
                });
            }
        },
    );
}

thread_local! {
    /// dev: a simulated drag runs (the real pointer is not followed)
    static DEV: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// dev: where the simulated press was
    static DEV_AT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0., 0.)) };
}

/// Dev commands (shots without a pointer): `dnd-list`, `dnd-press ch|cat
/// <id>` (a press in the middle of its face), `dnd-move <dx> <dy>` (the
/// pointer from the press), `dnd-up` (let go), `dnd-esc` (Escape).
pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    match cmd {
        // `dnd-restore <server> <categories as JSON>`: put a test server's
        // order back after a test drop
        "dnd-restore" => {
            let Some((sid, json)) = rest.trim().split_once(' ') else {
                return;
            };
            let Ok(cats) = serde_json::from_str::<serde_json::Value>(json) else {
                return;
            };
            let (id, body) = (sid.to_owned(), serde_json::json!({ "categories": cats }));
            if let Ok(shown) = serde_json::from_value::<Vec<v0::Category>>(cats) {
                state.update(cx, |s, cx| {
                    if let Some(sv) = s.store.servers.get_mut(&id) {
                        sv.categories = Some(shown);
                    }
                    cx.notify();
                });
            }
            crate::ui::messages::call(
                state,
                cx,
                move |api| async move { api.edit_server_json(&id, &body).await },
                move |r: Result<serde_json::Value, String>, _| {
                    log::warn!("dnd restore {:?}", r.map(|_| ()))
                },
            );
        }
        "dnd-list" => {
            let s = state.read(cx);
            for (sid, sv) in &s.store.servers {
                log::warn!("dnd server {sid} {}", sv.name);
            }
            if let Some(sv) = s.store.servers.get(rest.trim()) {
                for (cat, ids) in s.store.server_layout(sv) {
                    log::warn!("dnd cat {:?}", cat);
                    for id in ids {
                        let name = match s.store.channels.get(&id) {
                            Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
                            _ => String::new(),
                        };
                        log::warn!("dnd   ch {id} {name}");
                    }
                }
                let raw: Vec<(String, Vec<String>)> = sv
                    .categories
                    .iter()
                    .flatten()
                    .map(|c| (c.id.clone(), c.channels.clone()))
                    .collect();
                log::warn!("dnd stored {raw:?}");
            }
        }
        "dnd-press" => {
            let mut it = rest.split_whitespace();
            let kind = if it.next() == Some("cat") {
                DragKind::Category
            } else {
                DragKind::Channel
            };
            let id = it.next().unwrap_or_default().to_owned();
            let at = with(|st| {
                let b = *st.faces.get(&face_key(kind, &id))?;
                let (x, y) = (
                    f32::from(b.origin.x + b.size.width / 2.),
                    f32::from(b.origin.y + b.size.height / 2.),
                );
                st.press = Some(Press {
                    server: st.server.clone(),
                    kind,
                    id,
                    x,
                    y,
                });
                Some((x, y))
            });
            if let Some(at) = at {
                DEV_AT.with(|c| c.set(at));
                DEV.with(|c| c.set(true));
            }
            cx.refresh_windows();
        }
        "dnd-move" => {
            let n: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            let (x0, y0) = DEV_AT.with(std::cell::Cell::get);
            if let [dx, dy] = n[..] {
                on_move(x0 + dx, y0 + dy, cx);
            }
        }
        "dnd-up" => {
            with(|st| st.press = None);
            release(true);
            cx.refresh_windows();
        }
        "dnd-state" => with(|st| {
            log::warn!(
                "dnd state press={:?} enabled={} lists={:?} cats={:?}",
                st.press.as_ref().map(|p| (&p.id, p.x, p.y)),
                st.enabled,
                st.lists,
                st.cats
            );
            if let Some(d) = &st.drag {
                log::warn!(
                    "dnd drag id={} pointer={:?} grab={:?} origin={:?} released={} lists={:?} face_now={:?}",
                    d.id,
                    d.pointer,
                    d.grab,
                    d.origin,
                    d.released.is_some(),
                    d.lists,
                    st.faces.get(&face_key(d.kind, &d.id))
                );
            }
            log::warn!("dnd sections {:?}", st.sections);
        }),
        "dnd-esc" => {
            release(false);
            cx.refresh_windows();
        }
        _ => {}
    }
}

#[cfg(test)]
mod own_group_tests {
    use super::with_own_group;

    #[test]
    fn a_drag_always_knows_the_own_group() {
        let cat = ("cat".to_owned(), vec!["a".to_owned()]);
        let own = ("default".to_owned(), vec!["b".to_owned()]);
        assert_eq!(
            with_own_group(vec![cat.clone()]),
            vec![("default".to_owned(), vec![]), cat.clone()]
        );
        assert_eq!(
            with_own_group(vec![own.clone(), cat.clone()]),
            vec![own, cat]
        );
    }
}

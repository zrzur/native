//! (lane tall) The element that draws the arrangement: it asks
//! [`super::grid::places`] for everyone's place in its real bounds, so a part
//! is never drawn a frame late, and moves parts that got a new place from
//! wherever they are now (200 ms, interruptible; at once with reduced
//! motion). A resized window or a dragged line does not animate: only a
//! change made with [`arm`] does.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Style, Window, point, px, relative, size,
};

use super::grid::{self, Rect};
use crate::ui::kit::{motion, presence};
use crate::ui::settings::screen_layout::Part;

const MS: u64 = 200;
const EASE: (f32, f32, f32, f32) = (0.2, 0., 0., 1.);

/// Which place a child stands in
pub enum Slot {
    Part(String),
    /// the line under row n
    Row(usize),
    /// the line after part c of row r
    Cell(usize, usize),
    /// the open place of the carried part
    Open(String),
}

#[derive(Clone, Copy)]
struct Move {
    from: Rect,
    to: Rect,
    at: Instant,
}

impl Move {
    /// (where it is, still moving)
    fn now(&self) -> (Rect, bool) {
        let t = self.at.elapsed().as_secs_f32() * 1000. / (motion::slow(MS) as f32).max(1.);
        if t >= 1. {
            return (self.to, false);
        }
        let (a, b, c, d) = EASE;
        (
            self.from
                .toward(&self.to, motion::cubic_bezier(a, b, c, d)(t.clamp(0., 1.))),
            true,
        )
    }
}

thread_local! {
    static MOVES: RefCell<HashMap<String, Move>> = RefCell::new(HashMap::new());
    static ARMED: Cell<bool> = const { Cell::new(false) };
    /// the board on screen, as last drawn (window coordinates)
    static AREA: Cell<Rect> = const { Cell::new(Rect { x: 0., y: 0., w: 0., h: 0. }) };
}

/// The next new places are moved to, not jumped to
pub fn arm() {
    ARMED.with(|a| a.set(true));
}

pub fn area() -> Rect {
    AREA.with(Cell::get)
}

/// A part let go at `at` (board coordinates) goes home from there
pub fn from(id: &str, at: Rect) {
    MOVES.with(|m| {
        m.borrow_mut().insert(
            id.to_owned(),
            Move {
                from: at,
                to: at,
                at: Instant::now(),
            },
        )
    });
    arm();
}

/// Parts that are gone are forgotten
pub fn keep(parts: &[Part]) {
    MOVES.with(|m| {
        m.borrow_mut()
            .retain(|id, _| parts.iter().any(|p| &p.id == id))
    });
}

/// Nothing is drawn as parts any more
pub fn clear() {
    MOVES.with(|m| m.borrow_mut().clear());
}

fn moved(id: &str, target: Rect, armed: bool) -> (Rect, bool) {
    MOVES.with(|m| {
        let mut m = m.borrow_mut();
        let still = presence::css_still();
        match m.get_mut(id) {
            None => {
                // new: it grows into its place out of its middle
                let (dx, dy) = (target.w * 0.06, target.h * 0.06);
                let small = Rect {
                    x: target.x + dx,
                    y: target.y + dy,
                    w: target.w - 2. * dx,
                    h: target.h - 2. * dy,
                };
                let from = if armed && !still { small } else { target };
                m.insert(
                    id.to_owned(),
                    Move {
                        from,
                        to: target,
                        at: Instant::now(),
                    },
                );
                (from, armed && !still)
            }
            Some(run) => {
                if run.to != target {
                    let (here, moving) = run.now();
                    *run = if still {
                        Move {
                            from: target,
                            to: target,
                            at: run.at,
                        }
                    } else if armed {
                        Move {
                            from: here,
                            to: target,
                            at: Instant::now(),
                        }
                    } else if moving {
                        Move { to: target, ..*run }
                    } else {
                        Move {
                            from: target,
                            to: target,
                            at: run.at,
                        }
                    };
                }
                if run.from == run.to {
                    (run.to, false)
                } else {
                    run.now()
                }
            }
        }
    })
}

pub struct Board {
    parts: Vec<Part>,
    rtl: bool,
    children: Vec<(Slot, AnyElement)>,
    /// the carried part and where the hand has it: drawn over the others
    carried: Option<(String, Rect)>,
}

pub fn board(parts: Vec<Part>, rtl: bool) -> Board {
    Board {
        parts,
        rtl,
        children: vec![],
        carried: None,
    }
}

impl Board {
    pub fn put(&mut self, slot: Slot, child: impl IntoElement) {
        self.children.push((slot, child.into_any_element()));
    }

    pub fn carry(&mut self, id: String, at: Rect) {
        self.carried = Some((id, at));
    }
}

impl Element for Board {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let now = Rect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            w: f32::from(bounds.size.width),
            h: f32::from(bounds.size.height),
        };
        let was = AREA.with(|a| a.replace(now));
        if (was.w - now.w).abs() > 0.5 || (was.h - now.h).abs() > 0.5 {
            // what is drawn by its width (columns, the clock) is drawn again
            crate::ui::kit::remeasure::redraw(window, cx);
        }
        let places = grid::places(&self.parts, now.w, now.h, self.rtl);
        let armed = ARMED.with(|a| a.replace(false));
        // the carried part is the last: over the others, and first for the hand
        if let Some((id, _)) = &self.carried
            && let Some(i) = self
                .children
                .iter()
                .position(|(s, _)| matches!(s, Slot::Part(p) if p == id))
        {
            let last = self.children.remove(i);
            self.children.push(last);
        }
        let mut moving = false;
        for (slot, child) in self.children.iter_mut() {
            let rect = match slot {
                Slot::Part(id) => match self.carried.as_ref().filter(|(c, _)| c == id) {
                    Some((_, at)) => Some(*at),
                    None => places.of(id).map(|target| {
                        let (r, m) = moved(id, target, armed);
                        moving |= m;
                        r
                    }),
                },
                Slot::Open(id) => places.of(id),
                Slot::Row(n) => places.rows.iter().find(|(i, _)| i == n).map(|(_, r)| *r),
                Slot::Cell(r, c) => places
                    .cells
                    .iter()
                    .find(|(a, b, _)| a == r && b == c)
                    .map(|(_, _, r)| *r),
            };
            let Some(r) = rect else { continue };
            // whole pixels: hairlines stay sharp
            let (x, y) = (r.x.round(), r.y.round());
            let (w, h) = ((r.x + r.w).round() - x, (r.y + r.h).round() - y);
            child.layout_as_root(
                size(
                    AvailableSpace::Definite(px(w.max(0.))),
                    AvailableSpace::Definite(px(h.max(0.))),
                ),
                window,
                cx,
            );
            child.prepaint_at(bounds.origin + point(px(x), px(y)), window, cx);
        }
        // a slot without a place is not drawn
        self.children.retain(|(slot, _)| match slot {
            Slot::Part(id) | Slot::Open(id) => places.of(id).is_some(),
            Slot::Row(n) => places.rows.iter().any(|(i, _)| i == n),
            Slot::Cell(r, c) => places.cells.iter().any(|(a, b, _)| a == r && b == c),
        });
        if moving {
            window.request_animation_frame();
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        for (_, child) in self.children.iter_mut() {
            child.paint(window, cx);
        }
    }
}

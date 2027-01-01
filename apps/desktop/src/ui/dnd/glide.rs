//! (lane dnd) FLIP for GPUI: an element that, when its laid-out place moves
//! while gliding is armed, is drawn from where it was seen last and glides
//! to its new place (the web's `el.animate([{transform: translate(delta)},
//! {transform: none}])` in `sidebarDrag.ts` `glide` and `TabStrip.tsx`
//! `slide`).
//!
//! GPUI has no transform on a div, so the glide shifts the element's
//! prepaint with `with_element_offset` (its hitbox moves along, as a CSS
//! transform's does). The laid-out place, without the shift, is kept for
//! hit testing (the web's `layoutTop`): [`layout_of`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, SharedString, Window, point, px,
};

use crate::ui::kit::motion;

/// Which way a glide moves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

#[derive(Clone)]
struct Run {
    /// visual minus laid-out place when it started
    delta: f32,
    at: Instant,
    ms: u64,
    ease: (f32, f32, f32, f32),
}

impl Run {
    fn offset(&self) -> Option<f32> {
        let ms = motion::slow(self.ms) as f32;
        let t = self.at.elapsed().as_secs_f32() * 1000. / ms.max(1.);
        if t >= 1. {
            return None;
        }
        let (a, b, c, d) = self.ease;
        Some(self.delta * (1. - motion::cubic_bezier(a, b, c, d)(t.clamp(0., 1.))))
    }
}

#[derive(Clone)]
struct Seen {
    /// laid-out place along the axis, against the reference
    pos: f32,
    /// laid-out bounds in the window (no glide shift)
    layout: Bounds<Pixels>,
    /// size along the axis
    size: Pixels,
    at: Instant,
    run: Option<Run>,
}

thread_local! {
    static SEEN: RefCell<HashMap<SharedString, Seen>> = RefCell::new(HashMap::new());
}

/// Laid-out bounds (in the window, without the glide's shift) of a keyed
/// element as last drawn.
pub fn layout_of(key: &str) -> Option<Bounds<Pixels>> {
    SEEN.with(|s| s.borrow().get(key).map(|x| x.layout))
}

/// Laid-out place along its axis (against its reference) and its size
/// along it, as last drawn (the web's `layoutTop` and `offsetHeight`).
pub fn pos_of(key: &str) -> Option<(f32, f32)> {
    SEEN.with(|s| s.borrow().get(key).map(|x| (x.pos, f32::from(x.size))))
}

/// (0058) Forget the elements whose keys match (gone for good: a closed
/// tab), so the map does not keep every key ever drawn.
pub fn forget_where(gone: impl Fn(&str) -> bool) {
    SEEN.with(|s| s.borrow_mut().retain(|k, _| !gone(k)));
}

/// Ends every running glide whose key starts with `prefix` (a drop lands
/// where the rows will be, not where they are mid-glide).
pub fn finish(prefix: &str) {
    SEEN.with(|s| {
        for (k, v) in s.borrow_mut().iter_mut() {
            if k.starts_with(prefix) {
                v.run = None;
            }
        }
    });
}

/// Wraps `child`: a move of its laid-out place while `armed` glides.
pub struct Glide {
    key: SharedString,
    child: AnyElement,
    axis: Axis,
    armed: bool,
    /// subtracted from the laid-out place (a scrolled list's offset)
    reference: f32,
    ms: u64,
    ease: (f32, f32, f32, f32),
    /// drawn at this place along its axis, wherever it is laid out
    pin: Option<f32>,
}

impl Glide {
    /// Draws it at `at` along its axis (against the reference), wherever it
    /// is laid out (a dragged tab under the pointer).
    pub fn pin(mut self, at: Option<f32>) -> Self {
        self.pin = at;
        self
    }
}

/// Starts a glide of a keyed element from `delta` (visual minus laid-out
/// place) back to its place.
pub fn kick(key: &str, delta: f32, ms: u64, ease: (f32, f32, f32, f32)) {
    if crate::ui::kit::presence::css_still() || delta.abs() < 0.5 {
        return;
    }
    SEEN.with(|s| {
        if let Some(seen) = s.borrow_mut().get_mut(key) {
            seen.run = Some(Run {
                delta,
                at: Instant::now(),
                ms,
                ease,
            });
        }
    });
}

/// `key` names the element across frames; `reference` is subtracted from
/// its place (pass the list's scroll offset so scrolling is not a move).
pub fn glide(
    key: impl Into<SharedString>,
    child: impl IntoElement,
    axis: Axis,
    armed: bool,
    reference: f32,
    ms: u64,
    ease: (f32, f32, f32, f32),
) -> Glide {
    Glide {
        key: key.into(),
        child: child.into_any_element(),
        axis,
        armed,
        reference,
        ms,
        ease,
        pin: None,
    }
}

impl Element for Glide {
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
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let pos = match self.axis {
            Axis::Vertical => f32::from(bounds.origin.y),
            Axis::Horizontal => f32::from(bounds.origin.x),
        } - self.reference;
        let size = match self.axis {
            Axis::Vertical => bounds.size.height,
            Axis::Horizontal => bounds.size.width,
        };
        let still = crate::ui::kit::presence::css_still();
        let now = Instant::now();
        let shift = SEEN.with(|s| {
            let mut s = s.borrow_mut();
            let seen = s.entry(self.key.clone()).or_insert(Seen {
                pos,
                layout: bounds,
                size,
                at: now,
                run: None,
            });
            let current = seen.run.as_ref().and_then(Run::offset);
            if current.is_none() {
                seen.run = None;
            }
            // drawn lately (not back after a long time away), and moved: glide
            // from where it was seen
            let recent = now.duration_since(seen.at) < Duration::from_secs(3);
            if self.armed && !still && recent && (seen.pos - pos).abs() >= 0.5 {
                let delta = seen.pos + current.unwrap_or(0.) - pos;
                seen.run = Some(Run {
                    delta,
                    at: now,
                    ms: self.ms,
                    ease: self.ease,
                });
            }
            seen.pos = pos;
            seen.layout = bounds;
            seen.size = size;
            seen.at = now;
            seen.run.as_ref().and_then(Run::offset).unwrap_or(0.)
        }) + self.pin.map_or(0., |at| at - pos);
        if shift.abs() < 0.01 {
            self.child.prepaint(window, cx);
            return;
        }
        window.request_animation_frame();
        let offset = match self.axis {
            Axis::Vertical => point(px(0.), px(shift)),
            Axis::Horizontal => point(px(shift), px(0.)),
        };
        window.with_element_offset(offset, |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _rl: &mut (),
        _pp: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

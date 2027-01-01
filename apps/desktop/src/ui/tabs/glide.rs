//! (lane motion) The tab strip's motion, from `TabStrip.tsx`:
//!
//! - `glide`: switching with the pointer, the front tab's tile glides from
//!   the tab that was in front to the new one (200 ms
//!   cubic-bezier(0.77, 0, 0.175, 1), left edge and width), picked up from
//!   where it is when switched again mid-way. Keyboard switches stay
//!   instant, and so does everything with reduced motion.
//! - `zTabIn`: a new tab arrives in 180 ms cubic-bezier(0.23, 1, 0.32, 1)
//!   from 4 px lower and transparent (the web's scale .97 waits for K29).
//!
//! Both are CSS-side on the web: they play whatever the Animations switch
//! says and stop with reduced motion (device or app).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt as _, AnyElement, Bounds, IntoElement, Pixels, Styled, canvas, div, px,
};

use crate::ui::frame::tok;
use crate::ui::kit::motion;
use crate::ui::kit::presence::{self, Curve};

const GLIDE_MS: u64 = 200;
const GLIDE_EASE: (f32, f32, f32, f32) = (0.77, 0., 0.175, 1.);
const IN_MS: u64 = 180;

#[derive(Clone)]
struct Glide {
    from: Bounds<Pixels>,
    to: String,
    at: Instant,
    round: u64,
}

thread_local! {
    static STRIP: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    static GLIDE: RefCell<Option<Glide>> = const { RefCell::new(None) };
    static ROUND: Cell<u64> = const { Cell::new(0) };
    /// when each tab was first drawn
    static SEEN: RefCell<HashMap<String, Instant>> = RefCell::new(HashMap::new());
    /// the tabs as last drawn (for the dev command)
    static LAST: RefCell<Vec<(String, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
}

fn running() -> Option<Glide> {
    GLIDE
        .with(|g| g.borrow().clone())
        .filter(|g| g.at.elapsed() < Duration::from_millis(motion::slow(GLIDE_MS)))
}

fn eased(t: f32) -> f32 {
    let (a, b, c, d) = GLIDE_EASE;
    motion::cubic_bezier(a, b, c, d)(t.clamp(0., 1.))
}

fn mix(a: Bounds<Pixels>, b: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    let l = |x: Pixels, y: Pixels| px(f32::from(x) + (f32::from(y) - f32::from(x)) * t);
    Bounds {
        origin: gpui::point(l(a.origin.x, b.origin.x), l(a.origin.y, b.origin.y)),
        size: gpui::size(
            l(a.size.width, b.size.width),
            l(a.size.height, b.size.height),
        ),
    }
}

/// Put in the strip (absolute, full size): where the strip is.
pub fn strip_probe() -> AnyElement {
    canvas(|b, _, _| STRIP.with(|c| c.set(Some(b))), |_, _, _, _| {})
        .absolute()
        .size_full()
        .into_any_element()
}

/// A pointer switch from `from` to `to`; `places` are the tabs as last drawn.
pub fn start(from: &str, to: &str, places: &[(String, Bounds<Pixels>)]) {
    if from == to || presence::css_still() {
        return;
    }
    let find = |id: &str| places.iter().find(|(x, _)| x == id).map(|(_, b)| *b);
    // picked up from where the tile is when switched again mid-way
    let start = match running() {
        Some(g) => match find(&g.to) {
            Some(to_b) => {
                let t = g.at.elapsed().as_secs_f32() * 1000. / motion::slow(GLIDE_MS) as f32;
                Some(mix(g.from, to_b, eased(t)))
            }
            None => find(from),
        },
        None => find(from),
    };
    let Some(start) = start else { return };
    let round = ROUND.with(|r| {
        r.set(r.get() + 1);
        r.get()
    });
    GLIDE.with(|g| {
        *g.borrow_mut() = Some(Glide {
            from: start,
            to: to.to_owned(),
            at: Instant::now(),
            round,
        })
    });
}

/// The tab the tile is gliding to (it leaves its own tile to the glide).
pub fn arriving(id: &str) -> bool {
    running().is_some_and(|g| g.to == id)
}

/// The gliding tile, drawn first in the strip so the tabs sit on it.
pub fn ghost(places: &[(String, Bounds<Pixels>)]) -> Option<AnyElement> {
    LAST.with(|l| *l.borrow_mut() = places.to_vec());
    let g = running()?;
    let strip = STRIP.with(Cell::get)?;
    let to = places.iter().find(|(x, _)| *x == g.to).map(|(_, b)| *b)?;
    let rel = |b: Bounds<Pixels>| {
        (
            f32::from(b.origin.x - strip.origin.x),
            f32::from(b.size.width),
        )
    };
    let ((fx, fw), (tx, tw)) = (rel(g.from), rel(to));
    // the time already gone (a redraw mid-way keeps the same animation)
    let anim = Animation::new(Duration::from_millis(motion::slow(GLIDE_MS))).with_easing({
        let (a, b, c, d) = GLIDE_EASE;
        motion::cubic_bezier(a, b, c, d)
    });
    Some(
        div()
            .absolute()
            .top(to.origin.y - strip.origin.y)
            .h(to.size.height)
            .left(px(fx))
            .w(px(fw))
            .rounded(px(9.))
            .bg(tok::bg_sidebar())
            .border_1()
            .border_color(tok::border_subtle())
            .with_animation(("tab-glide", g.round as usize), anim, move |d, t| {
                d.left(px(fx + (tx - fx) * t)).w(px(fw + (tw - fw) * t))
            })
            .into_any_element(),
    )
}

/// `zTabIn` on a tab the first time it is drawn.
pub fn tab_in<E>(item: E, id: &str) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    let first = SEEN.with(|s| {
        *s.borrow_mut()
            .entry(id.to_owned())
            .or_insert_with(Instant::now)
    });
    if first.elapsed() > Duration::from_millis(motion::slow(IN_MS) + 100) {
        return item.into_any_element();
    }
    presence::css_once(
        item,
        gpui::ElementId::Name(format!("tab-in:{id}").into()),
        IN_MS,
        Curve::Bezier(0.23, 1., 0.32, 1.),
        |d, t| d.opacity(t.clamp(0., 1.)).top(px(4. * (1. - t))),
    )
}

/// (0058) Forget the tabs no longer open (closed, or tabs turned off): when
/// each was first drawn, and the row's slide places (`tab-slide:<id>`).
pub fn forget_except(open: &[&str]) {
    SEEN.with(|s| s.borrow_mut().retain(|id, _| open.contains(&id.as_str())));
    LAST.with(|l| l.borrow_mut().retain(|(id, _)| open.contains(&id.as_str())));
    GLIDE.with(|g| {
        let mut g = g.borrow_mut();
        if g.as_ref().is_some_and(|x| !open.contains(&x.to.as_str())) {
            *g = None;
        }
    });
    crate::ui::dnd::glide::forget_where(|key| {
        key.strip_prefix("tab-slide:")
            .is_some_and(|id| !open.contains(&id))
    });
}

/// How many tabs the strip's motion still remembers (tests)
#[cfg(test)]
pub fn remembered() -> usize {
    SEEN.with(|s| s.borrow().len())
}

/// Dev command `kit-motion-tab-<n>`: switch to tab n as a pointer press does.
pub fn dev_switch(n: usize, cx: &mut gpui::App) {
    let Some(all) = super::tabs() else { return };
    let Some(to) = all.tabs.get(n).map(|t| t.id.clone()) else {
        return;
    };
    LAST.with(|l| start(&all.active, &to, &l.borrow()));
    super::activate(&to, cx);
}

/// A tab with `transition: background-color 0.12s ease, color 0.12s ease`
/// on hover (tabs behind the front one), then [`tab_in`]. The wrapper
/// keeps the tab's flex sizing.
pub fn hover_tab(
    id: &str,
    calm: bool,
    in_call: bool,
    fg: gpui::Hsla,
    item: gpui::Stateful<gpui::Div>,
) -> AnyElement {
    // (lane dnd) one shape for the front tab and the ones behind: a switch
    // changed the tree around the tab, so its picture was drawn anew (the
    // small box that flickered on every switch)
    HoverTab {
        id: id.to_owned(),
        calm,
        in_call,
        fg,
        item,
    }
    .into_any_element()
}

#[derive(gpui::IntoElement)]
struct HoverTab {
    id: String,
    calm: bool,
    in_call: bool,
    fg: gpui::Hsla,
    item: gpui::Stateful<gpui::Div>,
}

impl gpui::RenderOnce for HoverTab {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        use gpui::ParentElement as _;
        let (t, sensor) = presence::hover(
            gpui::ElementId::Name(format!("tab-hover:{}", self.id).into()),
            120,
            Curve::Ease,
            window,
            cx,
        );
        let item = if self.calm {
            let bg = presence::lerp_color(gpui::transparent_black(), tok::nav_hover(), t);
            let fg = if self.in_call {
                self.fg
            } else {
                presence::lerp_color(self.fg, tok::fg_primary(), t)
            };
            self.item.bg(bg).text_color(fg)
        } else {
            self.item
        };
        div()
            .relative()
            .flex()
            .flex_basis(px(232.))
            .flex_shrink_1()
            .min_w(px(96.))
            .h(px(32.))
            .child(tab_in(item.flex_1(), &self.id))
            .child(sensor)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn closed_tabs_are_forgotten() {
        let item = || gpui::div();
        let _ = super::tab_in(item(), "a");
        let _ = super::tab_in(item(), "b");
        let _ = super::tab_in(item(), "c");
        assert_eq!(super::remembered(), 3);
        super::forget_except(&["b"]);
        assert_eq!(super::remembered(), 1);
        super::forget_except(&[]);
        assert_eq!(super::remembered(), 0);
    }
}

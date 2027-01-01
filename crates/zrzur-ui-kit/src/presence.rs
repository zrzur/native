//! `components/ui/motion/MotionPresence.tsx` and the CSS transitions of the
//! web, for GPUI 0.3 (which has no CSS transitions and no `transform` on
//! a div).
//!
//! - [`presence`]: like `<MotionPresence when area>`: the content animates
//!   in, and stays drawn (with the last shown value) while it animates
//!   out. Shown again while leaving turns the exit around from where it is,
//!   as `playMotion` reverses a running animation. Plays only when the
//!   Animations switch lets it (off by default, as on the web); reduced
//!   motion makes it a short fade.
//! - [`tween`] / [`hover`]: a CSS `transition` of one value (0..1) toward a
//!   target, re-targeted from wherever it is. These follow the device's
//!   reduced motion only, as the web's CSS does (`zrzur-controls.css`: with
//!   `prefers-reduced-motion: reduce` every transition finishes at once).
//! - [`looping`]: a CSS `animation: … infinite` keyframe loop (typing dots,
//!   speaking rings, skeleton pulse); still when the device asks for less
//!   motion.
//! - [`Curve`]: the web's timing functions (`ease`, `ease-out`, the motion
//!   tokens `--z-ease-standard`, micro.ts `EASE`, the bouncy overshoot).
//!
//! Scale has no GPUI equivalent on a div, so a scale in a pose plays as a
//! small extra rise (as [`super::motion::enter`] does); colours, opacity,
//! sizes and positions animate exactly.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::motion::{self, MotionArea, MotionPhase, MotionPose, cubic_bezier, hidden_pose};
use crate::theme::Paint;

// ------------------------------------------------------------ curves

/// A CSS timing function.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// `ease`
    Ease,
    /// `ease-out`
    EaseOut,
    /// `ease-in-out`
    EaseInOut,
    /// `--z-ease-standard`: cubic-bezier(0.2, 0, 0, 1)
    Standard,
    /// micro.ts `EASE` / the controls' touch: cubic-bezier(0.2, 0.8, 0.2, 1)
    Micro,
    /// the overshoot of badges and the rail pill: cubic-bezier(0.3, 1.45, 0.55, 1)
    Bouncy,
    Bezier(f32, f32, f32, f32),
}

impl Curve {
    pub fn points(self) -> Option<(f32, f32, f32, f32)> {
        match self {
            Curve::Linear => None,
            Curve::Ease => Some((0.25, 0.1, 0.25, 1.)),
            Curve::EaseOut => Some((0., 0., 0.58, 1.)),
            Curve::EaseInOut => Some((0.42, 0., 0.58, 1.)),
            Curve::Standard => Some(motion::EASE_STANDARD),
            Curve::Micro => Some(motion::EASE_MICRO),
            Curve::Bouncy => Some((0.3, 1.45, 0.55, 1.)),
            Curve::Bezier(a, b, c, d) => Some((a, b, c, d)),
        }
    }

    /// The eased value of `t` (0..1).
    pub fn ease(self, t: f32) -> f32 {
        match self.points() {
            None => t.clamp(0., 1.),
            Some((a, b, c, d)) => cubic_bezier(a, b, c, d)(t),
        }
    }

    fn from_easing(e: motion::MotionEasing) -> Self {
        match e.curve() {
            None => Curve::Linear,
            Some((a, b, c, d)) => Curve::Bezier(a, b, c, d),
        }
    }
}

// ------------------------------------------------------------ device setting

thread_local! {
    static DEVICE_STILL: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
}

/// The device asks for less motion (`prefers-reduced-motion: reduce`):
/// every CSS transition and keyframe animation of the web finishes at once.
/// Read from the system at most every two seconds.
pub fn css_still() -> bool {
    if motion::app_reduce() {
        return true;
    }
    DEVICE_STILL.with(|c| {
        let now = Instant::now();
        match c.get() {
            Some((at, v)) if now.duration_since(at) < Duration::from_secs(2) => v,
            _ => {
                let v = motion::system_reduced();
                c.set(Some((now, v)));
                v
            }
        }
    })
}

// ------------------------------------------------------------ colour helpers

/// A colour between `a` (t = 0) and `b` (t = 1), as a CSS transition mixes
/// (sRGB, premultiplied alpha). `t` may overshoot a little (bouncy curves).
pub fn lerp_color(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0. {
        return a;
    }
    if t >= 1. {
        return b;
    }
    crate::theme::tokens::mix(b, a, t)
}

/// A [`Paint`] (flat or two-tone) between `a` and `b`.
pub fn lerp_paint(a: Paint, b: Paint, t: f32) -> Paint {
    Paint::vertical(
        lerp_color(a.top, b.top, t),
        lerp_color(a.bottom, b.bottom, t),
    )
}

/// `a + (b - a) * t`
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// ------------------------------------------------------------ tween

/// The state of one CSS transition.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    ms: u32,
    curve: Curve,
}

impl Tween {
    fn settled(v: f32) -> Self {
        Self {
            from: v,
            to: v,
            start: Instant::now(),
            ms: 0,
            curve: Curve::Linear,
        }
    }

    /// (value, still running)
    fn value(&self, now: Instant) -> (f32, bool) {
        if self.ms == 0 || self.from == self.to {
            return (self.to, false);
        }
        let t = now.duration_since(self.start).as_secs_f32() * 1000. / self.ms as f32;
        if t >= 1. {
            return (self.to, false);
        }
        (lerp(self.from, self.to, self.curve.ease(t)), true)
    }
}

/// A CSS `transition: <ms> <curve>` of one value toward `target`: returns
/// the value to draw now. A new target starts from where the value is.
/// The first draw starts at the target (CSS does not animate the first
/// style). `id` must be unique in the view.
pub fn tween(
    id: impl Into<ElementId>,
    target: f32,
    ms: u32,
    curve: Curve,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let state = window.use_keyed_state(id, cx, |_, _| Tween::settled(target));
    let now = Instant::now();
    let still = css_still();
    let current = *state.read(cx);
    let (v, _) = current.value(now);
    if current.to != target {
        let next = if still || ms == 0 {
            Tween::settled(target)
        } else {
            Tween {
                from: v,
                to: target,
                start: now,
                ms: motion::slow(ms as u64) as u32,
                curve,
            }
        };
        state.update(cx, |s, _| *s = next);
    }
    let (v, running) = state.read(cx).value(now);
    if running {
        window.request_animation_frame();
    }
    v
}

/// A hover transition: (t, sensor). `t` runs 0 → 1 over `ms` while the
/// pointer is over the element and back when it leaves. Put `sensor` as the
/// LAST child of a `relative()` element: it covers it, does not take clicks
/// and keeps the element's own `on_hover` free.
pub fn hover(
    id: impl Into<ElementId>,
    ms: u32,
    curve: Curve,
    window: &mut Window,
    cx: &mut App,
) -> (f32, AnyElement) {
    let id: ElementId = id.into();
    let flag = window.use_keyed_state((id.clone(), "hovered"), cx, |_, _| false);
    // test only: `kit-motion-hover-<part of the id>` holds the hover on
    let forced = FORCED_HOVER.with(|f| {
        f.borrow()
            .as_ref()
            .is_some_and(|f| format!("{id:?}").contains(f.as_str()))
    });
    let on = *flag.read(cx) || forced;
    let t = tween(
        (id.clone(), "hover-t"),
        if on { 1. } else { 0. },
        ms,
        curve,
        window,
        cx,
    );
    let sensor = div()
        .id((id, "hover-sensor"))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_hover(move |h, _, cx| {
            flag.update(cx, |f, cx| {
                if *f != *h {
                    *f = *h;
                    cx.notify();
                }
            })
        })
        .into_any_element();
    (t, sensor)
}

thread_local! {
    /// hover flags shared by [`touch_sensor`] and [`touch_layer`]
    static TOUCHED: std::cell::RefCell<std::collections::HashMap<SharedString, bool>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// For an element built without a `Window` that callers keep chaining
/// (a `Stateful<Div>`): put `touch_sensor(id)` as its LAST child (it must
/// be `relative()`); it reports the pointer for `id`.
pub fn touch_sensor(id: impl Into<SharedString>) -> AnyElement {
    let id: SharedString = id.into();
    div()
        .id(ElementId::Name(format!("{id}:touch-sensor").into()))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_hover({
            let id = id.clone();
            move |h, window, _| {
                let changed = TOUCHED.with(|t| t.borrow_mut().insert(id.clone(), *h) != Some(*h));
                // (lane fixJ) the press and hover of `alive` layers too
                let moved = super::alive::set_over(&id, *h);
                if changed || moved {
                    window.refresh();
                }
            }
        })
        .map(|d| super::alive::listen(d, id))
        .into_any_element()
}

/// A part of that element drawn with the eased hover `t` of `id` (0 → 1
/// over `ms`, back when the pointer leaves); see [`touch_sensor`].
pub fn touch_layer(
    id: impl Into<SharedString>,
    ms: u32,
    curve: Curve,
    build: impl FnOnce(f32) -> AnyElement + 'static,
) -> TouchLayer {
    TouchLayer {
        id: id.into(),
        ms,
        curve,
        build: Box::new(build),
    }
}

/// See [`touch_layer`].
#[derive(gpui::IntoElement)]
pub struct TouchLayer {
    id: SharedString,
    ms: u32,
    curve: Curve,
    build: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl gpui::RenderOnce for TouchLayer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = TOUCHED.with(|t| t.borrow().get(&self.id).copied().unwrap_or(false))
            || FORCED_HOVER.with(|f| {
                f.borrow()
                    .as_ref()
                    .is_some_and(|f| self.id.contains(f.as_str()))
            });
        let t = tween(
            ElementId::Name(format!("{}:touch-t", self.id).into()),
            if on { 1. } else { 0. },
            self.ms,
            self.curve,
            window,
            cx,
        );
        (self.build)(t)
    }
}

thread_local! {
    static FORCED_HOVER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, Debug)]
struct ColorTween {
    from: Hsla,
    to: Hsla,
    start: Instant,
    ms: u32,
    curve: Curve,
}

impl ColorTween {
    fn value(&self, now: Instant) -> (Hsla, bool) {
        if self.ms == 0 || self.from == self.to {
            return (self.to, false);
        }
        let t = now.duration_since(self.start).as_secs_f32() * 1000. / self.ms as f32;
        if t >= 1. {
            return (self.to, false);
        }
        (lerp_color(self.from, self.to, self.curve.ease(t)), true)
    }
}

/// A CSS `transition: background-color <ms> <curve>` (or any colour):
/// returns the colour to draw now, moving toward `target`.
pub fn tween_color(
    id: impl Into<ElementId>,
    target: Hsla,
    ms: u32,
    curve: Curve,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let state = window.use_keyed_state(id, cx, |_, _| ColorTween {
        from: target,
        to: target,
        start: Instant::now(),
        ms: 0,
        curve,
    });
    let now = Instant::now();
    let current = *state.read(cx);
    if current.to != target {
        let (shown, _) = current.value(now);
        let next = if css_still() || ms == 0 {
            ColorTween {
                from: target,
                to: target,
                start: now,
                ms: 0,
                curve,
            }
        } else {
            ColorTween {
                from: shown,
                to: target,
                start: now,
                ms: motion::slow(ms as u64) as u32,
                curve,
            }
        };
        state.update(cx, |s, _| *s = next);
    }
    let (c, running) = state.read(cx).value(now);
    if running {
        window.request_animation_frame();
    }
    c
}

/// The state pill on a list's edge: the rail's server bar
/// (`ServerList.tsx` `entryContainer:before`: 3 wide, `height 220ms
/// cubic-bezier(0.3, 1.45, 0.55, 1), background-color 160ms ease`; 8 for
/// unread, 32 open, 20 on hover). Draw it as the FIRST child of a
/// `relative()` entry: it covers the entry to see the pointer (it takes no
/// clicks) and puts the bar on the start edge, `out` px outside it.
#[derive(gpui::IntoElement)]
pub struct EdgePill {
    id: ElementId,
    rest: f32,
    hover: Option<f32>,
    color: Hsla,
    entry_h: f32,
    out: f32,
    rtl: bool,
}

impl EdgePill {
    /// `rest`: height at rest (0 hides it); `hover`: height under the
    /// pointer (None: no change).
    pub fn new(
        id: impl Into<ElementId>,
        rest: f32,
        hover: Option<f32>,
        color: Hsla,
        entry_h: f32,
        out: f32,
        rtl: bool,
    ) -> Self {
        Self {
            id: id.into(),
            rest,
            hover,
            color,
            entry_h,
            out,
            rtl,
        }
    }
}

impl gpui::RenderOnce for EdgePill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let flag = window.use_keyed_state((self.id.clone(), "pill-hover"), cx, |_, _| false);
        let hovered = *flag.read(cx);
        let target = match self.hover {
            Some(h) if hovered => h,
            _ => self.rest,
        };
        let h = tween(
            (self.id.clone(), "pill-h"),
            target,
            220,
            Curve::Bouncy,
            window,
            cx,
        )
        .max(0.);
        let color = tween_color(
            (self.id.clone(), "pill-c"),
            self.color,
            160,
            Curve::Ease,
            window,
            cx,
        );
        let bar = div()
            .absolute()
            .top(px((self.entry_h - h) / 2.))
            .w(px(3.))
            .h(px(h))
            .bg(color);
        let bar = if self.rtl {
            bar.right(px(-self.out)).rounded_l(px(4.))
        } else {
            bar.left(px(-self.out)).rounded_r(px(4.))
        };
        div()
            .id((self.id, "pill"))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_hover(move |h, _, cx| {
                flag.update(cx, |f, cx| {
                    if *f != *h {
                        *f = *h;
                        cx.notify();
                    }
                })
            })
            .when(h > 0.05, |d| d.child(bar))
    }
}

/// A speaking ring over a tile (`ParticipantTile.tsx` `speaking`: a 2px
/// `--z-presence-online` edge and a 3px glow at 25%; it lights in 90 ms and
/// fades in 300 ms, ease). Draw with [`ring`].
#[derive(gpui::IntoElement)]
pub struct Ring {
    id: ElementId,
    on: bool,
    radius: f32,
    color: Hsla,
}

impl gpui::RenderOnce for Ring {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let clear = Hsla {
            a: 0.,
            ..self.color
        };
        let ms = if self.on { 90 } else { 300 };
        let edge = tween_color(
            (self.id.clone(), "ring-edge"),
            if self.on { self.color } else { clear },
            ms,
            Curve::Ease,
            window,
            cx,
        );
        let mut glow = edge;
        glow.a *= 0.25;
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(px(self.radius))
            // the glow is a line around the tile: a shadow is also painted
            // under its own box, and this box has no fill, so it coloured
            // the whole tile and the picture on it
            .when(edge.a > 0.001, |d| {
                d.border_2().border_color(edge).child(
                    div()
                        .absolute()
                        .top(px(-5.))
                        .bottom(px(-5.))
                        .left(px(-5.))
                        .right(px(-5.))
                        .rounded(px(self.radius + 3.))
                        .border(px(3.))
                        .border_color(glow),
                )
            })
    }
}

/// `child` (a tile of fixed size) with a [`Ring`] over it.
pub fn ring(
    child: AnyElement,
    id: impl Into<ElementId>,
    on: bool,
    radius: f32,
    color: Hsla,
) -> AnyElement {
    div()
        .relative()
        .flex_none()
        .child(child)
        .child(Ring {
            id: id.into(),
            on,
            radius,
            color,
        })
        .into_any_element()
}

// ------------------------------------------------------------ presence

/// Where an element is in its enter/exit animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub opacity: f32,
    pub dx: f32,
    pub dy: f32,
}

impl Frame {
    pub const SHOWN: Frame = Frame {
        opacity: 1.,
        dx: 0.,
        dy: 0.,
    };

    fn at(pose: MotionPose, v: f32) -> Self {
        let k = 1. - v;
        // GPUI cannot scale a div: a scale reads as a little extra rise
        let shrink = (1. - pose.scale) * 40.;
        Frame {
            opacity: pose.opacity.map(|o| o + (1. - o) * v).unwrap_or(1.),
            dx: pose.x * k,
            dy: (pose.y + shrink) * k,
        }
    }

    /// Applies the frame to an element in normal flow (relative offset).
    /// Do not use on an `absolute()` element: use [`Frame::wrap`] or
    /// [`Frame::fade`].
    pub fn apply<E: Styled>(self, e: E) -> E {
        if self == Frame::SHOWN {
            return e;
        }
        e.opacity(self.opacity)
            .relative()
            .left(px(self.dx))
            .top(px(self.dy))
    }

    /// Only the opacity (backdrops, absolute elements).
    pub fn fade<E: Styled>(self, e: E) -> E {
        if self.opacity >= 1. {
            return e;
        }
        e.opacity(self.opacity)
    }

    /// The frame on a wrapper around `child` (for elements placed with
    /// `absolute()`/`anchored`).
    pub fn wrap(self, child: impl IntoElement) -> gpui::Div {
        self.apply(div()).child(child)
    }
}

struct PresenceState<T> {
    last: Option<T>,
    shown: bool,
    /// visibility 0 (hidden) .. 1 (shown)
    tween: Tween,
    /// the hidden pose of the phase that plays
    pose: MotionPose,
}

/// `<MotionPresence when={..} area={..}>`: `Some((value, frame))` while the
/// content should be drawn: the current value, or the last shown one while
/// it animates out. `appear: false` keeps content that is shown on the
/// first draw still (the web's `appear={false}`). `id` must be unique in
/// the view and stay the same while the content shows and leaves.
pub fn presence<T: Clone + 'static>(
    id: impl Into<ElementId>,
    when: Option<T>,
    area: MotionArea,
    appear: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<(T, Frame)> {
    let settings = motion::settings(cx);
    let rtl = crate::is_rtl();
    let start_shown = when.is_some();
    let state = window.use_keyed_state(id, cx, |_, _| PresenceState::<T> {
        last: None,
        shown: false,
        tween: Tween::settled(if start_shown && !appear { 1. } else { 0. }),
        pose: hidden_pose(motion::MotionStyle::Fade, motion::MotionDirection::Up, rtl),
    });
    let now = Instant::now();
    let out = state.update(cx, |s, _| {
        let (v, _) = s.tween.value(now);
        let want = when.is_some();
        if let Some(value) = when {
            s.last = Some(value);
        }
        if want != s.shown {
            s.shown = want;
            let phase = if want {
                MotionPhase::Enter
            } else {
                MotionPhase::Exit
            };
            let target = if want { 1. } else { 0. };
            match settings.resolve(area, phase) {
                Some(m) => {
                    s.pose = hidden_pose(m.style, m.direction, rtl);
                    // a turn-around takes the part of the time that is left
                    let share = (target - v).abs().clamp(0.05, 1.);
                    s.tween = Tween {
                        from: v,
                        to: target,
                        start: now,
                        ms: (m.duration as f32 * share).round() as u32,
                        curve: Curve::from_easing(m.easing),
                    };
                }
                None => s.tween = Tween::settled(target),
            }
        }
        let (v, running) = s.tween.value(now);
        if !s.shown && !running {
            s.last = None;
            return (None, false);
        }
        match s.last.clone() {
            Some(value) => (Some((value, Frame::at(s.pose, v))), running),
            None => (None, false),
        }
    });
    let (value, running) = out;
    if running {
        window.request_animation_frame();
    }
    value
}

/// A one-shot enter animation of `area` each time `key` changes (the web's
/// `motion.play(el, area, "enter")` on a page or channel switch). Wraps
/// [`motion::enter`] with an id that changes with `key`.
pub fn enter_on_change(
    e: impl IntoElement + Styled + 'static,
    id: &'static str,
    key: impl std::hash::Hash,
    area: MotionArea,
    cx: &App,
) -> AnyElement {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    motion::enter(e, (id, h.finish() as usize), area, cx)
}

/// How a gpui-component dialog enters (Dialog.tsx `MotionPresence
/// area="modals"` with the backdrop): a fade of the surface and backdrop
/// when the Animations switch lets modals animate, else at once (the web's
/// default). gpui-component cannot move a dialog up from below, so the
/// web's rise plays as its fade. Use: `dialog.entrance(dialog_entrance(cx))`.
pub fn dialog_entrance(cx: &App) -> gpui_component::dialog::DialogEntrance {
    use gpui_component::dialog::DialogEntrance;
    if motion::settings(cx)
        .resolve(MotionArea::Modals, MotionPhase::Enter)
        .is_some()
    {
        DialogEntrance::Fade
    } else {
        DialogEntrance::None
    }
}

/// micro.ts `playMicro` and the few `<Motion>` one-offs of the web: a
/// one-shot animation `f(element, t)` (t eased 0..1) that plays once per
/// `id`, and only when Animations are on and motion is not reduced
/// (`useStillMotion`); otherwise the element is drawn at its end (t = 1).
pub fn micro<E>(
    e: E,
    id: impl Into<ElementId>,
    ms: u64,
    curve: Curve,
    cx: &App,
    f: impl Fn(E, f32) -> E + 'static,
) -> AnyElement
where
    E: IntoElement + 'static,
{
    if motion::still(cx) || css_still() {
        return f(e, 1.).into_any_element();
    }
    let mut anim = Animation::new(Duration::from_millis(motion::slow(ms)));
    if let Some((a, b, c, d)) = curve.points() {
        anim = anim.with_easing(cubic_bezier(a, b, c, d));
    }
    e.with_animation(id, anim, f).into_any_element()
}

thread_local! {
    static SEND_ROUND: Cell<u64> = const { Cell::new(0) };
}

/// A message was sent: the next [`fly_send`] plays.
pub fn bump_send() {
    SEND_ROUND.with(|r| r.set(r.get() + 1));
}

/// micro.ts `flySend`: the send arrow flies off up and to the end (5px,
/// faded at 40%) and comes back from the opposite side, 280 ms
/// cubic-bezier(0.2, 0, 0, 1); mirrored in Arabic. Plays after each send,
/// only with the Animations switch on and full device motion.
pub fn fly_send(glyph: gpui::Div, cx: &App) -> AnyElement {
    let round = SEND_ROUND.with(|r| r.get());
    if round == 0 {
        return glyph.into_any_element();
    }
    let x = if super::rtl() { -5. } else { 5. };
    micro(
        glyph,
        ("composer-send-fly", round as usize),
        280,
        Curve::Standard,
        cx,
        move |g, t| {
            let (dx, dy, o) = if t < 0.4 {
                let k = t / 0.4;
                (x * k, -5. * k, 1. - k)
            } else if t < 0.41 {
                (-x, 5., 0.)
            } else {
                let k = (t - 0.41) / 0.59;
                (-x * (1. - k), 5. * (1. - k), k)
            };
            g.left(px(dx)).top(px(dy)).opacity(o)
        },
    )
}

/// An area's enter animation after `delay_ms` (the web's `delay` option,
/// for small staggers). Plays once per `id`; nothing when it should not
/// play. Use on elements in normal flow.
pub fn area_enter<E>(
    e: E,
    id: impl Into<ElementId>,
    area: MotionArea,
    delay_ms: u32,
    cx: &App,
) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    let Some(m) = motion::settings(cx).resolve(area, MotionPhase::Enter) else {
        return e.into_any_element();
    };
    let pose = hidden_pose(m.style, m.direction, crate::is_rtl());
    let curve = Curve::from_easing(m.easing);
    let total = (m.duration + delay_ms).max(1);
    let start = delay_ms as f32 / total as f32;
    e.with_animation(
        id,
        Animation::new(Duration::from_millis(total as u64)),
        move |el, t| {
            let local = if t <= start {
                0.
            } else {
                ((t - start) / (1. - start).max(1e-6)).min(1.)
            };
            Frame::at(pose, curve.ease(local)).apply(el)
        },
    )
    .into_any_element()
}

/// An area's exit animation (plays once per `id`, then stays hidden until
/// the caller stops drawing the element).
pub fn area_exit<E>(e: E, id: impl Into<ElementId>, area: MotionArea, cx: &App) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    let Some(m) = motion::settings(cx).resolve(area, MotionPhase::Exit) else {
        return e.into_any_element();
    };
    let pose = hidden_pose(m.style, m.direction, crate::is_rtl());
    let curve = Curve::from_easing(m.easing);
    e.with_animation(
        id,
        Animation::new(Duration::from_millis(m.duration.max(1) as u64)),
        move |el, t| Frame::at(pose, 1. - curve.ease(t)).apply(el),
    )
    .into_any_element()
}

// ------------------------------------------------------------ route switch

#[derive(Default)]
struct Place {
    last: Option<(String, String)>,
    round: u64,
    server_gen: u64,
    area: Option<MotionArea>,
}

thread_local! {
    static PLACE: std::cell::RefCell<Place> = std::cell::RefCell::new(Place::default());
}

/// Interface.tsx: the app's place changed (`{ server, channel }` from the
/// path). Returns (page animation id and area, channel-list animation id):
/// a new server plays "servers" on the page and the channel list, a new
/// channel plays "channels" on the page. Nothing on the first place.
pub fn place(server: &str, channel: &str) -> (Option<(u64, MotionArea)>, Option<u64>) {
    PLACE.with(|p| {
        let mut p = p.borrow_mut();
        let next = (server.to_owned(), channel.to_owned());
        match p.last.clone() {
            None => p.last = Some(next),
            Some(prev) if prev != next => {
                p.round += 1;
                if prev.0 != next.0 {
                    p.server_gen += 1;
                    p.area = Some(MotionArea::Servers);
                } else {
                    p.area = Some(MotionArea::Channels);
                }
                p.last = Some(next);
            }
            _ => {}
        }
        (
            p.area.map(|a| (p.round, a)),
            (p.server_gen > 0).then_some(p.server_gen),
        )
    })
}

// ------------------------------------------------------------ live messages

thread_local! {
    static ARRIVALS: std::cell::RefCell<std::collections::HashMap<String, Instant>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Messages.tsx `show`: a message from someone else arrived live (call from
/// the gateway handler); its row plays the "messages" enter once.
pub fn mark_arrival(id: &str) {
    ARRIVALS.with(|a| {
        let mut a = a.borrow_mut();
        a.retain(|_, at| at.elapsed() < Duration::from_millis(motion::slow(5000)));
        a.insert(id.to_owned(), Instant::now());
    })
}

/// A message row: rises in (area "messages", rise 180 smooth, only with
/// Animations on) when it just arrived live; else as it is.
pub fn arrival_enter(row: AnyElement, id: &str, cx: &App) -> AnyElement {
    // long enough for the enter to finish (the wrapper must stay while it plays)
    let fresh = ARRIVALS.with(|a| {
        a.borrow()
            .get(id)
            .is_some_and(|at| at.elapsed() < Duration::from_millis(motion::slow(1500)))
    });
    if !fresh {
        return row;
    }
    area_enter(
        div().child(row),
        ElementId::Name(format!("msg-in:{id}").into()),
        MotionArea::Messages,
        0,
        cx,
    )
}

thread_local! {
    /// messages fading out before they are removed (id -> since)
    static LEAVING: std::cell::RefCell<std::collections::HashMap<String, Instant>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A message is about to be removed (Messages.tsx, area "messages" exit,
/// fade 160 accelerate, only with Animations on): Some(ms) to wait before
/// removing it while its row fades ([`leaving`]); None to remove it now
/// (no exit animation, or the wait is over).
pub fn leave_first(id: &str, cx: &App) -> Option<u64> {
    if LEAVING.with(|l| l.borrow_mut().remove(id).is_some()) {
        return None;
    }
    let m = motion::settings(cx).resolve(MotionArea::Messages, MotionPhase::Exit)?;
    LEAVING.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|_, at| at.elapsed() < Duration::from_secs(10));
        l.insert(id.to_owned(), Instant::now());
    });
    Some(m.duration as u64)
}

/// A message row that is leaving fades out (see [`leave_first`]).
pub fn leaving(row: AnyElement, id: &str, cx: &App) -> AnyElement {
    if !LEAVING.with(|l| {
        l.borrow()
            .get(id)
            .is_some_and(|at| at.elapsed() < Duration::from_secs(10))
    }) {
        return row;
    }
    area_exit(
        div().child(row),
        ElementId::Name(format!("msg-out:{id}").into()),
        MotionArea::Messages,
        cx,
    )
}

// ------------------------------------------------------------ list toggle

/// listToggle.ts: longest stagger between items that appear together.
const STAGGER_MS: u32 = 18;
const STAGGER_ITEMS: u32 = 8;

#[derive(Clone, Copy, Default)]
struct ToggleState {
    round: u32,
    opened_at: Option<Instant>,
    closing: bool,
}

thread_local! {
    static TOGGLES: std::cell::RefCell<std::collections::HashMap<String, ToggleState>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn toggle_state(key: &str) -> ToggleState {
    TOGGLES.with(|t| t.borrow().get(key).copied().unwrap_or_default())
}

fn set_toggle_state(key: &str, f: impl FnOnce(&mut ToggleState)) {
    TOGGLES.with(|t| f(t.borrow_mut().entry(key.to_owned()).or_default()))
}

/// `useListToggle(area)` (a channel category opening and closing):
/// expanding switches first, then the new items animate in with a small
/// stagger ([`list_item`]); collapsing animates the leaving items out
/// first, then switches. Clicking again while it collapses turns the items
/// back. `toggle` flips the list's open state.
pub fn list_toggle(
    key: &str,
    area: MotionArea,
    open: bool,
    toggle: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let st = toggle_state(key);
    // reopened while closing: bring the items back, nothing to switch
    if st.closing {
        set_toggle_state(key, |s| {
            s.closing = false;
            s.round += 1;
            s.opened_at = Some(Instant::now());
        });
        cx.refresh_windows();
        return;
    }
    let exit = motion::settings(cx)
        .resolve(area, MotionPhase::Exit)
        .map(|m| m.duration)
        .unwrap_or(0);
    if open && exit > 0 {
        set_toggle_state(key, |s| {
            s.closing = true;
            s.round += 1;
            s.opened_at = None;
        });
        let round = toggle_state(key).round;
        let key = key.to_owned();
        cx.refresh_windows();
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            cx.background_executor()
                .timer(Duration::from_millis(exit as u64))
                .await;
            cx.update(|cx| {
                let st = toggle_state(&key);
                if st.closing && st.round == round {
                    set_toggle_state(&key, |s| s.closing = false);
                    toggle(cx);
                    cx.refresh_windows();
                }
            });
        })
        .detach();
        return;
    }
    set_toggle_state(key, |s| {
        s.closing = false;
        s.round += 1;
        s.opened_at = if open { None } else { Some(Instant::now()) };
    });
    toggle(cx);
    cx.refresh_windows();
}

/// One item of a list run by [`list_toggle`]: `index` among the items that
/// come and go, `kept` for items that stay when the list is collapsed
/// (they never animate).
pub fn list_item<E>(
    e: E,
    key: &str,
    area: MotionArea,
    index: usize,
    kept: bool,
    cx: &App,
) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if kept {
        return e.into_any_element();
    }
    let st = toggle_state(key);
    let id = ElementId::Name(format!("list-toggle:{key}:{}:{index}", st.round).into());
    if st.closing {
        return area_exit(e, id, area, cx);
    }
    match st.opened_at {
        // only right after opening (a list drawn again later stays still)
        Some(at) if at.elapsed() < Duration::from_millis(1200) => {
            let delay = (index as u32).min(STAGGER_ITEMS) * STAGGER_MS;
            area_enter(e, id, area, delay, cx)
        }
        _ => e.into_any_element(),
    }
}

// ------------------------------------------------------------ loops

/// A CSS `animation: <ms> <curve> infinite` loop: `f(element, t)` with t
/// the eased 0..1 of each cycle. Still (t = `rest`) when the device asks
/// for less motion, as the web's global rule stops keyframe loops.
pub fn looping<E>(
    e: E,
    id: impl Into<ElementId>,
    ms: u64,
    curve: Curve,
    rest: f32,
    f: impl Fn(E, f32) -> E + 'static,
) -> AnyElement
where
    E: IntoElement + 'static,
{
    if css_still() {
        return f(e, rest).into_any_element();
    }
    let mut anim = Animation::new(Duration::from_millis(motion::slow(ms))).repeat();
    if let Some((a, b, c, d)) = curve.points() {
        anim = anim.with_easing(cubic_bezier(a, b, c, d));
    }
    e.with_animation(id, anim, f).into_any_element()
}

thread_local! {
    static FLASHES: std::cell::RefCell<std::collections::HashMap<String, (Instant, u64)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static FLASH_ROUND: Cell<u64> = const { Cell::new(0) };
}

/// HistoryScroller `highlight`: mark message `id` as the one jumped to; its
/// row plays [`jump_flash`] (again on a second jump).
pub fn flash(id: &str) {
    let round = FLASH_ROUND.with(|r| {
        r.set(r.get() + 1);
        r.get()
    });
    FLASHES.with(|f| {
        let mut f = f.borrow_mut();
        f.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(4));
        f.insert(id.to_owned(), (Instant::now(), round));
    })
}

/// Container.tsx `highlight`: `zJumpFlash 1.6s cubic-bezier(0.2, 0, 0, 1)`,
/// an accent wash (22%, 14% at 60%, then clear) with a 3px accent bar on the
/// start edge (the right in Arabic), over a row flashed with [`flash`].
/// The device's reduced motion leaves it out (the web keeps a short tint).
pub fn jump_flash(row: AnyElement, id: &str, accent: Hsla, rtl: bool) -> AnyElement {
    let Some(round) = FLASHES.with(|f| {
        f.borrow()
            .get(id)
            .filter(|(at, _)| at.elapsed() < Duration::from_millis(motion::slow(1700)))
            .map(|(_, r)| *r)
    }) else {
        return row;
    };
    if css_still() {
        return row;
    }
    const WASH: [(f32, f32); 3] = [(0., 0.22), (0.6, 0.14), (1., 0.)];
    const EDGE: [(f32, f32); 3] = [(0., 1.), (0.6, 1.), (1., 0.)];
    let anim = Animation::new(Duration::from_millis(motion::slow(1600)));
    let cover = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .with_animation(
            ElementId::Name(format!("jump-flash:{id}:{round}").into()),
            anim,
            move |d, t| {
                let wash = keyframes_eased(&WASH, t, Curve::Standard);
                let edge = keyframes_eased(&EDGE, t, Curve::Standard);
                let bar = div().absolute().top_0().bottom_0().w(px(3.)).bg(Hsla {
                    a: accent.a * edge,
                    ..accent
                });
                d.bg(Hsla {
                    a: accent.a * wash,
                    ..accent
                })
                .child(if rtl { bar.right_0() } else { bar.left_0() })
            },
        );
    div().relative().child(row).child(cover).into_any_element()
}

/// `zBadgePop 260ms` bouncy on a count badge, as a fade (GPUI 0.3 cannot
/// scale a div): plays when `key` (the count) changes; not when the device
/// asks for less motion.
pub fn badge_pop<E>(badge: E, id: &str, key: impl std::hash::Hash) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    use std::hash::Hasher as _;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    let round = h.finish();
    css_once(
        badge,
        ElementId::Name(format!("badge-pop:{id}:{round:x}").into()),
        260,
        Curve::Bouncy,
        |d, t| d.opacity(t.clamp(0., 1.)),
    )
}

/// A CSS keyframe animation that plays once when the element appears
/// (`animation: zRiseIn 160ms … both`): `f(element, t)`, t eased 0..1.
/// Plays whatever the Animations switch says (it is CSS), and not when the
/// device asks for less motion. It plays again when the element was gone
/// for a frame, or when `id` changes.
pub fn css_once<E>(
    e: E,
    id: impl Into<ElementId>,
    ms: u64,
    curve: Curve,
    f: impl Fn(E, f32) -> E + 'static,
) -> AnyElement
where
    E: IntoElement + 'static,
{
    if css_still() {
        return f(e, 1.).into_any_element();
    }
    let mut anim = Animation::new(Duration::from_millis(motion::slow(ms)));
    if let Some((a, b, c, d)) = curve.points() {
        anim = anim.with_easing(cubic_bezier(a, b, c, d));
    }
    e.with_animation(id, anim, f).into_any_element()
}

/// `zRiseIn` (translateY(4px), opacity 0 → none) on an element in flow.
pub fn rise_in<E>(e: E, id: impl Into<ElementId>, ms: u64) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    css_once(e, id, ms, Curve::Standard, |el, t| {
        el.opacity(t).relative().top(px(4. * (1. - t)))
    })
}

/// `FlockDots.tsx`: three 3px birds in a shallow V (2px apart, 6 high, the
/// lead one 3px up), in `color`. `moving`: `zFlock 1.1s ease-in-out
/// infinite` (0/70/100% at rest, 35% up 3px), the second and third 140 and
/// 280 ms behind; still when the device asks for less motion.
pub fn flock_dots(id: impl Into<ElementId>, moving: bool, color: Hsla) -> AnyElement {
    let dot = move |lift: f32, up: f32| {
        div()
            .size(px(3.))
            .rounded_full()
            .bg(color)
            .mb(px(lift))
            .relative()
            .top(px(up))
    };
    let base = div()
        .flex()
        .items_end()
        .justify_center()
        .gap(px(2.))
        .h(px(6.))
        .flex_none();
    if !moving {
        return base
            .child(dot(0., 0.))
            .child(dot(3., 0.))
            .child(dot(0., 0.))
            .into_any_element();
    }
    const STOPS: [(f32, f32); 4] = [(0., 0.), (0.35, -3.), (0.7, 0.), (1., 0.)];
    let y = |t: f32, delay_ms: f32| {
        let p = (t - delay_ms / 1100.).rem_euclid(1.);
        keyframes_eased(&STOPS, p, Curve::EaseInOut)
    };
    looping(base, id, 1100, Curve::Linear, 0., move |d, t| {
        d.child(dot(0., y(t, 0.)))
            .child(dot(3., y(t, 140.)))
            .child(dot(0., y(t, 280.)))
    })
}

/// [`keyframes`] with a CSS `animation-timing-function`, which eases each
/// step between two keyframes.
pub fn keyframes_eased(stops: &[(f32, f32)], t: f32, curve: Curve) -> f32 {
    let Some(first) = stops.first() else {
        return 0.;
    };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let span = (b.0 - a.0).max(1e-6);
            return lerp(a.1, b.1, curve.ease((t - a.0) / span));
        }
    }
    stops.last().map(|s| s.1).unwrap_or(0.)
}

/// Keyframes `0%, a% … 100%` as a piecewise-linear lookup: `stops` are
/// (offset, value) pairs in order, from 0 to 1.
pub fn keyframes(stops: &[(f32, f32)], t: f32) -> f32 {
    let Some(first) = stops.first() else {
        return 0.;
    };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let span = (b.0 - a.0).max(1e-6);
            return lerp(a.1, b.1, (t - a.0) / span);
        }
    }
    stops.last().map(|s| s.1).unwrap_or(0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_interpolate() {
        let k = [(0., 0.), (0.35, -3.), (0.7, 0.), (1., 0.)];
        assert_eq!(keyframes(&k, 0.), 0.);
        assert!((keyframes(&k, 0.35) + 3.).abs() < 1e-5);
        assert!((keyframes(&k, 0.175) + 1.5).abs() < 1e-4);
        assert_eq!(keyframes(&k, 0.9), 0.);
    }

    #[test]
    fn tween_reaches_target() {
        let t = Tween {
            from: 0.,
            to: 1.,
            start: Instant::now() - Duration::from_secs(1),
            ms: 120,
            curve: Curve::Ease,
        };
        assert_eq!(t.value(Instant::now()), (1., false));
    }
}

// ------------------------------------------------------------ pictures

/// Attachment.tsx `arrivingPicture`: a message picture stays hidden until it
/// has loaded, then fades in (`zImageIn 280ms cubic-bezier(0.2, 0, 0, 1)`;
/// its 1.02 scale is not possible on a div). A picture already in the cache
/// shows at once (`data-instant`). `url` is what `img(..)` was given.
pub fn image_in(picture: gpui::Img, url: &str) -> ImageIn {
    ImageIn {
        picture,
        url: url.to_owned(),
    }
}

/// See [`image_in`].
#[derive(gpui::IntoElement)]
pub struct ImageIn {
    picture: gpui::Img,
    url: String,
}

impl gpui::RenderOnce for ImageIn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui::ImageCache as _;
        let (picture, url) = (self.picture, self.url);
        let resource = gpui::Resource::Uri(gpui::SharedUri::from(url.clone()));
        let cache = crate::image_cache::shared(cx);
        let loaded = cache.update(cx, |c, cx| c.load(&resource, window, cx));
        let waited = window.use_keyed_state(
            ElementId::Name(format!("img-wait:{url}").into()),
            cx,
            |_, _| false,
        );
        match loaded {
            Some(Ok(_)) if *waited.read(cx) => css_once(
                picture,
                ElementId::Name(format!("img-in:{url}").into()),
                280,
                Curve::Standard,
                |d, t| d.opacity(t),
            ),
            Some(_) => picture.into_any_element(),
            None => {
                waited.update(cx, |w, _| *w = true);
                picture.opacity(0.).into_any_element()
            }
        }
    }
}

/// `zIconSwap 240ms` bouncy (AccountBar / call card mute and deafen): a new
/// glyph arrives from half size, turned -20 degrees and faded. GPUI can
/// scale and turn an SVG: `apply` sets the transformation on it. Plays when
/// `id` changes (name the glyph in it); not with device reduced motion.
pub fn icon_swap<E>(
    icon: E,
    id: impl Into<ElementId>,
    apply: impl Fn(E, gpui::Transformation) -> E + 'static,
) -> AnyElement
where
    E: IntoElement + 'static,
{
    css_once(icon, id, 240, Curve::Bouncy, move |i, t| {
        let s = 0.5 + 0.5 * t;
        let tr = gpui::Transformation::scale(gpui::size(s, s))
            .with_rotation(gpui::radians((-20f32).to_radians() * (1. - t)))
            .with_alpha(t.clamp(0., 1.));
        apply(i, tr)
    })
}

/// `zNudge 0.36s ease` (SettingsForm save bar when leaving was held back):
/// 0 → -6px (25%) → 6px (75%) → 0, played each time `round` changes; not
/// with device reduced motion. For an element in flow.
pub fn nudge<E>(e: E, id: &str, round: u64) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if round == 0 {
        return e.into_any_element();
    }
    const X: [(f32, f32); 4] = [(0., 0.), (0.25, -6.), (0.75, 6.), (1., 0.)];
    css_once(
        e,
        ElementId::Name(format!("nudge:{id}:{round}").into()),
        360,
        Curve::Linear,
        |d, t| d.relative().left(px(keyframes_eased(&X, t, Curve::Ease))),
    )
}

/// A tile whose look follows an eased hover (`transition: background-color
/// 150ms ease` and the like) where the caller has no `Window`: `build(t)`
/// draws it with t 0 (rest) to 1 (hovered). An invisible sensor over it
/// tracks the pointer; clicks and tooltips still reach the tile.
pub fn hovered(
    id: impl Into<ElementId>,
    ms: u32,
    build: impl FnOnce(f32) -> AnyElement + 'static,
) -> Hovered {
    Hovered {
        id: id.into(),
        ms,
        build: Box::new(build),
    }
}

/// See [`hovered`].
#[derive(gpui::IntoElement)]
pub struct Hovered {
    id: ElementId,
    ms: u32,
    build: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl gpui::RenderOnce for Hovered {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, sensor) = hover(self.id, self.ms, Curve::Ease, window, cx);
        div()
            .relative()
            .flex_none()
            .child((self.build)(t))
            .child(sensor)
    }
}

/// A CSS transition where the caller has no `Window`: `build(v)` draws
/// with `v` easing toward `target` over `ms` (straight to it with device
/// reduced motion).
pub fn tweened(
    id: impl Into<ElementId>,
    target: f32,
    ms: u32,
    curve: Curve,
    build: impl FnOnce(f32) -> AnyElement + 'static,
) -> Tweened {
    Tweened {
        id: id.into(),
        target,
        ms,
        curve,
        build: Box::new(build),
    }
}

/// See [`tweened`].
#[derive(gpui::IntoElement)]
pub struct Tweened {
    id: ElementId,
    target: f32,
    ms: u32,
    curve: Curve,
    build: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl gpui::RenderOnce for Tweened {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let v = tween(self.id, self.target, self.ms, self.curve, window, cx);
        (self.build)(v)
    }
}

/// EphemeralMessages.tsx `Dots`: three 6px dots, 3px apart, `zThinking
/// 1.2s infinite ease-in-out` (0/80/100% at 30% and scale .8, 40% full),
/// the second and third 150 and 300 ms behind; the scale is the dot's size
/// in its 6px box. Still (at 30%) with device reduced motion.
pub fn thinking_dots(id: impl Into<ElementId>, color: Hsla) -> AnyElement {
    const STOPS_O: [(f32, f32); 4] = [(0., 0.3), (0.4, 1.), (0.8, 0.3), (1., 0.3)];
    const STOPS_S: [(f32, f32); 4] = [(0., 0.8), (0.4, 1.), (0.8, 0.8), (1., 0.8)];
    let dot = move |p: f32| {
        let o = keyframes_eased(&STOPS_O, p, Curve::EaseInOut);
        let k = keyframes_eased(&STOPS_S, p, Curve::EaseInOut);
        div()
            .size(px(6.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(div().size(px(6. * k)).rounded_full().bg(color).opacity(o))
    };
    let base = div().flex().items_center().gap(px(3.)).flex_none();
    looping(base, id, 1200, Curve::Linear, 0., move |d, t| {
        let at = |delay: f32| (t - delay / 1200.).rem_euclid(1.);
        d.child(dot(at(0.)))
            .child(dot(at(150.)))
            .child(dot(at(300.)))
    })
}

/// dmCall.css `z-dmcall-speak`: a 2px ring in `color` leaves a round face
/// of `size` px while its person speaks (1.2s ease-out, endless: scale 1 →
/// 1.18 as a growing inset, opacity .7 → 0). Absolute: put it in the face's
/// `relative()` box. Nothing with device reduced motion.
pub fn speak_ripple(id: impl Into<ElementId>, size: f32, color: Hsla) -> AnyElement {
    if css_still() {
        return div().into_any_element();
    }
    looping(
        div().absolute(),
        id,
        1200,
        Curve::EaseOut,
        1.,
        move |d, t| {
            let r = size / 2. + 3.;
            let out = -3. - r * 0.18 * t;
            d.top(px(out))
                .left(px(out))
                .right(px(out))
                .bottom(px(out))
                .rounded_full()
                .border_2()
                .border_color(Hsla {
                    a: color.a * 0.7 * (1. - t),
                    ..color
                })
        },
    )
}

// ------------------------------------------------------------ dev commands

/// A message fades as if removed (dev `kit-motion-leave`; back after 10 s).
pub fn dev_leave(id: &str) {
    LEAVING.with(|l| {
        l.borrow_mut().insert(id.to_owned(), Instant::now());
    });
}

/// Lane checks (`kit-motion-…`, through `kit::gallery::dev`): replay one
/// animation without clicks. `kit-motion-members` toggles the member list,
/// `kit-motion-send` flies the send arrow, `kit-motion-flash` and
/// `kit-motion-arrive` play the jump flash / live entry on the newest
/// message of the open channel.
pub fn dev(cmd: &str, cx: &mut App) {
    match cmd {
        "kit-motion-send" => bump_send(),
        // test only: hold the hover of every `presence::hover` whose id contains the text (`kit-motion-hover-off` ends it)
        c if c.starts_with("kit-motion-hover-") => {
            let part = &c["kit-motion-hover-".len()..];
            FORCED_HOVER.with(|f| *f.borrow_mut() = (part != "off").then(|| part.to_owned()));
        }
        // the app's parts (member list, Animations editor, rail, tabs, messages)
        other => {
            if !crate::host::dev(other, cx) {
                return;
            }
        }
    }
    cx.refresh_windows();
}

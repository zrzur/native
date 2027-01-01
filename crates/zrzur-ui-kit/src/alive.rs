//! Buttons that feel alive (Maher, 2026-12-19: "every button I click has an
//! animation", after Discord's desktop app): one shared set of small
//! movements for every icon button.
//!
//! - **press**: the icon shrinks while the button is held (to `Feel::press`,
//!   0.86 of its size, 90 ms ease-out) and springs back with a small
//!   overshoot on release (240 ms). A quick click still shows a press: it is
//!   held for at least [`MIN_PRESS_MS`].
//! - **lift**: on hover the icon rises a little and grows a touch (the call
//!   bar's buttons).
//! - **spin**: on hover the icon turns (the settings gear, 90 degrees).
//! - **wiggle**: on hover the icon rocks and bobs once (the red hang-up).
//! - **chevron**: the arrow beside the microphone and the headphones turns
//!   a half circle while its menu is open, and nudges toward it on hover.
//!
//! Every value is a [`super::presence::tween`], re-targeted from where it is,
//! so rapid hovers and clicks never jump or restart. Nothing moves when the
//! device or the app asks for reduced motion, or the Animations switch is
//! off (a chevron then just shows its open or closed side).
//!
//! GPUI turns and scales an SVG ([`gpui::Transformation`]), not a div or a
//! raster picture: [`Pose::transformation`] is for vector icons
//! ([`vector`]); [`place`] moves and scales a raster icon (no turn).
//!
//! Use: put [`sensor`] (or `presence::touch_sensor`, the same) as the last
//! child of the `relative()` button, and draw the icon inside
//! [`layer`]`(id, feel, |pose| …)` with the same `id`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Div, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, Styled, Svg, Window, div, px, svg,
};

use super::presence::{Curve, css_still, keyframes_eased, tween};

/// Pressing in
pub const PRESS_IN_MS: u32 = 90;
/// Springing back after the release (with a small overshoot)
pub const PRESS_OUT_MS: u32 = 240;
/// A click shorter than this still shows the whole press
pub const MIN_PRESS_MS: u64 = 100;
/// Hover lift, grow and spin
pub const HOVER_MS: u32 = 200;
/// A chevron turning as its menu opens or closes
pub const TURN_MS: u32 = 220;
/// The hang-up button's one wiggle
pub const WIGGLE_MS: u64 = 560;

/// The release spring: overshoots a little past rest, then settles.
pub const SPRING: Curve = Curve::Bezier(0.34, 1.56, 0.64, 1.);

/// What a button's icon does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// The icon's scale at a full press (1: no press)
    pub press: f32,
    /// Extra scale on hover (0.06: 6% bigger)
    pub grow: f32,
    /// Pixels up on hover
    pub lift: f32,
    /// Degrees turned on hover (clockwise)
    pub spin: f32,
    /// One rock-and-bob when the pointer arrives
    pub wiggle: bool,
    /// A chevron: whether its menu is open (a half turn)
    pub open: Option<bool>,
}

impl Feel {
    /// Only the press (most icon buttons).
    pub const fn press() -> Self {
        Self {
            press: 0.86,
            grow: 0.,
            lift: 0.,
            spin: 0.,
            wiggle: false,
            open: None,
        }
    }
    /// Press, and on hover a small rise and grow (the call bar).
    pub const fn lift() -> Self {
        Self {
            grow: 0.06,
            lift: 1.5,
            ..Self::press()
        }
    }
    /// Press, and on hover a turn of `deg` degrees (the settings gear).
    pub const fn spin(deg: f32) -> Self {
        Self {
            spin: deg,
            ..Self::press()
        }
    }
    /// Press, and one wiggle as the pointer arrives (hang up).
    pub const fn wiggle() -> Self {
        Self {
            wiggle: true,
            ..Self::press()
        }
    }
    /// A menu's chevron: a half turn while `open`, a nudge up on hover.
    pub const fn chevron(open: bool) -> Self {
        Self {
            lift: 1.5,
            open: Some(open),
            ..Self::press()
        }
    }
    /// A lighter press for wide buttons and rows (text buttons, tabs).
    pub const fn soft() -> Self {
        Self {
            press: 0.94,
            ..Self::press()
        }
    }
}

// ------------------------------------------------------------ the gear

/// (lane fixQ) The settings gear, the same everywhere (Maher, 2026-12-19:
/// every settings button turns, not only some): a quarter turn as the
/// pointer arrives, the press while held. Buttons get it from their icon
/// name ([`feel_for`]) or draw the gear with [`gear`], so a new gear turns
/// without anyone remembering to ask for it.
pub const GEAR: Feel = Feel::spin(90.);

/// Whether an icon name is the settings gear (the registry's `gear-six`,
/// the menus' `settings` / `settings-fill`).
pub fn is_gear(icon: &str) -> bool {
    matches!(icon, "gear-six" | "gear" | "settings" | "settings-fill")
}

/// How an icon button moves, by its icon: the gear turns, the rest press.
pub fn feel_for(icon: &str) -> Feel {
    if is_gear(icon) { GEAR } else { Feel::press() }
}

/// The settings gear of button `id`, `size` px (the web's outline) in
/// `rest`, easing to `hover` as the pointer arrives, turning with the
/// button: put [`sensor`]`(id)` as the last child of the `relative()`
/// button (or let an existing `touch_sensor` with the same id do it).
pub fn gear(id: impl Into<SharedString>, size: f32, rest: Hsla, hover: Hsla) -> Layer {
    layer(id, GEAR, move |pose| {
        let color = super::presence::lerp_color(rest, hover, pose.hover.clamp(0., 1.));
        vector(
            super::icon::drawing("gear-six").unwrap_or("<svg></svg>"),
            size,
            color,
            1.5,
            false,
        )
        .with_transformation(pose.transformation())
        .into_any_element()
    })
}

/// Where the icon is drawn now, relative to rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub scale: f32,
    /// degrees, clockwise
    pub turn: f32,
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
    /// The eased press (0 rest, 1 held; a little below 0 on the spring
    /// back): a tile's fill can give in with it ([`give`]).
    pub press: f32,
    /// The eased hover (0..1): a fill or a colour can follow it.
    pub hover: f32,
}

impl Pose {
    pub const REST: Pose = Pose {
        scale: 1.,
        turn: 0.,
        dx: 0.,
        dy: 0.,
        alpha: 1.,
        press: 0.,
        hover: 0.,
    };

    /// This pose, then `other` on top (scales and alphas multiply, turns and
    /// moves add): an icon swap inside a pressed button.
    pub fn then(self, other: Pose) -> Pose {
        Pose {
            scale: self.scale * other.scale,
            turn: self.turn + other.turn,
            dx: self.dx + other.dx,
            dy: self.dy + other.dy,
            alpha: self.alpha * other.alpha,
            press: self.press.max(other.press),
            hover: self.hover.max(other.hover),
        }
    }

    /// For a vector icon (`svg().with_transformation`), around its centre.
    pub fn transformation(self) -> gpui::Transformation {
        gpui::Transformation::scale(gpui::size(self.scale, self.scale))
            .with_rotation(gpui::radians(self.turn.to_radians()))
            .with_translation(gpui::point(px(self.dx), px(self.dy)))
            .with_alpha(self.alpha.clamp(0., 1.))
    }

    pub fn is_rest(self) -> bool {
        self == Pose::REST
    }
}

/// The wiggle at `t` (0..1 of [`WIGGLE_MS`]): (degrees, pixels down).
/// Rocks -14 → 11 → -7 → 3 → 0 and bobs up 2.5 px, then rests.
pub fn wiggle_at(t: f32) -> (f32, f32) {
    const TURN: [(f32, f32); 6] = [
        (0., 0.),
        (0.15, -14.),
        (0.35, 11.),
        (0.55, -7.),
        (0.75, 3.),
        (1., 0.),
    ];
    const BOB: [(f32, f32); 5] = [(0., 0.), (0.2, -2.5), (0.45, 0.5), (0.7, -1.), (1., 0.)];
    if !(0. ..1.).contains(&t) {
        return (0., 0.);
    }
    (
        keyframes_eased(&TURN, t, Curve::EaseInOut),
        keyframes_eased(&BOB, t, Curve::EaseInOut),
    )
}

/// `zIconSwap` (`presence::icon_swap`) at `t`: a new glyph arrives from
/// half size, turned -20 degrees and faded; stack a button's pose on it
/// with [`Pose::then`].
pub fn swap_pose(t: f32) -> Pose {
    Pose {
        scale: 0.5 + 0.5 * t,
        turn: -20. * (1. - t),
        alpha: t.clamp(0., 1.),
        ..Pose::REST
    }
}

/// The pose for `feel` at hover `h`, press `p`, wiggle progress `w`
/// (1 or more: none) and open `o` (each 0..1, eased already; `p` may
/// overshoot below 0 on the release spring).
pub fn pose(feel: Feel, h: f32, p: f32, w: f32, o: f32) -> Pose {
    let scale = (1. + feel.grow * h) * (1. - (1. - feel.press) * p);
    let mut turn = feel.spin * h + 180. * o;
    let mut dy = -feel.lift * h;
    if feel.wiggle {
        let (r, y) = wiggle_at(w);
        turn += r * h.max(0.);
        dy += y * h.max(0.);
    }
    // an open chevron points down: its hover nudge goes down with it
    if feel.open.is_some() {
        dy *= 1. - 2. * o;
    }
    Pose {
        scale,
        turn,
        dx: 0.,
        dy,
        alpha: 1.,
        press: p,
        hover: h,
    }
}

/// How far (px, each side) a tile's fill gives in at `press`: up to
/// `side` × 2.5% (a 48 px tile: 1.2 px a side, as a 0.95 scale), and a
/// hair outward on the spring back.
pub fn give(side: f32, press: f32) -> f32 {
    side * 0.025 * press.max(-0.2)
}

// ------------------------------------------------------------ pointer state

#[derive(Clone, Copy, Debug, Default)]
struct Touch {
    over: bool,
    down: bool,
    down_at: Option<Instant>,
    wiggle_at: Option<Instant>,
}

thread_local! {
    static TOUCH: RefCell<HashMap<SharedString, Touch>> = RefCell::new(HashMap::new());
}

fn touch(id: &SharedString) -> Touch {
    // test only: `alive-hover <part>` / `alive-press <part>` hold buttons
    // whose id has <part> hovered (and pressed)
    if let Some((part, press)) = FORCED.with(|f| f.borrow().clone())
        && id.contains(part.as_str())
    {
        set_over(id, true);
        set_down(id, press);
    }
    TOUCH.with(|t| t.borrow().get(id).copied().unwrap_or_default())
}

thread_local! {
    static FORCED: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
}

/// Development commands (debug builds, `devtools.rs`): `alive-hover
/// <part of an id>`, `alive-press <part>`, `alive-off` (everything back
/// to rest). Hover and press without a pointer, to look at the motion.
pub fn dev(cmd: &str, arg: &str, cx: &mut App) {
    FORCED.with(|f| {
        *f.borrow_mut() = match cmd {
            "alive-hover" => Some((arg.to_owned(), false)),
            "alive-press" => Some((arg.to_owned(), true)),
            _ => None,
        }
    });
    if cmd == "alive-off" {
        TOUCH.with(|t| t.borrow_mut().clear());
    }
    cx.refresh_windows();
}

fn update(id: &SharedString, f: impl FnOnce(&mut Touch)) -> bool {
    TOUCH.with(|t| {
        let mut map = t.borrow_mut();
        // buttons of messages scrolled away: forget the ones at rest
        if map.len() > 2_000 {
            map.retain(|_, v| v.over || v.down);
        }
        let entry = map.entry(id.clone()).or_default();
        let before = (entry.over, entry.down, entry.down_at, entry.wiggle_at);
        f(entry);
        before != (entry.over, entry.down, entry.down_at, entry.wiggle_at)
    })
}

/// The pointer arrived at (`true`) or left `id`.
pub fn set_over(id: &SharedString, over: bool) -> bool {
    let now = Instant::now();
    update(id, |t| {
        if over && !t.over {
            // a wiggle plays to its end: arriving again mid-way does not restart it
            let playing = t
                .wiggle_at
                .is_some_and(|at| now.duration_since(at) < Duration::from_millis(WIGGLE_MS));
            if !playing {
                t.wiggle_at = Some(now);
            }
        }
        t.over = over;
        if !over {
            t.down = false;
        }
    })
}

/// The main button went down (`true`) or up on `id`.
pub fn set_down(id: &SharedString, down: bool) -> bool {
    update(id, |t| {
        if down && !t.down {
            t.down_at = Some(Instant::now());
        }
        t.down = down;
    })
}

/// Hover and press for `id`: put it as the LAST child of the `relative()`
/// button. It covers the button, does not take its clicks, and keeps its
/// own hover free.
pub fn sensor(id: impl Into<SharedString>) -> AnyElement {
    super::presence::touch_sensor(id)
}

/// The sensor's listeners, for `presence::touch_sensor`.
pub(crate) fn listen(d: gpui::Stateful<Div>, id: SharedString) -> gpui::Stateful<Div> {
    let (a, b, c) = (id.clone(), id.clone(), id);
    d.on_mouse_down(MouseButton::Left, move |_, window, _| {
        if set_down(&a, true) {
            window.refresh();
        }
    })
    .on_mouse_up(MouseButton::Left, move |_, window, _| {
        if set_down(&b, false) {
            window.refresh();
        }
    })
    .on_mouse_up_out(MouseButton::Left, move |_, window, _| {
        if set_down(&c, false) {
            window.refresh();
        }
    })
}

// ------------------------------------------------------------ the layer

/// The icon of button `id` drawn by `build(pose)`; see the module notes.
pub fn layer(
    id: impl Into<SharedString>,
    feel: Feel,
    build: impl FnOnce(Pose) -> AnyElement + 'static,
) -> Layer {
    Layer {
        id: id.into(),
        feel,
        build: Box::new(build),
    }
}

/// See [`layer`].
#[derive(gpui::IntoElement)]
pub struct Layer {
    id: SharedString,
    feel: Feel,
    build: Box<dyn FnOnce(Pose) -> AnyElement>,
}

/// Whether button motion is off: reduced motion (device or app) or the
/// Animations switch.
pub fn off(cx: &App) -> bool {
    css_still() || super::motion::still(cx)
}

impl gpui::RenderOnce for Layer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pose = now(&self.id, self.feel, window, cx);
        (self.build)(pose)
    }
}

/// The pose of button `id` now (what [`layer`] draws with), for a caller
/// that has a `Window`: asks for frames while it moves.
pub fn now(id: &SharedString, feel: Feel, window: &mut Window, cx: &mut App) -> Pose {
    {
        let open = feel.open.map_or(0., |o| if o { 1. } else { 0. });
        if off(cx) {
            return pose(feel, 0., 0., 1., open);
        }
        let t = touch(id);
        let now = Instant::now();
        let key = |part: &str| ElementId::Name(format!("{id}:alive-{part}").into());
        // a quick click is held long enough to be seen
        let held = !t.down
            && t.down_at
                .is_some_and(|at| now.duration_since(at) < Duration::from_millis(MIN_PRESS_MS));
        if held {
            window.request_animation_frame();
        }
        let pressing = t.down || held;
        let p = tween(
            key("p"),
            if pressing { 1. } else { 0. },
            if pressing { PRESS_IN_MS } else { PRESS_OUT_MS },
            if pressing { Curve::EaseOut } else { SPRING },
            window,
            cx,
        );
        let h = tween(
            key("h"),
            if t.over { 1. } else { 0. },
            HOVER_MS,
            Curve::Standard,
            window,
            cx,
        );
        let o = if feel.open.is_some() {
            tween(key("o"), open, TURN_MS, Curve::Standard, window, cx)
        } else {
            0.
        };
        let w = match (feel.wiggle, t.wiggle_at) {
            (true, Some(at)) => {
                let w = now.duration_since(at).as_secs_f32() * 1000.
                    / super::motion::slow(WIGGLE_MS) as f32;
                if w < 1. {
                    window.request_animation_frame();
                }
                w
            }
            _ => 1.,
        };
        pose(feel, h, p, w, o)
    }
}

// ------------------------------------------------------------ icons

thread_local! {
    static MASKS: RefCell<HashMap<(usize, usize, u32, bool), Arc<[u8]>>> = RefCell::new(HashMap::new());
}

/// An outline drawing (a 24-unit SVG with `currentColor` strokes) as a
/// vector icon `size` px in `color`, which [`Pose::transformation`] can
/// turn and scale. `stroke`: the stroke width (1.5 is the web's outline);
/// `flip` mirrors it (right-to-left arrows).
pub fn vector(drawing: &'static str, size: f32, color: Hsla, stroke: f32, flip: bool) -> Svg {
    let key = (
        drawing.as_ptr() as usize,
        drawing.len(),
        stroke.to_bits(),
        flip,
    );
    let bytes = MASKS.with(|m| {
        m.borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let start = drawing.find("<svg").and_then(|i| drawing[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
                let end = drawing.rfind("</svg>").unwrap_or(drawing.len());
                // GPUI paints an SVG as a mask in the text colour
                let body = drawing[start..end].replace("currentColor", "#000");
                let flip = if flip { super::icon::FLIP } else { "" };
                Arc::from(
                    format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none"><g stroke-width="{stroke}"{flip}>{body}</g></svg>"#
                    )
                    .into_bytes(),
                )
            })
            .clone()
    });
    svg()
        .data(&bytes)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// A raster icon `size` px moved and scaled by `pose` in a box of its own
/// size (a raster cannot turn; layout does not move).
pub fn place(pose: Pose, size: f32, picture: gpui::Img) -> Div {
    let s = size * pose.scale;
    let off = (size - s) / 2.;
    div().relative().flex_none().size(px(size)).child(
        picture
            .absolute()
            .size(px(s))
            .left(px(off + pose.dx))
            .top(px(off + pose.dy))
            .opacity(pose.alpha),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_is_rest() {
        for f in [
            Feel::press(),
            Feel::lift(),
            Feel::spin(90.),
            Feel::wiggle(),
            Feel::chevron(false),
            Feel::soft(),
        ] {
            assert!(pose(f, 0., 0., 1., 0.).is_rest(), "{f:?}");
        }
    }

    #[test]
    fn a_tile_gives_in_a_little() {
        assert_eq!(give(48., 0.), 0.);
        assert!((give(48., 1.) - 1.2).abs() < 1e-5);
        assert!(give(48., -0.1) < 0. && give(48., -5.) >= -0.25);
    }

    #[test]
    fn press_shrinks_and_the_spring_overshoots() {
        let full = pose(Feel::press(), 0., 1., 1., 0.);
        assert!((full.scale - 0.86).abs() < 1e-5);
        // the release curve goes past rest, so the icon grows a hair over 1
        let past = (0..=100)
            .map(|i| SPRING.ease(i as f32 / 100.))
            .fold(0f32, f32::max);
        assert!(past > 1.02, "{past}");
        let p = 1. - past; // press value at the overshoot
        assert!(pose(Feel::press(), 0., p, 1., 0.).scale > 1.);
        assert!(SPRING.ease(1.) == 1. && SPRING.ease(0.) == 0.);
    }

    #[test]
    fn hover_moves_by_feel() {
        let lift = pose(Feel::lift(), 1., 0., 1., 0.);
        assert!((lift.dy + 1.5).abs() < 1e-5 && (lift.scale - 1.06).abs() < 1e-5);
        assert_eq!(pose(Feel::spin(90.), 1., 0., 1., 0.).turn, 90.);
        assert_eq!(pose(Feel::spin(90.), 0.5, 0., 1., 0.).turn, 45.);
        // (lane fixQ) every gear turns the same, the other icons only press
        assert_eq!(feel_for("gear-six"), GEAR);
        assert_eq!(feel_for("settings"), GEAR);
        assert_eq!(feel_for("microphone"), Feel::press());
        assert_eq!(pose(GEAR, 1., 0., 1., 0.).turn, 90.);
    }

    #[test]
    fn chevron_turns_with_its_menu_and_nudges_toward_it() {
        let closed = pose(Feel::chevron(false), 1., 0., 1., 0.);
        let open = pose(Feel::chevron(true), 1., 0., 1., 1.);
        assert_eq!(open.turn, 180.);
        assert!(closed.dy < 0. && open.dy > 0.);
    }

    #[test]
    fn wiggle_rocks_then_rests() {
        assert_eq!(wiggle_at(0.), (0., 0.));
        assert_eq!(wiggle_at(1.), (0., 0.));
        assert_eq!(wiggle_at(3.), (0., 0.));
        let (r, _) = wiggle_at(0.15);
        assert!((r + 14.).abs() < 1e-4);
        // both ways
        let turns: Vec<f32> = (0..100).map(|i| wiggle_at(i as f32 / 100.).0).collect();
        assert!(turns.iter().any(|t| *t < -10.) && turns.iter().any(|t| *t > 8.));
        // the leaving pointer damps it: no wiggle at hover 0
        assert!(pose(Feel::wiggle(), 0., 0., 0.15, 0.).is_rest());
    }

    #[test]
    fn poses_stack() {
        let a = Pose {
            scale: 0.5,
            turn: 10.,
            dx: 1.,
            dy: 2.,
            alpha: 0.5,
            ..Pose::REST
        };
        let b = Pose {
            scale: 2.,
            turn: 5.,
            dx: 1.,
            dy: -2.,
            alpha: 0.5,
            ..Pose::REST
        };
        let c = a.then(b);
        assert_eq!(
            (c.scale, c.turn, c.dx, c.dy, c.alpha),
            (1., 15., 2., 0., 0.25)
        );
        assert!(Pose::REST.then(Pose::REST).is_rest());
    }

    #[test]
    fn timings_stay_short() {
        for ms in [PRESS_IN_MS, PRESS_OUT_MS, HOVER_MS, TURN_MS] {
            assert!((80..=250).contains(&ms), "{ms}");
        }
        assert!(MIN_PRESS_MS <= 120);
    }
}

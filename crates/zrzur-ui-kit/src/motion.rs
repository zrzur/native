//! `components/ui/motion` (presets.ts, engine.ts, micro.ts) and the Motion
//! store: the areas that animate, their styles, durations and curves, the
//! Animations switch (off by default, as on the web) and Reduce motion
//! (follow the device / on / off). [`enter`] plays an area's enter
//! animation on any element with GPUI's `with_animation`.
//!
//! GPUI animates opacity, position and size, not transforms or blur, so
//! `scale`, `pop` and `unfold` play as a fade with a small move, and `blur`
//! as a fade. Durations, curves and directions are the web's.

use std::time::Duration;

use gpui::{Animation, AnimationExt as _, App, ElementId, IntoElement, Styled, px};

// ------------------------------------------------------------ presets

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotionArea {
    Servers,
    Channels,
    Settings,
    Popouts,
    ContextMenus,
    Tooltips,
    Messages,
    ChannelList,
    Modals,
    Backdrop,
    Panels,
}

pub const MOTION_AREAS: [MotionArea; 11] = [
    MotionArea::Servers,
    MotionArea::Channels,
    MotionArea::Settings,
    MotionArea::Popouts,
    MotionArea::ContextMenus,
    MotionArea::Tooltips,
    MotionArea::Messages,
    MotionArea::ChannelList,
    MotionArea::Modals,
    MotionArea::Backdrop,
    MotionArea::Panels,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionPhase {
    Enter,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionStyle {
    None,
    Fade,
    Slide,
    Scale,
    Blur,
    Rise,
    Glide,
    Pop,
    Unfold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionDirection {
    Up,
    Down,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionEasing {
    Smooth,
    Settle,
    Accelerate,
    Even,
    Bouncy,
    Linear,
}

impl MotionEasing {
    /// `EASING_CURVES` as cubic-bezier control points (linear = None).
    pub fn curve(self) -> Option<(f32, f32, f32, f32)> {
        match self {
            MotionEasing::Smooth => Some((0.2, 0., 0., 1.)),
            MotionEasing::Settle => Some((0., 0., 0.2, 1.)),
            MotionEasing::Accelerate => Some((0.4, 0., 1., 1.)),
            MotionEasing::Even => Some((0.65, 0., 0.35, 1.)),
            MotionEasing::Bouncy => Some((0.3, 1.45, 0.55, 1.)),
            MotionEasing::Linear => None,
        }
    }
}

/// `--z-ease-standard`: cubic-bezier(0.2, 0, 0, 1)
pub const EASE_STANDARD: (f32, f32, f32, f32) = (0.2, 0., 0., 1.);
/// micro.ts `EASE`
pub const EASE_MICRO: (f32, f32, f32, f32) = (0.2, 0.8, 0.2, 1.);
/// `--z-motion-fast`, `--z-motion-base`
pub const FAST_MS: u64 = 120;
pub const BASE_MS: u64 = 220;
pub const MAX_DURATION: u32 = 800;
/// Longest animation while motion is reduced
pub const REDUCED_MAX_DURATION: u32 = 120;
/// engine.ts `SHEET_MS`
pub const SHEET_MS: (u32, u32) = (220, 160);

/// CSS `cubic-bezier(x1, y1, x2, y2)` as an easing function for GPUI.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32) -> impl Fn(f32) -> f32 + Clone {
    move |t: f32| {
        if t <= 0. {
            return 0.;
        }
        if t >= 1. {
            return 1.;
        }
        let bx =
            |s: f32| 3. * (1. - s) * (1. - s) * s * x1 + 3. * (1. - s) * s * s * x2 + s * s * s;
        let by =
            |s: f32| 3. * (1. - s) * (1. - s) * s * y1 + 3. * (1. - s) * s * s * y2 + s * s * s;
        let dx = |s: f32| {
            3. * (1. - s) * (1. - s) * x1 + 6. * (1. - s) * s * (x2 - x1) + 3. * s * s * (1. - x2)
        };
        // Newton, then bisection when the slope is flat
        let mut s = t;
        for _ in 0..8 {
            let err = bx(s) - t;
            if err.abs() < 1e-4 {
                return by(s);
            }
            let d = dx(s);
            if d.abs() < 1e-6 {
                break;
            }
            s = (s - err / d).clamp(0., 1.);
        }
        let (mut lo, mut hi) = (0f32, 1f32);
        for _ in 0..24 {
            s = (lo + hi) / 2.;
            if bx(s) < t { lo = s } else { hi = s }
        }
        by(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseSettings {
    pub style: MotionStyle,
    pub duration: u32,
    pub easing: MotionEasing,
    pub direction: MotionDirection,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaSettings {
    pub enabled: bool,
    pub enter: PhaseSettings,
    pub exit: PhaseSettings,
}

const fn phase(
    style: MotionStyle,
    duration: u32,
    easing: MotionEasing,
    direction: MotionDirection,
) -> PhaseSettings {
    PhaseSettings {
        style,
        duration,
        easing,
        direction,
    }
}

/// `AREA_DEFINITIONS[area]`: (phases that animate: enter only?, origin, defaults)
pub fn area_definition(area: MotionArea) -> (bool, &'static str, AreaSettings) {
    use MotionDirection::*;
    use MotionEasing::*;
    use MotionStyle::*;
    let a = |enter, exit| AreaSettings {
        enabled: true,
        enter,
        exit,
    };
    match area {
        MotionArea::Servers => (
            true,
            "50% 0",
            a(
                phase(Rise, 200, Smooth, Up),
                phase(Fade, 120, Accelerate, Up),
            ),
        ),
        MotionArea::Channels => (
            true,
            "50% 0",
            a(
                phase(Fade, 140, Settle, Up),
                phase(Fade, 100, Accelerate, Up),
            ),
        ),
        MotionArea::Settings => (
            true,
            "50% 0",
            a(
                phase(Glide, 180, Smooth, Up),
                phase(Fade, 100, Accelerate, Up),
            ),
        ),
        MotionArea::Popouts => (
            false,
            "0 0",
            a(
                phase(Scale, 150, Smooth, Up),
                phase(Fade, 100, Accelerate, Up),
            ),
        ),
        MotionArea::ContextMenus => (
            false,
            "0 0",
            a(
                phase(Fade, 100, Smooth, Up),
                phase(Fade, 90, Accelerate, Up),
            ),
        ),
        MotionArea::Tooltips => (
            false,
            "50% 100%",
            a(
                phase(Rise, 110, Settle, Up),
                phase(Fade, 80, Accelerate, Up),
            ),
        ),
        MotionArea::Messages => (
            false,
            "0 100%",
            a(
                phase(Rise, 180, Smooth, Up),
                phase(Fade, 160, Accelerate, Up),
            ),
        ),
        MotionArea::ChannelList => (
            false,
            "0 0",
            a(
                phase(Slide, 150, Smooth, Down),
                phase(Fade, 110, Accelerate, Up),
            ),
        ),
        MotionArea::Modals => (
            false,
            "50% 50%",
            a(
                phase(Rise, 180, Smooth, Up),
                phase(Scale, 120, Accelerate, Up),
            ),
        ),
        MotionArea::Backdrop => (
            false,
            "50% 50%",
            a(
                phase(Fade, 160, Settle, Up),
                phase(Fade, 140, Accelerate, Up),
            ),
        ),
        MotionArea::Panels => (
            false,
            "100% 0",
            a(
                phase(Slide, 190, Smooth, End),
                phase(Slide, 140, Accelerate, End),
            ),
        ),
    }
}

/// The hidden end of an animation (`MotionPose`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionPose {
    pub opacity: Option<f32>,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub blur: f32,
}

fn along(direction: MotionDirection, distance: f32, rtl: bool) -> (f32, f32) {
    match direction {
        MotionDirection::Up => (0., distance),
        MotionDirection::Down => (0., -distance),
        MotionDirection::Start => (if rtl { distance } else { -distance }, 0.),
        MotionDirection::End => (if rtl { -distance } else { distance }, 0.),
    }
}

/// `hiddenPose(style, direction, rtl)`
pub fn hidden_pose(style: MotionStyle, direction: MotionDirection, rtl: bool) -> MotionPose {
    let p = |opacity: f32, (x, y): (f32, f32), scale: f32, blur: f32| MotionPose {
        opacity: Some(opacity),
        x,
        y,
        scale,
        blur,
    };
    match style {
        MotionStyle::None => MotionPose {
            scale: 1.,
            ..Default::default()
        },
        MotionStyle::Fade => p(0., (0., 0.), 1., 0.),
        MotionStyle::Slide => p(0., along(direction, 24., rtl), 1., 0.),
        MotionStyle::Scale => p(0., (0., 0.), 0.94, 0.),
        MotionStyle::Blur => p(0., (0., 0.), 1., 10.),
        MotionStyle::Rise => p(0., (0., 8.), 0.98, 0.),
        MotionStyle::Glide => p(0., along(direction, 12., rtl), 1., 3.),
        MotionStyle::Pop => p(0., (0., 0.), 0.82, 0.),
        MotionStyle::Unfold => p(0., (0., 0.), 0.72, 0.),
    }
}

/// What plays after the switch and reduced motion (`ResolvedMotion`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedMotion {
    pub style: MotionStyle,
    pub duration: u32,
    pub easing: MotionEasing,
    pub direction: MotionDirection,
}

/// `resolveMotion`: None when nothing should play.
pub fn resolve_motion(
    area: MotionArea,
    ph: MotionPhase,
    settings: &AreaSettings,
    reduced: bool,
) -> Option<ResolvedMotion> {
    let (enter_only, _, _) = area_definition(area);
    if !settings.enabled || (enter_only && ph == MotionPhase::Exit) {
        return None;
    }
    let v = if ph == MotionPhase::Enter {
        settings.enter
    } else {
        settings.exit
    };
    if v.style == MotionStyle::None || v.duration == 0 {
        return None;
    }
    if reduced {
        return Some(ResolvedMotion {
            style: MotionStyle::Fade,
            duration: v.duration.min(REDUCED_MAX_DURATION),
            easing: MotionEasing::Linear,
            direction: v.direction,
        });
    }
    Some(ResolvedMotion {
        style: v.style,
        duration: v.duration,
        easing: v.easing,
        direction: v.direction,
    })
}

// ------------------------------------------------------------ the store

/// Reduce motion: follow the device, on, off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ReduceMotion {
    #[default]
    System,
    On,
    Off,
}

/// The Animations switch (`MotionMode`): off, automatic, on (the native default).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MotionMode {
    #[default]
    Off,
    Auto,
    On,
}

/// The Motion store.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionSettings {
    pub mode: MotionMode,
    pub reduce: ReduceMotion,
    pub areas: Vec<(MotionArea, AreaSettings)>,
}

impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            mode: MotionMode::On,
            reduce: ReduceMotion::System,
            areas: MOTION_AREAS
                .iter()
                .map(|a| (*a, area_definition(*a).2))
                .collect(),
        }
    }
}

impl gpui::Global for MotionSettings {}

impl MotionSettings {
    pub fn area(&self, a: MotionArea) -> AreaSettings {
        self.areas
            .iter()
            .find(|(x, _)| *x == a)
            .map(|(_, s)| *s)
            .unwrap_or(area_definition(a).2)
    }
    /// `active`: whether the Animations switch lets area animations play
    /// (`auto` counts this computer as strong enough when it has 4 or more
    /// cores, like `isLowPowerDevice`).
    pub fn active(&self) -> bool {
        match self.mode {
            MotionMode::On => true,
            MotionMode::Off => false,
            MotionMode::Auto => std::thread::available_parallelism()
                .map(|n| n.get() >= 4)
                .unwrap_or(true),
        }
    }
    /// `reduced`
    pub fn reduced(&self) -> bool {
        match self.reduce {
            ReduceMotion::On => true,
            ReduceMotion::Off => false,
            ReduceMotion::System => system_reduced(),
        }
    }
    /// `resolve(area, phase)`
    pub fn resolve(&self, a: MotionArea, ph: MotionPhase) -> Option<ResolvedMotion> {
        if !self.active() {
            return None;
        }
        resolve_motion(a, ph, &self.area(a), self.reduced()).map(|mut m| {
            m.duration = slow(m.duration as u64) as u32;
            m
        })
    }
}

/// Testing aid: `ZRZUR_MOTION_SLOW=<n>` plays every animation n times
/// slower, so a screenshot can catch it half-way. 1 otherwise.
pub fn slow(ms: u64) -> u64 {
    static F: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    ms * *F.get_or_init(|| {
        std::env::var("ZRZUR_MOTION_SLOW").ok().and_then(|v| v.parse().ok()).filter(|n: &u64| *n >= 1).unwrap_or(1)
    })
}

/// Whether the system asks for less motion (Windows: "Animation effects"
/// off; `ZRZUR_REDUCE_MOTION=1` anywhere).
///
/// (perf) Asked of the system at most every two seconds: every animated
/// element of every frame comes through here, and the call goes to the kernel.
pub fn system_reduced() -> bool {
    thread_local! {
        static LAST: std::cell::Cell<Option<(std::time::Instant, bool)>> = const { std::cell::Cell::new(None) };
    }
    let now = std::time::Instant::now();
    if let Some((at, v)) = LAST.with(std::cell::Cell::get)
        && now.duration_since(at) < Duration::from_secs(2)
    {
        return v;
    }
    let v = ask_reduced();
    LAST.with(|c| c.set(Some((now, v))));
    v
}

fn ask_reduced() -> bool {
    if std::env::var("ZRZUR_REDUCE_MOTION").is_ok_and(|v| v == "1") {
        return true;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut on: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut on as *mut i32 as *mut _,
                0,
            )
        };
        if ok != 0 {
            return on == 0;
        }
    }
    // (lane xplat) GNOME's "Animations" switch; macOS "Reduce motion".
    // Asked once: a helper program per frame would cost too much
    #[cfg(unix)]
    {
        static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        return *ASKED.get_or_init(|| {
            let run = |cmd: &str, args: &[&str]| {
                std::process::Command::new(cmd)
                    .args(args)
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            };
            if cfg!(target_os = "macos") {
                run("/usr/bin/defaults", &["read", "com.apple.universalaccess", "reduceMotion"]).is_some_and(|v| v == "1")
            } else {
                run("gsettings", &["get", "org.gnome.desktop.interface", "enable-animations"]).is_some_and(|v| v == "false")
            }
        });
    }
    #[allow(unreachable_code)]
    false
}

/// The Motion store in effect: the global set by [`set_settings`], else the
/// saved `motion` store (`<data dir>/state/motion.json`, the web's
/// `state.motion`), read once.
pub fn settings(cx: &App) -> MotionSettings {
    if let Some(s) = cx.try_global::<MotionSettings>() {
        return s.clone();
    }
    static SAVED: std::sync::OnceLock<MotionSettings> = std::sync::OnceLock::new();
    SAVED
        .get_or_init(|| from_store(&crate::host::motion_store()))
        .clone()
}

/// Sets the Motion store and saves it (the web's `setMode` / `setReduce` /
/// area edits), then redraws.
pub fn set_settings(s: MotionSettings, cx: &mut App) {
    crate::host::motion_save(&mut |m| to_store(&s, m));
    APP_REDUCE.store(s.reduce == ReduceMotion::On, std::sync::atomic::Ordering::Relaxed);
    cx.set_global(s);
    cx.refresh_windows();
}

const AREA_KEYS: [(MotionArea, &str); 11] = [
    (MotionArea::Servers, "servers"),
    (MotionArea::Channels, "channels"),
    (MotionArea::Settings, "settings"),
    (MotionArea::Popouts, "popouts"),
    (MotionArea::ContextMenus, "contextMenus"),
    (MotionArea::Tooltips, "tooltips"),
    (MotionArea::Messages, "messages"),
    (MotionArea::ChannelList, "channelList"),
    (MotionArea::Modals, "modals"),
    (MotionArea::Backdrop, "backdrop"),
    (MotionArea::Panels, "panels"),
];

fn phase_from(p: &zrzur_logic::state::motion::PhaseSettings, d: PhaseSettings) -> PhaseSettings {
    use MotionDirection as D;
    use MotionEasing as E;
    use MotionStyle as S;
    PhaseSettings {
        style: match p.style.as_str() {
            "none" => S::None,
            "fade" => S::Fade,
            "slide" => S::Slide,
            "scale" => S::Scale,
            "blur" => S::Blur,
            "rise" => S::Rise,
            "glide" => S::Glide,
            "pop" => S::Pop,
            "unfold" => S::Unfold,
            _ => d.style,
        },
        duration: (p.duration.clamp(0., MAX_DURATION as f64)) as u32,
        easing: match p.easing.as_str() {
            "smooth" => E::Smooth,
            "settle" => E::Settle,
            "accelerate" => E::Accelerate,
            "even" => E::Even,
            "bouncy" => E::Bouncy,
            "linear" => E::Linear,
            _ => d.easing,
        },
        direction: match p.direction.as_str() {
            "up" => D::Up,
            "down" => D::Down,
            "start" => D::Start,
            "end" => D::End,
            _ => d.direction,
        },
    }
}

fn phase_to(p: &PhaseSettings, out: &mut zrzur_logic::state::motion::PhaseSettings) {
    out.style = format!("{:?}", p.style).to_lowercase();
    out.duration = p.duration as f64;
    out.easing = format!("{:?}", p.easing).to_lowercase();
    out.direction = format!("{:?}", p.direction).to_lowercase();
}

/// The kit's settings from the saved store.
pub fn from_store(m: &zrzur_logic::state::motion::Motion) -> MotionSettings {
    // Native default (Maher, 2026-12-15: "the app must feel alive"): until
    // the person picks a mode, animations are on. The web starts with them
    // off; a picked mode (any of the three) is kept as the web keeps it.
    let mode = match m.mode.as_str() {
        _ if !m.chose => MotionMode::On,
        "on" => MotionMode::On,
        "auto" => MotionMode::Auto,
        _ => MotionMode::Off,
    };
    let reduce = match m.reduce.as_str() {
        "on" => ReduceMotion::On,
        "off" => ReduceMotion::Off,
        _ => ReduceMotion::System,
    };
    let areas = AREA_KEYS
        .iter()
        .map(|(a, key)| {
            let d = area_definition(*a).2;
            let s = m.areas.get(*key).map(|x| AreaSettings {
                enabled: x.enabled,
                enter: phase_from(&x.enter, d.enter),
                exit: phase_from(&x.exit, d.exit),
            });
            (*a, s.unwrap_or(d))
        })
        .collect();
    MotionSettings { mode, reduce, areas }
}

fn to_store(s: &MotionSettings, m: &mut zrzur_logic::state::motion::Motion) {
    let mode = match s.mode {
        MotionMode::On => "on",
        MotionMode::Auto => "auto",
        MotionMode::Off => "off",
    };
    if m.mode != mode {
        m.set_mode(mode);
    }
    m.reduce = match s.reduce {
        ReduceMotion::On => "on",
        ReduceMotion::Off => "off",
        ReduceMotion::System => "system",
    }
    .to_owned();
    for (a, key) in AREA_KEYS {
        if let Some(out) = m.areas.get_mut(key) {
            let v = s.area(a);
            out.enabled = v.enabled;
            phase_to(&v.enter, &mut out.enter);
            phase_to(&v.exit, &mut out.exit);
        }
    }
}

static APP_REDUCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Reduce motion is "Reduce" in the app's own settings (the web's
/// `html[data-reduce-motion]`: every CSS transition and keyframe animation
/// finishes at once, as with the device setting). No `cx` needed.
pub fn app_reduce() -> bool {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let on = crate::host::motion_store().reduce == "on";
        APP_REDUCE.store(on, std::sync::atomic::Ordering::Relaxed);
    });
    APP_REDUCE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether small movements stay still (`useStillMotion`, micro.ts): the
/// switch is off or reduced motion is on. Spinners stop only for reduced.
pub fn still(cx: &App) -> bool {
    let s = settings(cx);
    !s.active() || s.reduced()
}

/// Reduced motion in effect.
pub fn reduced(cx: &App) -> bool {
    settings(cx).reduced()
}

/// Play an area's enter animation on an element (opacity and a small move
/// from the hidden pose); nothing when it should not play. `id` must be
/// new each time it should play again (GPUI plays an animation once per id).
pub fn enter<E>(e: E, id: impl Into<ElementId>, area: MotionArea, cx: &App) -> gpui::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    let Some(m) = settings(cx).resolve(area, MotionPhase::Enter) else {
        return e.into_any_element();
    };
    let pose = hidden_pose(m.style, m.direction, crate::is_rtl());
    let curve = m.easing.curve();
    let mut anim = Animation::new(Duration::from_millis(m.duration as u64));
    if let Some((a, b, c, d)) = curve {
        anim = anim.with_easing(cubic_bezier(a, b, c, d));
    }
    // scale reads as a little extra rise
    let shrink = (1. - pose.scale) * 40.;
    e.with_animation(id, anim, move |el, t| {
        let k = 1. - t;
        let el = el.opacity(pose.opacity.map(|o| o + (1. - o) * t).unwrap_or(1.));
        el.relative()
            .left(px(pose.x * k))
            .top(px((pose.y + shrink) * k))
    })
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_ends_and_middle() {
        let f = cubic_bezier(0.2, 0., 0., 1.);
        assert_eq!(f(0.), 0.);
        assert_eq!(f(1.), 1.);
        assert!(f(0.5) > 0.5);
    }

    #[test]
    fn reduced_is_a_short_fade() {
        let a = area_definition(MotionArea::Modals).2;
        let m = resolve_motion(MotionArea::Modals, MotionPhase::Enter, &a, true).unwrap();
        assert_eq!(m.style, MotionStyle::Fade);
        assert_eq!(m.duration, 120);
    }
}

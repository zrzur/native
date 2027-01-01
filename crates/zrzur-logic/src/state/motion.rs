//! `components/state/stores/Motion.ts` (store "motion"), with the pure data
//! and functions it uses from `components/ui/motion/presets.ts` (areas,
//! styles, easings, defaults, `cleanAreas`, `motionActive`,
//! `resolveMotion`, `hiddenPose`, `readingOrigin`, `isLowPowerDevice`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, read};

/// `MOTION_AREAS`.
pub const MOTION_AREAS: [&str; 11] = [
    "servers",
    "channels",
    "settings",
    "popouts",
    "contextMenus",
    "tooltips",
    "messages",
    "channelList",
    "modals",
    "backdrop",
    "panels",
];
/// `MOTION_STYLES`.
pub const MOTION_STYLES: [&str; 9] = [
    "none", "fade", "slide", "scale", "blur", "rise", "glide", "pop", "unfold",
];
/// `DIRECTIONAL_STYLES`: styles that move along a chosen direction.
pub const DIRECTIONAL_STYLES: [&str; 2] = ["slide", "glide"];
/// `MOTION_DIRECTIONS` ("start"/"end" follow reading direction).
pub const MOTION_DIRECTIONS: [&str; 4] = ["up", "down", "start", "end"];
/// `MOTION_EASINGS`.
pub const MOTION_EASINGS: [&str; 6] =
    ["smooth", "settle", "accelerate", "even", "bouncy", "linear"];
/// `MOTION_MODES`: off (default), automatic, on.
pub const MOTION_MODES: [&str; 3] = ["off", "auto", "on"];
/// `REDUCE_VALUES`.
pub const REDUCE_VALUES: [&str; 3] = ["system", "on", "off"];
pub const MIN_DURATION: f64 = 0.0;
pub const MAX_DURATION: f64 = 800.0;
/// `REDUCED_MAX_DURATION`: longest animation while motion is reduced.
pub const REDUCED_MAX_DURATION: f64 = 120.0;

/// `EASING_CURVES`: the CSS timing function of an easing, as cubic-bezier
/// points (`linear` is `(0,0,1,1)`).
pub fn easing_curve(easing: &str) -> [f64; 4] {
    match easing {
        "smooth" => [0.2, 0.0, 0.0, 1.0],
        "settle" => [0.0, 0.0, 0.2, 1.0],
        "accelerate" => [0.4, 0.0, 1.0, 1.0],
        "even" => [0.65, 0.0, 0.35, 1.0],
        "bouncy" => [0.3, 1.45, 0.55, 1.0],
        _ => [0.0, 0.0, 1.0, 1.0],
    }
}

/// `PhaseSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhaseSettings {
    pub style: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub duration: f64,
    pub easing: String,
    pub direction: String,
}

fn phase(style: &str, duration: f64, easing: &str, direction: &str) -> PhaseSettings {
    PhaseSettings {
        style: style.into(),
        duration,
        easing: easing.into(),
        direction: direction.into(),
    }
}

/// `AreaSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AreaSettings {
    pub enabled: bool,
    pub enter: PhaseSettings,
    pub exit: PhaseSettings,
}

/// One `AREA_DEFINITIONS` entry.
pub struct AreaDefinition {
    /// Phases this area animates (page switches only animate in).
    pub phases: &'static [&'static str],
    /// Styles offered for this area.
    pub styles: &'static [&'static str],
    /// Point the element grows from.
    pub origin: &'static str,
    pub defaults: AreaSettings,
}

const BOTH: &[&str] = &["enter", "exit"];
const ENTER: &[&str] = &["enter"];

/// `AREA_DEFINITIONS[area]` (`None` for an unknown area).
pub fn area_definition(area: &str) -> Option<AreaDefinition> {
    let def = |phases, origin, enter, exit| AreaDefinition {
        phases,
        styles: &MOTION_STYLES,
        origin,
        defaults: AreaSettings {
            enabled: true,
            enter,
            exit,
        },
    };
    Some(match area {
        "servers" => def(
            ENTER,
            "50% 0",
            phase("rise", 200.0, "smooth", "up"),
            phase("fade", 120.0, "accelerate", "up"),
        ),
        "channels" => def(
            ENTER,
            "50% 0",
            phase("fade", 140.0, "settle", "up"),
            phase("fade", 100.0, "accelerate", "up"),
        ),
        "settings" => def(
            ENTER,
            "50% 0",
            phase("glide", 180.0, "smooth", "up"),
            phase("fade", 100.0, "accelerate", "up"),
        ),
        "popouts" => def(
            BOTH,
            "0 0",
            phase("scale", 150.0, "smooth", "up"),
            phase("fade", 100.0, "accelerate", "up"),
        ),
        "contextMenus" => def(
            BOTH,
            "0 0",
            phase("fade", 100.0, "smooth", "up"),
            phase("fade", 90.0, "accelerate", "up"),
        ),
        "tooltips" => def(
            BOTH,
            "50% 100%",
            phase("rise", 110.0, "settle", "up"),
            phase("fade", 80.0, "accelerate", "up"),
        ),
        "messages" => def(
            BOTH,
            "0 100%",
            phase("rise", 180.0, "smooth", "up"),
            phase("fade", 160.0, "accelerate", "up"),
        ),
        "channelList" => def(
            BOTH,
            "0 0",
            phase("slide", 150.0, "smooth", "down"),
            phase("fade", 110.0, "accelerate", "up"),
        ),
        "modals" => def(
            BOTH,
            "50% 50%",
            phase("rise", 180.0, "smooth", "up"),
            phase("scale", 120.0, "accelerate", "up"),
        ),
        "backdrop" => AreaDefinition {
            styles: &["none", "fade", "blur"],
            ..def(
                BOTH,
                "50% 50%",
                phase("fade", 160.0, "settle", "up"),
                phase("fade", 140.0, "accelerate", "up"),
            )
        },
        "panels" => def(
            BOTH,
            "100% 0",
            phase("slide", 190.0, "smooth", "end"),
            phase("slide", 140.0, "accelerate", "end"),
        ),
        _ => return None,
    })
}

/// `defaultAreas()`.
pub fn default_areas() -> BTreeMap<String, AreaSettings> {
    MOTION_AREAS
        .iter()
        .filter_map(|a| Some(((*a).to_owned(), area_definition(a)?.defaults)))
        .collect()
}

/// JavaScript `Number(value)` for a stored field (`None` = undefined).
fn js_number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse().unwrap_or(f64::NAN)
            }
        }
        Some(_) => f64::NAN,
    }
}

fn one_of(list: &[&str], v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .filter(|s| list.contains(s))
        .map(str::to_owned)
}

/// `cleanPhase(input, fallback, styles)`.
pub fn clean_phase(
    input: Option<&Value>,
    fallback: &PhaseSettings,
    styles: &[&str],
) -> PhaseSettings {
    let get = |k: &str| input.and_then(|i| i.get(k));
    let duration = js_number(get("duration"));
    PhaseSettings {
        style: one_of(styles, get("style")).unwrap_or_else(|| fallback.style.clone()),
        duration: if duration.is_finite() {
            duration.clamp(MIN_DURATION, MAX_DURATION).round()
        } else {
            fallback.duration
        },
        easing: one_of(&MOTION_EASINGS, get("easing")).unwrap_or_else(|| fallback.easing.clone()),
        direction: one_of(&MOTION_DIRECTIONS, get("direction"))
            .unwrap_or_else(|| fallback.direction.clone()),
    }
}

/// `cleanAreas(input)`.
pub fn clean_areas(input: Option<&Value>) -> BTreeMap<String, AreaSettings> {
    MOTION_AREAS
        .iter()
        .filter_map(|area| {
            let def = area_definition(area)?;
            let value = input.and_then(|i| i.get(*area));
            let settings = AreaSettings {
                enabled: value
                    .and_then(|v| v.get("enabled"))
                    .and_then(Value::as_bool)
                    .unwrap_or(def.defaults.enabled),
                enter: clean_phase(
                    value.and_then(|v| v.get("enter")),
                    &def.defaults.enter,
                    def.styles,
                ),
                exit: clean_phase(
                    value.and_then(|v| v.get("exit")),
                    &def.defaults.exit,
                    def.styles,
                ),
            };
            Some(((*area).to_owned(), settings))
        })
        .collect()
}

/// `DeviceHints` / `isLowPowerDevice`: fewer than 4 cores, under 4 GB of
/// memory, or data saving on. Unknown values do not count as weak.
pub fn is_low_power_device(
    hardware_concurrency: Option<f64>,
    device_memory_gb: Option<f64>,
    save_data: bool,
) -> bool {
    save_data
        || device_memory_gb.is_some_and(|m| m < 4.0)
        || hardware_concurrency.is_some_and(|c| c < 4.0)
}

/// `motionActive(mode, lowPower)`.
pub fn motion_active(mode: &str, low_power: bool) -> bool {
    mode == "on" || (mode == "auto" && !low_power)
}

/// `ResolvedMotion`: what an animation actually plays.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedMotion {
    pub style: String,
    pub duration: f64,
    /// cubic-bezier points (see [`easing_curve`])
    pub easing: [f64; 4],
    pub direction: String,
    pub origin: &'static str,
}

/// `resolveMotion(area, phase, settings, reduced)`: `None` when nothing
/// plays. Reduced motion keeps only a short linear fade.
pub fn resolve_motion(
    area: &str,
    phase_name: &str,
    settings: &AreaSettings,
    reduced: bool,
) -> Option<ResolvedMotion> {
    let def = area_definition(area)?;
    if !settings.enabled || !def.phases.contains(&phase_name) {
        return None;
    }
    let value = if phase_name == "enter" {
        &settings.enter
    } else {
        &settings.exit
    };
    if value.style == "none" || value.duration <= 0.0 {
        return None;
    }
    Some(if reduced {
        ResolvedMotion {
            style: "fade".into(),
            duration: value.duration.min(REDUCED_MAX_DURATION),
            easing: easing_curve("linear"),
            direction: value.direction.clone(),
            origin: def.origin,
        }
    } else {
        ResolvedMotion {
            style: value.style.clone(),
            duration: value.duration,
            easing: easing_curve(&value.easing),
            direction: value.direction.clone(),
            origin: def.origin,
        }
    })
}

/// `MotionPose`: the hidden end of an animation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionPose {
    pub opacity: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub scale: Option<f64>,
    pub scale_y: Option<f64>,
    pub blur: Option<f64>,
}

/// `along(direction, distance, rtl)` → (x, y).
fn along(direction: &str, distance: f64, rtl: bool) -> (Option<f64>, Option<f64>) {
    match direction {
        "up" => (None, Some(distance)),
        "down" => (None, Some(-distance)),
        "start" => (Some(if rtl { distance } else { -distance }), None),
        _ => (Some(if rtl { -distance } else { distance }), None),
    }
}

/// `hiddenPose(style, direction, rtl)`.
pub fn hidden_pose(style: &str, direction: &str, rtl: bool) -> MotionPose {
    let o = Some(0.0);
    match style {
        "fade" => MotionPose {
            opacity: o,
            ..Default::default()
        },
        "slide" => {
            let (x, y) = along(direction, 24.0, rtl);
            MotionPose {
                opacity: o,
                x,
                y,
                ..Default::default()
            }
        }
        "scale" => MotionPose {
            opacity: o,
            scale: Some(0.94),
            ..Default::default()
        },
        "blur" => MotionPose {
            opacity: o,
            blur: Some(10.0),
            ..Default::default()
        },
        "rise" => MotionPose {
            opacity: o,
            y: Some(8.0),
            scale: Some(0.98),
            ..Default::default()
        },
        "glide" => {
            let (x, y) = along(direction, 12.0, rtl);
            MotionPose {
                opacity: o,
                blur: Some(3.0),
                x,
                y,
                ..Default::default()
            }
        }
        "pop" => MotionPose {
            opacity: o,
            scale: Some(0.82),
            ..Default::default()
        },
        "unfold" => MotionPose {
            opacity: o,
            scale_y: Some(0.72),
            ..Default::default()
        },
        _ => MotionPose::default(),
    }
}

/// `readingOrigin(origin, rtl)`: an LTR origin mirrored for RTL.
pub fn reading_origin(origin: &str, rtl: bool) -> String {
    if !rtl {
        return origin.to_owned();
    }
    let mut parts = origin.split(' ');
    let x = parts.next().unwrap_or("");
    let mirrored = match x {
        "0" | "0%" => "100%".to_owned(),
        "100%" => "0".to_owned(),
        _ if x.ends_with('%') => {
            let n: f64 = x.trim_end_matches('%').parse().unwrap_or(f64::NAN);
            format!("{}%", fmt_js(100.0 - n))
        }
        _ => x.to_owned(),
    };
    std::iter::once(mirrored.as_str())
        .chain(parts)
        .collect::<Vec<_>>()
        .join(" ")
}

fn fmt_js(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `TypeMotion`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// "off" | "auto" | "on"
    pub mode: String,
    /// Whether the person picked the mode; only a picked mode is kept.
    pub chose: bool,
    /// "system" | "on" | "off"
    pub reduce: String,
    /// Separate opening and closing settings.
    pub advanced: bool,
    pub areas: BTreeMap<String, AreaSettings>,
}

impl StoreKind for Motion {
    const KEY: &'static str = "motion";

    fn default_value() -> Self {
        Self {
            mode: "off".into(),
            chose: false,
            reduce: "system".into(),
            advanced: false,
            areas: default_areas(),
        }
    }

    fn clean(input: &Value) -> Self {
        let chose = input.get("chose") == Some(&Value::Bool(true));
        Self {
            mode: one_of(&MOTION_MODES, input.get("mode"))
                .filter(|_| chose)
                .unwrap_or_else(|| "off".into()),
            chose,
            reduce: one_of(&REDUCE_VALUES, input.get("reduce")).unwrap_or_else(|| "system".into()),
            advanced: read::bool_or(input, "advanced", false),
            areas: clean_areas(input.get("areas")),
        }
    }
}

impl Motion {
    /// `setMode(value)`: also marks the mode as chosen.
    pub fn set_mode(&mut self, value: &str) {
        self.mode = value.to_owned();
        self.chose = true;
    }

    /// `active`: whether animations play at all (`low_power` from
    /// [`is_low_power_device`], checked once).
    pub fn active(&self, low_power: bool) -> bool {
        motion_active(&self.mode, low_power)
    }

    /// `reduced`: `system_reduced` is the device's prefers-reduced-motion.
    pub fn reduced(&self, system_reduced: bool) -> bool {
        self.reduce == "on" || (self.reduce == "system" && system_reduced)
    }

    /// `area(area)`.
    pub fn area(&self, area: &str) -> Option<&AreaSettings> {
        self.areas.get(area)
    }

    /// `setEnabled(area, enabled)`.
    pub fn set_enabled(&mut self, area: &str, enabled: bool) {
        if let Some(a) = self.areas.get_mut(area) {
            a.enabled = enabled;
        }
    }

    /// `setPhase(area, phase | "both", patch)`: `patch` edits each phase
    /// ("both" = every phase the area animates).
    pub fn set_phase(&mut self, area: &str, phase_name: &str, patch: impl Fn(&mut PhaseSettings)) {
        let Some(def) = area_definition(area) else {
            return;
        };
        let phases: Vec<&str> = if phase_name == "both" {
            def.phases.to_vec()
        } else {
            vec![phase_name]
        };
        let Some(a) = self.areas.get_mut(area) else {
            return;
        };
        for name in phases {
            match name {
                "enter" => patch(&mut a.enter),
                "exit" => patch(&mut a.exit),
                _ => {}
            }
        }
    }

    /// `reset(area?)`: one area, or every area, back to the defaults.
    pub fn reset(&mut self, area: Option<&str>) {
        match area {
            Some(area) => {
                if let Some(def) = area_definition(area) {
                    self.areas.insert(area.to_owned(), def.defaults);
                }
            }
            None => self.areas = default_areas(),
        }
    }

    /// `resolve(area, phase)`: the animation to play, if any.
    pub fn resolve(
        &self,
        area: &str,
        phase_name: &str,
        low_power: bool,
        system_reduced: bool,
    ) -> Option<ResolvedMotion> {
        if !self.active(low_power) {
            return None;
        }
        resolve_motion(
            area,
            phase_name,
            self.area(area)?,
            self.reduced(system_reduced),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Motion.dom.test.tsx
    #[test]
    fn starts_off() {
        assert_eq!(Motion::default_value().mode, "off");
        assert!(!Motion::default_value().chose);
    }

    #[test]
    fn unchosen_auto_goes_back_to_off() {
        let m = Motion::clean(&json!({"mode": "auto", "reduce": "on"}));
        assert_eq!(m.mode, "off");
        assert_eq!(m.reduce, "on");
    }

    #[test]
    fn keeps_a_picked_mode() {
        assert_eq!(
            Motion::clean(&json!({"mode": "off", "chose": true})).mode,
            "off"
        );
        assert_eq!(
            Motion::clean(&json!({"mode": "on", "chose": true})).mode,
            "on"
        );
    }

    #[test]
    fn set_mode_marks_chosen() {
        let mut m = Motion::default_value();
        m.set_mode("off");
        assert_eq!(m.mode, "off");
        assert!(m.chose);
    }

    #[test]
    fn nothing_plays_while_off() {
        let mut m = Motion::default_value();
        assert!(m.resolve("modals", "enter", false, false).is_none());
        m.set_mode("on");
        assert!(m.resolve("modals", "enter", false, false).is_some());
        m.set_mode("auto");
        assert!(m.resolve("modals", "enter", true, false).is_none());
    }

    #[test]
    fn clean_phase_coerces_like_number() {
        let d = phase("fade", 100.0, "smooth", "up");
        assert_eq!(
            clean_phase(Some(&json!({"duration": "150.6"})), &d, &MOTION_STYLES).duration,
            151.0
        );
        assert_eq!(
            clean_phase(Some(&json!({"duration": null})), &d, &MOTION_STYLES).duration,
            0.0
        );
        assert_eq!(
            clean_phase(Some(&json!({"duration": 5000})), &d, &MOTION_STYLES).duration,
            800.0
        );
        assert_eq!(
            clean_phase(Some(&json!({})), &d, &MOTION_STYLES).duration,
            100.0
        );
        let backdrop = clean_areas(Some(&json!({"backdrop": {"enter": {"style": "slide"}}})));
        assert_eq!(backdrop["backdrop"].enter.style, "fade");
        assert_eq!(
            Motion::clean(&serde_json::to_value(Motion::default_value()).unwrap()),
            Motion::default_value()
        );
    }

    #[test]
    fn resolve_rules() {
        let areas = default_areas();
        // page switches only animate in
        assert!(resolve_motion("servers", "exit", &areas["servers"], false).is_none());
        let r = resolve_motion("servers", "enter", &areas["servers"], true).unwrap();
        assert_eq!((r.style.as_str(), r.duration), ("fade", 120.0));
        let r = resolve_motion("panels", "enter", &areas["panels"], false).unwrap();
        assert_eq!(r.style, "slide");
        assert_eq!(r.origin, "100% 0");
    }

    #[test]
    fn poses_and_origins() {
        assert_eq!(hidden_pose("slide", "start", true).x, Some(24.0));
        assert_eq!(hidden_pose("slide", "start", false).x, Some(-24.0));
        assert_eq!(hidden_pose("glide", "up", false).y, Some(12.0));
        assert_eq!(reading_origin("0 0", true), "100% 0");
        assert_eq!(reading_origin("100% 0", true), "0 0");
        assert_eq!(reading_origin("25% 100%", true), "75% 100%");
        assert_eq!(reading_origin("50% 0", false), "50% 0");
        assert!(is_low_power_device(Some(2.0), None, false));
        assert!(!is_low_power_device(None, None, false));
    }
}

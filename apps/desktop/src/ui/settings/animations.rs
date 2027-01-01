//! `settings/user/appearance/AnimationSettings.tsx`, its first section
//! ("Animations"): Use animations (off / automatic / on, off by default)
//! and, while they are not off, Reduce motion. Saved in the `motion`
//! store through `ui::kit::motion::set_settings`.
//!
//! Wiring (appearance owner): `.child(crate::ui::settings::animations::animations_section(&p, cx))`
//! in the Appearance page, where the web shows it.

use gpui::{AnyElement, App, SharedString};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{row, section, segmented};
use crate::theme::Palette;
use crate::ui::kit::motion::{self, MotionMode, ReduceMotion};

fn label(s: std::borrow::Cow<'static, str>) -> SharedString {
    SharedString::from(s.into_owned())
}

/// The "Animations" section.
pub fn animations_section(p: &Palette, cx: &App) -> AnyElement {
    let m = motion::settings(cx);
    let low_power = !std::thread::available_parallelism()
        .map(|n| n.get() >= 4)
        .unwrap_or(true);
    let mode = match m.mode {
        MotionMode::Off => "off",
        MotionMode::Auto => "auto",
        MotionMode::On => "on",
    };
    let mode_text = match m.mode {
        MotionMode::Off => t("The default. Menus and pages appear at once."),
        MotionMode::Auto if low_power => {
            t("Only on strong devices. This one is not, so they stay off.")
        }
        MotionMode::Auto => t("Only on strong devices. This one is, so they play."),
        MotionMode::On => t("Animations always play, with the settings below."),
    };
    let use_row = row("anim-mode", t("Use animations"))
        .icon(L::Sparkles)
        .description(mode_text.into_owned())
        .control(segmented(
            p,
            "anim_mode",
            &mode,
            vec![
                ("off", label(t("Off")), None),
                ("auto", label(t("Automatic")), None),
                ("on", label(t("On")), None),
            ],
            |v, _, cx| {
                let mut m = motion::settings(cx);
                m.mode = match v {
                    "on" => MotionMode::On,
                    "auto" => MotionMode::Auto,
                    _ => MotionMode::Off,
                };
                motion::set_settings(m, cx);
            },
        ));
    let mut s = section(t("Animations")).row(use_row);
    if m.mode != MotionMode::Off {
        let reduce = match m.reduce {
            ReduceMotion::System => "system",
            ReduceMotion::On => "on",
            ReduceMotion::Off => "off",
        };
        let device = if motion::system_reduced() {
            t("Your device asks for less motion.")
        } else {
            t("Your device allows full motion.")
        };
        s = s.row(
            row("anim-reduce", t("Reduce motion"))
                .icon(L::PersonStanding)
                .description(format!(
                    "{} {}",
                    t("Swaps movement and zoom for short fades."),
                    device
                ))
                .control(segmented(
                    p,
                    "anim_reduce",
                    &reduce,
                    vec![
                        ("system", label(t("Follow device")), None),
                        ("on", label(t("Reduce")), None),
                        ("off", label(t("Full")), None),
                    ],
                    |v, _, cx| {
                        let mut m = motion::settings(cx);
                        m.reduce = match v {
                            "on" => ReduceMotion::On,
                            "off" => ReduceMotion::Off,
                            _ => ReduceMotion::System,
                        };
                        motion::set_settings(m, cx);
                    },
                )),
        );
        s = super::animation_areas::editor(s, p, cx);
    }
    s.render(p)
}

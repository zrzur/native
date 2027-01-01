//! (lane setx) Your voice → Talking → sensitivity rows, ported from the
//! web's `settings/user/voice/InputSensitivityOptions.tsx`
//! (`InputSensitivityRows`, `SensitivityMeter`) with the meter maths of
//! `rtc/voiceGate.ts` (`thresholdPercent`, -80..0 dB, default -50).
//!
//! Native backend: the meter shows the real native microphone level
//! (`VoiceState::level`, while the microphone test or a call runs). With
//! automatic sensitivity the native gate decides (RNNoise's voice
//! detection); turned off, the threshold (`inputThreshold`) is applied in
//! the microphone thread (`zrzur_voice::Shared::set_threshold`, through
//! [`super::voice_live`]): quieter sound is not sent, 300 ms hold.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder, px, relative,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Row, hrow, row, slider};
use super::voice_prefs::{self, THRESHOLD_MAX_DB, THRESHOLD_MIN_DB};
use crate::theme::Palette;

/// `thresholdPercent`: where a level sits on the meter, 0..1.
fn fraction(db: f32) -> f32 {
    (db.clamp(THRESHOLD_MIN_DB, THRESHOLD_MAX_DB) - THRESHOLD_MIN_DB)
        / (THRESHOLD_MAX_DB - THRESHOLD_MIN_DB)
}

/// The rows under "Input mode" while it is voice activity. `redraw` is
/// called after a change (the page's `cx.notify`).
pub fn rows(p: &Palette, cx: &App, redraw: impl Fn(&mut App) + Clone + 'static) -> Vec<Row> {
    let prefs = voice_prefs::get();
    let v = crate::voice::get(cx);
    let vs = v.as_ref().map(|v| v.read(cx));
    let live = vs.is_some_and(|v| v.mic_test_running() || v.channel.is_some());
    let level = vs.map(|v| v.level()).unwrap_or(0.0);
    let db = if live && level > 0.0 {
        (20.0 * level.log10()).max(-100.)
    } else {
        -100.
    };
    let open = live && db >= prefs.input_threshold;

    let r1 = redraw.clone();
    let r2 = redraw.clone();
    let toggle = move |_: &mut gpui::Window, cx: &mut App| {
        voice_prefs::update(|p| p.input_sensitivity_auto = !p.input_sensitivity_auto);
        r1(cx);
    };
    let toggle2 = toggle.clone();
    let mut out = vec![
        row("vs-auto-sens", t("Automatic sensitivity"))
            .icon(L::Sparkles)
            .description(t("Sounds quieter than your voice are not sent."))
            .on_click(toggle)
            .control(parts::toggle(
                p,
                "vs-auto-sens-t",
                prefs.input_sensitivity_auto,
                move |_, w, cx| toggle2(w, cx),
            )),
    ];
    if !prefs.input_sensitivity_auto {
        let success = p.success;
        let meter = v_flex()
            .w(px(300.))
            .min_w(px(200.))
            .gap(px(4.))
            .child(
                // `Meter` (52px end padding) / `MeterTrack` 8 high, pill
                div()
                    .when(!crate::ui::is_rtl(), |d| d.pr(px(52.)))
                    .when(crate::ui::is_rtl(), |d| d.pl(px(52.)))
                    .child(
                        div()
                            .relative()
                            .h(px(8.))
                            .rounded(px(999.))
                            .bg(p.field)
                            .overflow_hidden()
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .at_start_edge(px(0.))
                                    .w(relative(fraction(db)))
                                    .rounded(px(999.))
                                    .bg(if open { success } else { p.fg_muted }),
                            )
                            .child(
                                // `MeterMark`: 2px at calc(9px + (100% - 18px) * pos)
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .at_start_edge(relative(fraction(prefs.input_threshold)))
                                    .w(px(2.))
                                    .space_start(px(-1.))
                                    .bg(p.fg_primary),
                            ),
                    ),
            )
            .child(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .child(slider(
                        p,
                        "vs-threshold-s",
                        fraction(prefs.input_threshold),
                        248.,
                        move |f, _, cx| {
                            let value = (THRESHOLD_MIN_DB
                                + f * (THRESHOLD_MAX_DB - THRESHOLD_MIN_DB))
                                .round();
                            voice_prefs::update(|p| p.input_threshold = value);
                            r2(cx);
                        },
                    ))
                    .child(parts::slider_value(
                        p,
                        zrzur_i18n::t_args(
                            "{value} dB",
                            &[(
                                "value",
                                crate::ui::arg(format!("{}", prefs.input_threshold as i32)),
                            )],
                        ),
                    )),
            )
            .child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(p.fg_secondary)
                    .child(
                        div()
                            .flex_none()
                            .size(px(8.))
                            .rounded_full()
                            .border_2()
                            .border_color(if open { success } else { p.fg_muted })
                            .when(open, |d| d.bg(success)),
                    )
                    .child(
                        if open {
                            t("Others hear you")
                        } else {
                            t("Silence is sent")
                        }
                        .into_owned(),
                    ),
            );
        out.push(
            row("vs-threshold", t("Threshold"))
                .icon(L::AudioWaveform)
                .description(t("Speak: green means others hear you."))
                .control(meter),
        );
    }
    out
}

/// The rows as elements, for a section built elsewhere.
pub fn elements(
    p: &Palette,
    cx: &App,
    redraw: impl Fn(&mut App) + Clone + 'static,
) -> Vec<AnyElement> {
    rows(p, cx, redraw)
        .into_iter()
        .map(IntoElement::into_any_element)
        .collect()
}

//! Voice & Video → Your voice, ported from the web's
//! `settings/user/voice/VoiceSettings.tsx` (`VoiceTab`): `VoiceInputOptions`
//! (Devices, Volume), `PushToTalkOptions` (Talking),
//! `VoiceProcessingOptions` and `MicTestOptions`. Kept on this device
//! (`voice.json`).
//!
//! Use [`VoiceSettingsPage`] as a settings page (it reads the device lists
//! when made and redraws while the meter moves), or [`render`] inside a
//! view that observes `voice::entity`.

use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
#[allow(unused_imports)]
use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;
use zrzur_voice::{Settings, Suppression};

use super::colors;
use super::settings::parts::{
    self, Variant, hrow, row, row_button, section, select, slider, slider_value,
};
use crate::state::AppState;
use crate::theme::Palette;
use crate::voice;

/// The page as a view of its own.
pub struct VoiceSettingsPage {
    state: Entity<AppState>,
}

impl VoiceSettingsPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let v = voice::entity(cx);
        cx.observe(&v, |_, _, cx| cx.notify()).detach();
        voice::refresh_devices(cx);
        Self { state }
    }
}

impl Render for VoiceSettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render(&self.state, cx)
    }
}

/// The settings page's content.
pub fn render(_state: &Entity<AppState>, cx: &App) -> AnyElement {
    let p = colors(cx);
    let v = voice::get(cx);
    let vs = v.as_ref().map(|v| v.read(cx));
    let settings = vs.map(|v| v.settings().clone()).unwrap_or_default();
    let inputs = vs.map(|v| v.inputs.clone()).unwrap_or_default();
    let outputs = vs.map(|v| v.outputs.clone()).unwrap_or_default();
    let testing = vs.is_some_and(|v| v.mic_test_running());
    let in_call = vs.is_some_and(|v| v.channel.is_some());
    let level = vs.map(|v| v.level()).unwrap_or(0.0);
    let hear = vs.is_some_and(|v| v.hear_yourself);

    // `VoiceInputOptions`: each device and how loud it is, in one box
    let devices = section(t("Devices"))
        .row(
            row("vs-mic", t("Microphone"))
                .icon(L::Mic)
                .control(device_select(
                    &p,
                    "vs-mic-s",
                    &inputs,
                    &settings.input,
                    true,
                )),
        )
        .row(
            row("vs-in-vol", t("Input volume"))
                .icon_el(gpui::div())
                .control(volume(&p, "vs-in-vol-s", settings.input_volume, true)),
        )
        .row(
            row("vs-out", t("Speaker"))
                .icon(L::Volume2)
                .control(device_select(
                    &p,
                    "vs-out-s",
                    &outputs,
                    &settings.output,
                    false,
                )),
        )
        .row(
            row("vs-out-vol", t("Output volume"))
                .icon_el(gpui::div())
                .control(volume(&p, "vs-out-vol-s", settings.output_volume, false)),
        );
    // `PushToTalkOptions` (lane setx: input mode, push-to-talk key, or the
    // input sensitivity under voice activity)
    let talking = section(t("Talking")).rows(super::settings::voice_ptt::rows(&p, _state, cx));
    let processing = section(t("Voice processing")).row(
        row("vs-ns", t("Noise suppression"))
            .icon(L::AudioWaveform)
            .description(suppression_hint(settings.suppression))
            .text_width(300.)
            .control(suppression_select(&p, settings.suppression)),
    );
    // (lane toggles) `VoiceProcessingOptions`: echo cancellation and
    // automatic volume, both on by default, read by the audio path at once
    // (zrzur-voice `set_processing`). "Music mode" waits for stereo sending.
    let flip_echo = |cx: &mut App| {
        voice::update_settings(cx, |s: &mut Settings| {
            s.echo_cancellation = !s.echo_cancellation
        })
    };
    let flip_gain =
        |cx: &mut App| voice::update_settings(cx, |s: &mut Settings| s.auto_gain = !s.auto_gain);
    let processing = processing
        .row(
            row("vs-echo", t("Echo cancellation"))
                .icon(L::Volume2)
                .description(t("For speakers instead of headphones."))
                .on_click(move |_, cx| flip_echo(cx))
                .control(parts::toggle(
                    &p,
                    "vs-echo-t",
                    settings.echo_cancellation,
                    move |_, _, cx| flip_echo(cx),
                )),
        )
        .row(
            row("vs-agc", t("Automatic volume"))
                .icon(L::SlidersHorizontal)
                .description(t("Evens out your volume."))
                .on_click(move |_, cx| flip_gain(cx))
                .control(parts::toggle(
                    &p,
                    "vs-agc-t",
                    settings.auto_gain,
                    move |_, _, cx| flip_gain(cx),
                )),
        );
    // what you hear, on your side only
    let flip_even = |cx: &mut App| {
        voice::update_settings(cx, |s: &mut Settings| s.even_voices = !s.even_voices)
    };
    let flip_over = |cx: &mut App| {
        voice::update_settings(cx, |s: &mut Settings| {
            s.voices_over_streams = !s.voices_over_streams
        })
    };
    let listening = section(t("What you hear"))
        .row(
            row("vs-even", t("Even out voices"))
                .icon(L::AudioLines)
                .description(t("Quiet people sound louder and loud people quieter. The volume you set for a person still counts."))
                .on_click(move |_, cx| flip_even(cx))
                .control(parts::toggle(&p, "vs-even-t", settings.even_voices, move |_, _, cx| flip_even(cx))),
        )
        .row(
            row("vs-over", t("Voices over streams"))
                .icon(L::MonitorUp)
                .description(t("The sound of a shared screen gets quieter while someone talks."))
                .on_click(move |_, cx| flip_over(cx))
                .control(parts::toggle(&p, "vs-over-t", settings.voices_over_streams, move |_, _, cx| flip_over(cx))),
        );
    // `MicTestOptions`
    let db = if level > 0.0 {
        20.0 * level.log10()
    } else {
        -60.0
    };
    let fill = if testing || in_call {
        ((db + 60.0) / 60.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut test_button = row_button(
        &p,
        "vs-test",
        if testing { t("Stop") } else { t("Start") },
        if testing {
            Variant::Tonal
        } else {
            Variant::Filled
        },
    )
    .h(px(32.))
    .on_click(|_, _, cx| voice::toggle_mic_test(cx));
    if in_call && !testing {
        test_button = test_button.opacity(0.5);
    }
    let mut test = section("").row(
        row("vs-hear", t("Microphone test"))
            .icon(L::AudioLines)
            .description(t("Nothing is recorded or sent."))
            .control(test_button),
    );
    if testing {
        test = test
            .child(
                div().px(px(16.)).pb(px(12.)).child(
                    div()
                        .from_start()
                        .h(px(6.))
                        .rounded(px(999.))
                        .overflow_hidden()
                        .bg(p.field)
                        .child(
                            div()
                                .h_full()
                                .rounded(px(999.))
                                .bg(gpui::rgb(0x23A55A))
                                .w(relative(fill)),
                        ),
                ),
            )
            .row(
                row("vs-hear-loop", t("Hear yourself"))
                    .icon(L::Headphones)
                    .description(t("Live, as others hear you. Use headphones."))
                    .control(parts::toggle(&p, "vs-hear-t", hear, |v, _, cx| {
                        voice::set_hear_yourself(v, cx)
                    })),
            );
    }

    // `SoundboardOptions`: how loud sounds others play are, or not at all
    let sb = crate::ui::voice::soundboard::choices();
    let toggle_muted = |cx: &mut App| {
        let c = crate::ui::voice::soundboard::choices();
        crate::ui::voice::soundboard::set_choices(crate::ui::voice::soundboard::Choices {
            muted: !c.muted,
            ..c
        });
        cx.refresh_windows();
    };
    let soundboard = section(t("Soundboard"))
        .row(
            row("vs-sb-mute", t("Mute the soundboard"))
                .icon(L::VolumeX)
                .on_click(move |_, cx| toggle_muted(cx))
                .control(parts::toggle(
                    &p,
                    "vs-sb-mute-t",
                    sb.muted,
                    move |_, _, cx| toggle_muted(cx),
                )),
        )
        .row(
            row("vs-sb-vol", t("Soundboard volume"))
                .icon(L::Music)
                .disabled(sb.muted)
                .control(
                    hrow()
                        .items_center()
                        .gap(px(12.))
                        .child(slider(&p, "vs-sb-vol-s", sb.volume, 248., |f, _, cx| {
                            // step 0.05
                            let v = (f * 20.0).round() / 20.0;
                            let c = crate::ui::voice::soundboard::choices();
                            crate::ui::voice::soundboard::set_choices(
                                crate::ui::voice::soundboard::Choices { volume: v, ..c },
                            );
                            cx.refresh_windows();
                        }))
                        .child(slider_value(&p, format!("{:.0}%", sb.volume * 100.0))),
                ),
        );

    parts::page()
        .child(devices.render(&p))
        .child(test.render(&p))
        .child(talking.render(&p))
        .child(processing.render(&p))
        .child(listening.render(&p))
        .child(soundboard.render(&p))
        .into_any_element()
}

/// The device menu (`SelectWidth` 280): the system's default first.
fn device_select(
    p: &Palette,
    id: &'static str,
    names: &[String],
    chosen: &str,
    input: bool,
) -> impl IntoElement {
    let shown = if chosen.is_empty() {
        t("Default").into_owned()
    } else {
        chosen.to_owned()
    };
    let names = names.to_vec();
    let chosen = chosen.to_owned();
    select(p, id, shown, 280., move |mut menu, _, _| {
        for name in std::iter::once(String::new()).chain(names.iter().cloned()) {
            let label = if name.is_empty() {
                t("Default").into_owned()
            } else {
                name.clone()
            };
            let checked = name == chosen;
            menu = menu.item(
                SelectItem::new(label)
                    .checked(checked)
                    .on_click(move |_, _, cx| {
                        let pick = name.clone();
                        voice::update_settings(cx, move |s: &mut Settings| {
                            if input {
                                s.input = pick;
                            } else {
                                s.output = pick;
                            }
                        })
                    }),
            );
        }
        menu
    })
}

/// `VolumeSliders` (`SliderWidth` 300): 0..200 % here, the range the
/// desktop's audio path takes.
fn volume(p: &Palette, id: &'static str, value: f32, input: bool) -> impl IntoElement {
    hrow()
        .items_center()
        .gap(px(12.))
        .child(slider(p, id, value / 2.0, 248., move |f, _, cx| {
            let v = (f * 20.0).round() / 10.0;
            voice::update_settings(cx, move |s: &mut Settings| {
                if input {
                    s.input_volume = v;
                } else {
                    s.output_volume = v;
                }
            })
        }))
        .child(slider_value(p, format!("{:.0}%", value * 100.0)))
}

pub(crate) fn suppression_name(level: Suppression) -> String {
    match level {
        Suppression::Off => t("Off"),
        Suppression::Standard => t("Standard"),
        Suppression::Rnnoise => t("Enhanced (RNNoise)"),
        Suppression::Deep => t("AI (DeepFilterNet 3)"),
    }
    .into_owned()
}

fn suppression_hint(level: Suppression) -> String {
    match level {
        Suppression::Off => t("Sent as it is."),
        Suppression::Standard => t("Removes steady noise such as fans."),
        Suppression::Rnnoise => t("Removes keyboard, fan and steady noise."),
        Suppression::Deep => t("AI removes noise, music and street sounds."),
    }
    .into_owned()
}

fn suppression_select(p: &Palette, current: Suppression) -> impl IntoElement {
    select(
        p,
        "vs-ns-s",
        suppression_name(current),
        280.,
        move |mut menu, _, _| {
            for level in Suppression::ALL {
                menu = menu.item(
                    SelectItem::new(suppression_name(level))
                        .checked(level == current)
                        .on_click(move |_, _, cx| {
                            voice::update_settings(cx, move |s: &mut Settings| {
                                s.suppression = level
                            })
                        }),
                );
            }
            menu
        },
    )
}

/// For a view that shows the page without [`VoiceSettingsPage`]: read the
/// device lists (call when the page opens).
pub fn open(cx: &mut App) {
    voice::refresh_devices(cx);
}

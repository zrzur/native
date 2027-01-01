//! `composition/VoiceRecorder.tsx`: the recording bar. Docked, it takes the
//! message box's place and looks like it: discard (bin), the red dot and the
//! timer, a live level meter (one bar every 100 ms, newest at the end), and
//! send. Recording starts as soon as it opens; the microphone is released
//! whenever it closes.
//!
//! The microphone is read through the voice crate's input
//! (`zrzur_voice::audio::start`, 10 ms frames at 48 kHz, cleaned as in a
//! call). Not while a call runs: the call owns the microphone.
//!
//! The file sent is `voice-message-<ms>.ogg`, Opus in Ogg at 48 kbit/s
//! (`voice_ogg.rs`), as the web records it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Entity, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px,
};
use zrzur_i18n::t;

use crate::state::{AppState, FileSource, OutgoingFile};
use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::is_rtl;
use crate::ui::menus::icons;

/// `WAVEFORM_BARS`
const BARS: usize = 40;
/// `MAX_VOICE_SECONDS`
const MAX_SECONDS: f64 = 300.;
const RATE: u32 = 48_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Starting,
    Recording,
    Limit,
    Blocked,
    Unsupported,
}

struct Rec {
    channel: String,
    phase: Phase,
    started: Instant,
    seconds: f64,
    levels: VecDeque<f32>,
    samples: Arc<Mutex<Vec<i16>>>,
    shared: Option<Arc<zrzur_voice::Shared>>,
    engine: Option<zrzur_voice::audio::Engine>,
}

#[derive(Default)]
struct Recorder(Option<Rec>);
impl gpui::Global for Recorder {}

fn rec(cx: &App) -> Option<&Rec> {
    cx.try_global::<Recorder>().and_then(|r| r.0.as_ref())
}

/// Is the recorder open in this channel (the chat then shows [`dock`] in
/// the message box's place)?
pub fn is_open(channel: &str, cx: &App) -> bool {
    rec(cx).is_some_and(|r| r.channel == channel)
}

/// Closes the recorder and releases the microphone.
pub fn close(cx: &mut App) {
    if cx.has_global::<Recorder>() {
        cx.global_mut::<Recorder>().0 = None;
    }
    cx.refresh_windows();
}

/// The microphone button: opens the recorder and starts recording.
pub fn open(channel: &str, cx: &mut App) {
    if is_open(channel, cx) {
        return;
    }
    if !cx.has_global::<Recorder>() {
        cx.set_global(Recorder::default());
    }
    let (in_call, input, output) = {
        let v = crate::voice::entity(cx);
        let vs = v.read(cx);
        let s = vs.settings();
        (
            vs.phase != crate::voice::Phase::Idle,
            s.input.clone(),
            s.output.clone(),
        )
    };
    let samples = Arc::new(Mutex::new(Vec::new()));
    let mut r = Rec {
        channel: channel.to_owned(),
        phase: Phase::Starting,
        started: Instant::now(),
        seconds: 0.,
        levels: std::iter::repeat_n(0.08, BARS).collect(),
        samples: samples.clone(),
        shared: None,
        engine: None,
    };
    if in_call {
        // the call owns the microphone
        r.phase = Phase::Unsupported;
    } else {
        let shared = zrzur_voice::Shared::new();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<i16>>(1000);
        r.engine = Some(zrzur_voice::audio::start(shared.clone(), input, output, tx));
        r.shared = Some(shared);
        // the frames into the buffer, on their own thread
        std::thread::Builder::new()
            .name("voice-recorder".into())
            .spawn(move || {
                while let Some(frame) = rx.blocking_recv() {
                    let Ok(mut s) = samples.lock() else { break };
                    if s.len() < (MAX_SECONDS as usize + 1) * RATE as usize {
                        s.extend_from_slice(&frame);
                    }
                }
            })
            .ok();
    }
    cx.global_mut::<Recorder>().0 = Some(r);
    meter(channel.to_owned(), cx);
    cx.refresh_windows();
}

/// (lane media) The meter's bar for the newest `n` samples: their RMS in
/// dB, -50 dB (silence) to 0 dB mapped onto 0.08..1.
fn window_level(samples: &[i16], n: usize) -> f32 {
    let tail = &samples[samples.len().saturating_sub(n)..];
    if tail.is_empty() {
        return 0.08;
    }
    let sum: f32 = tail.iter().map(|s| (*s as f32 / 32768.).powi(2)).sum();
    let rms = (sum / tail.len() as f32).sqrt().max(1e-6);
    ((20. * rms.log10() + 50.) / 50.).clamp(0.08, 1.)
}

/// The level meter and the timer, every 100 ms while recording.
fn meter(channel: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let more = cx.update(|cx| {
                let Some(r) = cx
                    .global_mut::<Recorder>()
                    .0
                    .as_mut()
                    .filter(|r| r.channel == channel)
                else {
                    return false;
                };
                let have = r.samples.lock().map(|s| s.len()).unwrap_or(0);
                match r.phase {
                    Phase::Starting => {
                        let trouble = r.shared.as_ref().is_some_and(|s| {
                            s.device_trouble() & zrzur_voice::audio::MIC_DOWN != 0
                        });
                        if have > 0 {
                            r.phase = Phase::Recording;
                            r.started = Instant::now();
                        } else if trouble || r.started.elapsed() > Duration::from_secs(4) {
                            r.phase = Phase::Blocked;
                            r.engine = None;
                        }
                    }
                    Phase::Recording => {
                        r.seconds = r.started.elapsed().as_secs_f64();
                        if r.seconds >= MAX_SECONDS {
                            r.phase = Phase::Limit;
                            r.engine = None;
                        } else {
                            // (lane media) the sound of the last 100 ms that
                            // went into the file (not one 10 ms frame of the
                            // call's level), on a 50 dB scale: the web's
                            // `rms * 4` rides on Chrome's auto gain, and
                            // without it a desk mic stayed on the 0.08 floor
                            // (the meter looked flat)
                            let level = r
                                .samples
                                .lock()
                                .map(|s| window_level(&s, RATE as usize / 10))
                                .unwrap_or(0.08);
                            log::debug!("recorder: meter {level:.2}");
                            r.levels.pop_front();
                            r.levels.push_back(level);
                        }
                    }
                    _ => {}
                }
                let more = matches!(r.phase, Phase::Starting | Phase::Recording);
                // the meter is in the main window's composer only (redraw.rs)
                crate::redraw::main(cx);
                more
            });
            if !more {
                break;
            }
        }
    })
    .detach();
}

/// `send()`: under half a second only closes.
pub fn send(state: &Entity<AppState>, window: Option<&mut gpui::Window>, cx: &mut App) {
    let Some(r) = cx.global_mut::<Recorder>().0.take() else {
        return;
    };
    drop(r.engine);
    let samples = r
        .samples
        .lock()
        .map(|mut s| std::mem::take(&mut *s))
        .unwrap_or_default();
    if r.seconds < 0.5 || samples.len() < RATE as usize / 2 {
        cx.refresh_windows();
        return;
    }
    // Opus in Ogg, as the web records (`voice-message-<ms>.ogg`)
    let bytes = match super::voice_ogg::encode(&samples) {
        Ok(b) => Arc::new(b),
        Err(e) => {
            log::warn!("voice message: {e}");
            state.update(cx, |s, cx| {
                s.show_error(
                    t("This browser can't record voice messages.").into_owned(),
                    cx,
                )
            });
            cx.refresh_windows();
            return;
        }
    };
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file = OutgoingFile {
        name: format!("voice-message-{ms}.ogg"),
        size: bytes.len() as u64,
        content_type: "audio/ogg".into(),
        source: FileSource::Bytes(bytes),
    };
    let channel = r.channel.clone();
    // `sendVoice`: through the channel's message box, so the draft text and
    // the reply go with it; alone when no view shows the channel
    let mut file = Some(file);
    let view = cx.try_global::<Views>().and_then(|v| {
        v.0.iter()
            .filter_map(|w| w.upgrade())
            .find(|e| e.read(cx).channel_id() == Some(channel.as_str()))
    });
    if let Some(view) = view {
        match window {
            // a click: already inside the window
            Some(window) => {
                if let Some(f) = file.take() {
                    view.update(cx, |v, cx| v.send_voice(f, window, cx));
                }
            }
            None => {
                // a dev command: the focused window, or the first one when
                // the app is in the background
                if let Some(win) = cx
                    .active_window()
                    .or_else(|| cx.windows().into_iter().next())
                {
                    let _ = win.update(cx, |_, window, cx| {
                        if let Some(f) = file.take() {
                            view.update(cx, |v, cx| v.send_voice(f, window, cx));
                        }
                    });
                }
            }
        }
    }
    if let Some(f) = file {
        state.update(cx, |s, cx| {
            s.send_with_files(&channel, "", Vec::new(), vec![f], cx)
        });
    }
    cx.refresh_windows();
}

/// The chat views on screen (they register while drawing).
#[derive(Default)]
struct Views(Vec<gpui::WeakEntity<crate::ui::chat::ChatView>>);
impl gpui::Global for Views {}

/// Called by `ChatView::render`.
pub fn register(view: gpui::WeakEntity<crate::ui::chat::ChatView>, cx: &mut App) {
    if !cx.has_global::<Views>() {
        cx.set_global(Views::default());
    }
    let v = cx.global_mut::<Views>();
    if v.0.iter().any(|w| w == &view) {
        return;
    }
    v.0.retain(|w| w.upgrade().is_some());
    v.0.push(view);
}

/// The docked recorder in the message box's place, or `None` when it is
/// closed in this channel.
pub fn dock(state: &Entity<AppState>, channel: &str, p: &Palette, cx: &App) -> Option<AnyElement> {
    let r = rec(cx).filter(|r| r.channel == channel)?;
    let rtl = is_rtl();
    let reduced = crate::ui::kit::motion::reduced(cx);
    let danger = p.danger;
    let cancel_hover = danger.opacity(0.12);
    let fg_muted = p.fg_muted;
    let cancel = div()
        .id("recorder-cancel")
        .flex_none()
        .size(px(40.))
        .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |d| d.bg(cancel_hover))
        .child(icons::icon("trash", 18., fg_muted))
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Discard recording").into_owned(),
        ))
        .on_click(|_, _, cx| close(cx));

    let note = |text: String| {
        div()
            .flex_1()
            .text_size(px(13.))
            .text_color(fg_muted)
            .child(text)
    };
    let middle: Vec<AnyElement> = match r.phase {
        Phase::Starting => {
            vec![note(t("Starting the microphone…").into_owned()).into_any_element()]
        }
        Phase::Blocked => vec![
            note(
                t("Microphone access is blocked. Allow it in your browser to record.").into_owned(),
            )
            .into_any_element(),
        ],
        Phase::Unsupported => vec![
            note(t("This browser can't record voice messages.").into_owned()).into_any_element(),
        ],
        Phase::Recording | Phase::Limit => {
            let paused = r.phase == Phase::Limit;
            let dot = div().flex_none().size(px(10.)).rounded_full().bg(danger);
            let dot: AnyElement = if paused {
                dot.opacity(0.5).into_any_element()
            } else if reduced {
                dot.into_any_element()
            } else {
                dot.with_animation(
                    "recorder-dot",
                    Animation::new(Duration::from_millis(1200)).repeat(),
                    |d, t| d.opacity(1. - 0.65 * (1. - (2. * t - 1.).abs())),
                )
                .into_any_element()
            };
            let bar = p.accent.opacity(0.7);
            let wave = crate::ui::kit::hrow()
                .flex_1()
                .min_w_0()
                .h(px(26.))
                .gap(px(2.))
                .children(r.levels.iter().map(|l| {
                    div()
                        .flex_1()
                        .min_w(px(2.))
                        .max_w(px(4.))
                        .h(gpui::relative(l.max(0.04)))
                        .rounded(px(2.))
                        .bg(bar)
                }));
            let mut v = vec![
                dot,
                div()
                    .flex_none()
                    .min_w(px(34.))
                    .text_size(px(12.))
                    .text_color(p.fg_primary)
                    .child(super::media::media_time(r.seconds))
                    .into_any_element(),
                wave.into_any_element(),
            ];
            if paused {
                v.push(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(fg_muted)
                        .child(t("Limit reached").into_owned())
                        .into_any_element(),
                );
            }
            v
        }
    };
    let ready = matches!(r.phase, Phase::Recording | Phase::Limit);
    let hover = p.accent_hover;
    let st = state.clone();
    let send_btn = div()
        .id("recorder-send")
        .flex_none()
        .size(px(40.))
        .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
        .flex()
        .items_center()
        .justify_center()
        .bg(tokens::accent_fill())
        .when(!ready, |d| d.opacity(0.4))
        .when(ready, |d| d.cursor_pointer().hover(move |d| d.bg(hover)))
        .child(icons::icon("paper-plane-tilt", 18., gpui::white()))
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Send voice message").into_owned(),
        ))
        .when(ready, |d| {
            d.on_click(move |_, window, cx| send(&st, Some(window), cx))
        });

    let bar = crate::ui::kit::hrow()
        .id(SharedString::from(format!("recorder:{channel}")))
        .min_h(px(56.))
        .mb(px(8.))
        .gap(px(12.))
        .py(px(7.))
        .when(!rtl, |d| d.pl(px(7.)).pr(px(12.)))
        .when(rtl, |d| d.pr(px(7.)).pl(px(12.)))
        .rounded(px(12.))
        .border_1()
        .border_color(tokens::border_subtle())
        .bg(p.boxed)
        .text_color(p.fg_primary)
        .child(cancel)
        .children(middle)
        .child(send_btn);
    let bar = if reduced {
        bar.into_any_element()
    } else {
        bar.with_animation(
            "recorder-in",
            Animation::new(Duration::from_millis(140)),
            |d, t| d.opacity(t),
        )
        .into_any_element()
    };
    // in the message box's place: the box's own side margins
    Some(div().flex_none().px(px(12.)).child(bar).into_any_element())
}

#[cfg(test)]
mod level_tests {
    use super::window_level;

    #[test]
    fn meter_follows_the_sound() {
        let quiet = vec![0i16; 4800];
        let speech: Vec<i16> = (0..4800)
            .map(|i| ((i as f32 * 0.06).sin() * 1600.) as i16)
            .collect();
        let loud: Vec<i16> = (0..4800)
            .map(|i| ((i as f32 * 0.06).sin() * 16000.) as i16)
            .collect();
        assert_eq!(window_level(&quiet, 4800), 0.08);
        let (s, l) = (window_level(&speech, 4800), window_level(&loud, 4800));
        assert!(s > 0.3 && s < l && l > 0.8, "{s} {l}");
    }
}

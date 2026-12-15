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
//! The file sent is `voice-message-<ms>.wav` (16 kHz mono PCM). The web
//! records AAC / Opus; no encoder for those is in the tree yet (see
//! `native-test/WIRING-TODO.md`), so other clients show it as an audio file.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use gpui_component::{h_flex};
use zrzur_i18n::t;

use crate::state::{AppState, FileSource, OutgoingFile};
use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::menus::icons;
use crate::ui::is_rtl;

/// `WAVEFORM_BARS`
const BARS: usize = 40;
/// `MAX_VOICE_SECONDS`
const MAX_SECONDS: f64 = 300.;
const RATE: u32 = 48_000;
const OUT_RATE: u32 = 16_000;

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
        (vs.phase != crate::voice::Phase::Idle, s.input.clone(), s.output.clone())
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

/// The level meter and the timer, every 100 ms while recording.
fn meter(channel: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let more = cx.update(|cx| {
                let Some(r) = cx.global_mut::<Recorder>().0.as_mut().filter(|r| r.channel == channel) else {
                    return false;
                };
                let have = r.samples.lock().map(|s| s.len()).unwrap_or(0);
                match r.phase {
                    Phase::Starting => {
                        let trouble = r.shared.as_ref().is_some_and(|s| s.device_trouble() & zrzur_voice::audio::MIC_DOWN != 0);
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
                            let level = r.shared.as_ref().map(|s| s.level()).unwrap_or(0.);
                            let level = (level * 4.).clamp(0.08, 1.);
                            r.levels.pop_front();
                            r.levels.push_back(level);
                        }
                    }
                    _ => {}
                }
                let more = matches!(r.phase, Phase::Starting | Phase::Recording);
                cx.refresh_windows();
                more
            });
            if !more {
                break;
            }
        }
    })
    .detach();
}

/// 48 kHz mono to a 16 kHz mono 16-bit WAV file.
fn wav(samples: &[i16]) -> Vec<u8> {
    let step = (RATE / OUT_RATE) as usize;
    let down: Vec<i16> = samples
        .chunks(step)
        .map(|c| (c.iter().map(|&s| s as i32).sum::<i32>() / c.len() as i32) as i16)
        .collect();
    let data = (down.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&OUT_RATE.to_le_bytes());
    out.extend_from_slice(&(OUT_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in down {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// `send()`: under half a second only closes.
fn send(state: &Entity<AppState>, cx: &mut App) {
    let Some(r) = cx.global_mut::<Recorder>().0.take() else { return };
    drop(r.engine);
    let samples = r.samples.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default();
    if r.seconds < 0.5 || samples.len() < RATE as usize / 2 {
        cx.refresh_windows();
        return;
    }
    let bytes = Arc::new(wav(&samples));
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let file = OutgoingFile {
        name: format!("voice-message-{ms}.wav"),
        size: bytes.len() as u64,
        content_type: "audio/wav".into(),
        source: FileSource::Bytes(bytes),
    };
    let channel = r.channel.clone();
    state.update(cx, |s, cx| s.send_with_files(&channel, "", Vec::new(), vec![file], cx));
    cx.refresh_windows();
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
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |d| d.bg(cancel_hover))
        .child(icons::icon("trash", 18., fg_muted))
        .tooltip(crate::ui::kit::tooltip::tooltip(t("Discard recording").into_owned()))
        .on_click(|_, _, cx| close(cx));

    let note = |text: String| div().flex_1().text_size(px(13.)).text_color(fg_muted).child(text);
    let middle: Vec<AnyElement> = match r.phase {
        Phase::Starting => vec![note(t("Starting the microphone…").into_owned()).into_any_element()],
        Phase::Blocked => vec![note(t("Microphone access is blocked. Allow it in your browser to record.").into_owned()).into_any_element()],
        Phase::Unsupported => vec![note(t("This browser can't record voice messages.").into_owned()).into_any_element()],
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
            let wave = h_flex()
                .flex_1()
                .min_w_0()
                .h(px(26.))
                .gap(px(2.))
                .when(rtl, |d| d.flex_row_reverse())
                .children(r.levels.iter().map(|l| {
                    div().flex_1().min_w(px(2.)).max_w(px(4.)).h(gpui::relative(l.max(0.04))).rounded(px(2.)).bg(bar)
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
                v.push(div().flex_none().text_size(px(13.)).text_color(fg_muted).child(t("Limit reached").into_owned()).into_any_element());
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
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tokens::accent_fill())
        .when(!ready, |d| d.opacity(0.4))
        .when(ready, |d| d.cursor_pointer().hover(move |d| d.bg(hover)))
        .child(icons::icon("paper-plane-tilt", 18., gpui::white()))
        .tooltip(crate::ui::kit::tooltip::tooltip(t("Send voice message").into_owned()))
        .when(ready, |d| d.on_click(move |_, _, cx| send(&st, cx)));

    let bar = h_flex()
        .id(SharedString::from(format!("recorder:{channel}")))
        .min_h(px(56.))
        .mb(px(8.))
        .gap(px(12.))
        .py(px(7.))
        .when(!rtl, |d| d.pl(px(7.)).pr(px(12.)))
        .when(rtl, |d| d.pr(px(7.)).pl(px(12.)).flex_row_reverse())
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
        bar.with_animation("recorder-in", Animation::new(Duration::from_millis(140)), |d, t| d.opacity(t))
            .into_any_element()
    };
    // in the message box's place: the box's own side margins
    Some(div().flex_none().px(px(12.)).child(bar).into_any_element())
}

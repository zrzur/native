//! The players of a message's files:
//!
//! - `elements/VoiceMessage.tsx`: a voice note (a file named
//!   `voice-message-<n>.<ext>`) as one rounded pill, the accent play button,
//!   40 bars that fill as it plays (click to seek) and the time; songs and
//!   other audio share the look with the file's name and size above the
//!   bars and a download button.
//! - `elements/MediaPlayer.tsx` / `LazyMediaPlayer.tsx`: a video in its box,
//!   the big play button, then the seek bar, play / pause, the time, mute
//!   and full screen.
//! - `elements/PlaybackFailure.tsx`: after a failure the play button turns
//!   into the retry arrow and the time reads "Try again".
//!
//! The sound and pictures come from the app's own player engine (lane
//! "media", `crate::media`, `native-test/inv/media-api.md`): every control
//! here goes through [`Playback`], which mirrors `zrzur_media::Engine`
//! (implemented in `media/mod.rs`). Swap point: [`engine_for`]; [`Stub`]
//! is a silent stand-in that keeps the state and a clock.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div,
    linear_color_stop, linear_gradient, px,
};
use gpui::TaskExt as _;
use gpui_component::{h_flex, v_flex};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::menus::icons;
use crate::ui::is_rtl;

// ------------------------------------------------------------ engine API

/// What a file plays as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
}

/// `zrzur_media::State`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Failed,
}

/// The controls of one player (`zrzur_media::Engine`'s surface).
pub trait Playback {
    fn play(&self);
    fn pause(&self);
    fn seek(&self, secs: f64);
    fn set_volume(&self, v: f32);
    fn set_muted(&self, m: bool);
    fn volume(&self) -> f32;
    fn muted(&self) -> bool;
    fn duration(&self) -> f64;
    fn position(&self) -> f64;
    fn state(&self) -> State;
    fn toggle(&self) {
        if self.state() == State::Playing { self.pause() } else { self.play() }
    }
}

/// A silent stand-in until the media engine lands: keeps the state, the
/// volume and a wall clock, plays no sound and shows no picture.
#[allow(dead_code)]
pub struct Stub {
    inner: std::cell::RefCell<StubState>,
}

struct StubState {
    state: State,
    started: Option<Instant>,
    offset: f64,
    volume: f32,
    muted: bool,
}

#[allow(dead_code)]
impl Stub {
    pub fn new() -> Self {
        Self { inner: std::cell::RefCell::new(StubState { state: State::Idle, started: None, offset: 0., volume: 1., muted: false }) }
    }
}

impl Default for Stub {
    fn default() -> Self {
        Self::new()
    }
}

impl Playback for Stub {
    fn play(&self) {
        let mut s = self.inner.borrow_mut();
        s.state = State::Playing;
        s.started = Some(Instant::now());
    }
    fn pause(&self) {
        let mut s = self.inner.borrow_mut();
        if let Some(at) = s.started.take() {
            s.offset += at.elapsed().as_secs_f64();
        }
        s.state = State::Paused;
    }
    fn seek(&self, secs: f64) {
        let mut s = self.inner.borrow_mut();
        s.offset = secs.max(0.);
        if s.started.is_some() {
            s.started = Some(Instant::now());
        }
    }
    fn set_volume(&self, v: f32) {
        self.inner.borrow_mut().volume = v.clamp(0., 1.);
    }
    fn set_muted(&self, m: bool) {
        self.inner.borrow_mut().muted = m;
    }
    fn volume(&self) -> f32 {
        self.inner.borrow().volume
    }
    fn muted(&self) -> bool {
        self.inner.borrow().muted
    }
    fn duration(&self) -> f64 {
        0.
    }
    fn position(&self) -> f64 {
        let s = self.inner.borrow();
        s.offset + s.started.map(|a| a.elapsed().as_secs_f64()).unwrap_or(0.)
    }
    fn state(&self) -> State {
        self.inner.borrow().state
    }
}

/// The engine for one file: the app's own player (`crate::media`, lane
/// "media"; `zrzur_media::Engine`). [`Stub`] stays for tests and as the
/// fallback shape.
pub fn engine_for(src: &str, kind: Kind) -> Rc<dyn Playback> {
    crate::media::playback_for(src, kind)
}

/// The video's picture from the engine, drawn when the row is (it needs
/// the window to put frames on the GPU).
#[derive(IntoElement)]
struct VideoSurface {
    src: String,
}

impl RenderOnce for VideoSurface {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        crate::media::surface(&self.src, window, cx)
    }
}

/// The full-screen button: the same engine in a borderless window over the
/// whole display (`media::player::Player`, which leaves it again).
fn open_fullscreen(src: String, window: &mut Window, cx: &mut App) {
    let bounds = window.display(cx).map(|d| d.bounds()).unwrap_or_else(|| window.bounds());
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Fullscreen(bounds)),
        titlebar: None,
        ..Default::default()
    };
    // the task must live on: dropping it cancels the window
    cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| crate::media::player::Player::new(src, crate::media::Kind::Video, true, cx));
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    })
    .detach_and_log_err(cx);
}

/// One shared player per file (`voiceClip`), kept while the row is drawn
/// again or scrolled away.
#[derive(Default)]
struct Clips {
    clips: HashMap<String, Rc<dyn Playback>>,
    ticking: bool,
}
impl gpui::Global for Clips {}

fn clip(src: &str, kind: Kind, cx: &mut App) -> Rc<dyn Playback> {
    if !cx.has_global::<Clips>() {
        cx.set_global(Clips::default());
    }
    cx.global_mut::<Clips>().clips.entry(src.to_owned()).or_insert_with(|| engine_for(src, kind)).clone()
}

fn peek(src: &str, cx: &App) -> Option<Rc<dyn Playback>> {
    cx.try_global::<Clips>().and_then(|c| c.clips.get(src).cloned())
}

/// Only one player plays at a time (`takeTurn`).
fn take_turn(src: &str, cx: &mut App) {
    if let Some(c) = cx.try_global::<Clips>() {
        for (k, other) in &c.clips {
            if k != src && other.state() == State::Playing {
                other.pause();
            }
        }
    }
}

/// Redraws while anything plays (the time and the bars move).
fn tick(cx: &mut App) {
    if cx.global::<Clips>().ticking {
        return;
    }
    cx.global_mut::<Clips>().ticking = true;
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let more = cx.update(|cx| {
                let playing = cx.global::<Clips>().clips.values().any(|c| c.state() == State::Playing);
                cx.refresh_windows();
                if !playing {
                    cx.global_mut::<Clips>().ticking = false;
                }
                playing
            });
            if !more {
                break;
            }
        }
    })
    .detach();
}

fn press_play(src: &str, kind: Kind, cx: &mut App) {
    let c = clip(src, kind, cx);
    if c.state() != State::Playing {
        take_turn(src, cx);
    }
    c.toggle();
    crate::media::wake(cx);
    tick(cx);
    cx.refresh_windows();
}

/// `PlaybackFailure` / `usePlaybackFailureText`: why a file did not play,
/// on the retry button (the web's description of "Try again").
pub fn failure_text() -> String {
    t("This file could not be played. Check your connection and try again.").into_owned()
}

/// `mediaTime()`: "m:ss".
pub fn media_time(value: f64) -> String {
    if !value.is_finite() || value < 0. {
        return "0:00".into();
    }
    let s = value.floor() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// `isVoiceMessageName`: `voice-message-<digits>.(ogg|webm|m4a|mp4)`.
pub fn is_voice_message_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("voice-message-") else { return false };
    let Some((num, ext)) = rest.split_once('.') else { return false };
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) && matches!(ext, "ogg" | "webm" | "m4a" | "mp4")
}

/// `placeholderBars`: stand-in bars, the same for the same file (FNV-1a).
pub fn placeholder_bars(seed: &str, count: usize) -> Vec<f32> {
    let mut hash: u32 = 2166136261;
    for ch in seed.encode_utf16() {
        hash = (hash ^ ch as u32).wrapping_mul(16777619);
    }
    (0..count)
        .map(|i| {
            hash = (hash ^ (i as u32 + 1)).wrapping_mul(2654435761);
            0.2 + (hash % 1000) as f32 / 1250.
        })
        .collect()
}

const WAVEFORM_BARS: usize = 40;

// ------------------------------------------------------------ voice note

/// `VoiceMessage`: `title` / `detail` / `download` for songs and other audio.
pub fn voice_message(
    src: &str,
    title: Option<String>,
    detail: Option<String>,
    download: Option<String>,
    p: &Palette,
    cx: &App,
) -> AnyElement {
    let rtl = is_rtl();
    let c = peek(src, cx);
    let state = c.as_ref().map(|c| c.state()).unwrap_or(State::Idle);
    let playing = state == State::Playing;
    let failed = state == State::Failed;
    let current = c.as_ref().map(|c| c.position()).unwrap_or(0.);
    let duration = c.as_ref().map(|c| c.duration()).filter(|d| d.is_finite() && *d > 0.).unwrap_or(0.);
    let progress = if duration > 0. { (current / duration).min(1.) } else { 0. };
    let bars = placeholder_bars(src, WAVEFORM_BARS);
    let n = bars.len();
    let played = p.accent_text;
    let rest = p.fg_primary.opacity(0.28);
    let wave_h = if title.is_some() { 20. } else { 26. };
    let id = SharedString::from(format!("voice:{src}"));
    let bounds: Rc<std::cell::Cell<Bounds<Pixels>>> = Rc::new(std::cell::Cell::new(Bounds::default()));
    let b2 = bounds.clone();
    let src_seek = src.to_owned();
    let wave = h_flex()
        .id(SharedString::from(format!("voice-wave:{src}")))
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(wave_h))
        .gap(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
        .when(rtl, |d| d.flex_row_reverse())
        .children(bars.iter().enumerate().map(|(i, h)| {
            let on = (i as f64 + 0.5) / n as f64 <= progress;
            div()
                .flex_1()
                .min_w(px(2.))
                .max_w(px(4.))
                .h(gpui::relative(*h))
                .rounded(px(2.))
                .bg(if on { played } else { rest })
        }))
        .child(
            canvas(move |b, _, _| b2.set(b), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
            // `seekTo`: the pointer's share of the waveform's width
            let Some(c) = peek(&src_seek, cx) else { return };
            let d = c.duration();
            if !(d > 0.) {
                return;
            }
            let b = bounds.get();
            let w = f32::from(b.size.width).max(1.);
            let mut ratio = (f32::from(ev.position.x) - f32::from(b.origin.x)) / w;
            if rtl {
                ratio = 1. - ratio;
            }
            c.seek(ratio.clamp(0., 1.) as f64 * d);
            cx.refresh_windows();
        });

    let src_play = src.to_owned();
    let play_hover = p.accent_hover;
    let label = if failed {
        failure_text()
    } else if playing {
        t("Pause").into_owned()
    } else {
        t("Play").into_owned()
    };
    let play = div()
        .id(SharedString::from(format!("voice-play:{src}")))
        .flex_none()
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tokens::accent_fill())
        .hover(move |d| d.bg(play_hover))
        .cursor_pointer()
        .child(if failed {
            icons::icon("arrow-clockwise", 16., gpui::white())
        } else {
            icons::filled(if playing { "pause" } else { "play" }, 16., gpui::white())
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(move |_, _, cx| press_play(&src_play, Kind::Audio, cx));

    let time = div()
        .flex_none()
        .min_w(px(34.))
        .text_size(px(12.))
        .text_color(p.fg_muted)
        .when(!rtl, |d| d.text_right())
        .child(if failed {
            t("Try again").into_owned()
        } else {
            media_time(if playing || current > 0. { current } else { duration })
        });

    let middle: AnyElement = match &title {
        None => wave.into_any_element(),
        Some(name) => v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .child(
                h_flex()
                    .min_w_0()
                    .gap(px(8.))
                    .items_baseline()
                    .when(rtl, |d| d.flex_row_reverse())
                    .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                    .children(detail.clone().map(|d| div().flex_none().text_size(px(11.5)).text_color(p.fg_muted).child(d))),
            )
            .child(wave)
            .into_any_element(),
    };

    let download = download.map(|url| {
        let hover = p.fg_primary.opacity(0.08);
        let fg = p.fg_muted;
        div()
            .id(SharedString::from(format!("voice-download:{src}")))
            .flex_none()
            .size(px(34.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(move |d| d.bg(hover))
            .cursor_pointer()
            .child(icons::icon("download-simple", 18., fg))
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Download").into_owned()))
            .on_click(move |_, _, cx| cx.open_url(&url))
    });

    h_flex()
        .id(id)
        .w(px(320.))
        .max_w_full()
        .h(px(48.))
        .gap(px(10.))
        .when(!rtl, |d| d.pl(px(8.)).pr(px(14.)))
        .when(rtl, |d| d.pr(px(8.)).pl(px(14.)).flex_row_reverse())
        .rounded_full()
        .border_1()
        .border_color(tokens::border_subtle())
        .bg(p.boxed)
        .text_color(p.fg_primary)
        .child(play)
        .child(middle)
        .child(time)
        .children(download)
        .into_any_element()
}

// ------------------------------------------------------------ video

/// `MediaPlayer kind="video"` in a `w`×`h` box: the picture (from the
/// engine; a dark box until it lands), the big play button while paused,
/// and the controls along the bottom on a dark fade.
pub fn video_player(src: &str, w: f32, h: f32, p: &Palette, cx: &App) -> AnyElement {
    let rtl = is_rtl();
    let c = peek(src, cx);
    let state = c.as_ref().map(|c| c.state()).unwrap_or(State::Idle);
    let playing = state == State::Playing;
    let failed = state == State::Failed;
    let current = c.as_ref().map(|c| c.position()).unwrap_or(0.);
    let duration = c.as_ref().map(|c| c.duration()).unwrap_or(0.);
    let known = duration.is_finite() && duration > 0.;
    let muted = c.as_ref().is_some_and(|c| c.muted() || c.volume() == 0.);
    let fg = tokens::hex(0xF5F6FF);
    let btn_hover = tokens::rgba(134, 143, 190, 0.2);
    let button = |id: String, icon: &'static str, filled: bool, tip: String| {
        div()
            .id(SharedString::from(id))
            .flex_none()
            .size(px(30.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |d| d.bg(btn_hover))
            .child(if filled { icons::filled(icon, 18., fg) } else { icons::icon(icon, 18., fg) })
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
    };
    let (s1, s2, s3, s4) = (src.to_owned(), src.to_owned(), src.to_owned(), src.to_owned());
    let big_play = (!playing && !failed).then(|| {
        div().absolute().inset_0().flex().items_center().justify_center().child(
            div()
                .id(SharedString::from(format!("video-bigplay:{src}")))
                .size(px(56.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.55))
                .cursor_pointer()
                .child(icons::filled("play", 26., gpui::white()))
                .on_click(move |_, _, cx| press_play(&s1, Kind::Video, cx)),
        )
    });
    let progress = if known { (current / duration).clamp(0., 1.) as f32 } else { 0. };
    let track = tokens::rgba(169, 177, 200, 0.25);
    let accent = p.accent;
    let seek = div()
        .relative()
        .w_full()
        .h(px(18.))
        .flex()
        .items_center()
        .when(!known, |d| d.opacity(0.4))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(3.))
                .rounded(px(10.))
                .bg(track)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .when(!rtl, |d| d.left_0())
                        .when(rtl, |d| d.right_0())
                        .w(gpui::relative(progress))
                        .rounded(px(10.))
                        .bg(accent),
                ),
        );
    let toolbar = h_flex()
        .min_h(px(32.))
        .gap(px(6.))
        .when(rtl, |d| d.flex_row_reverse())
        .child(
            button(
                format!("video-play:{src}"),
                if failed { "arrow-clockwise" } else if playing { "pause" } else { "play" },
                !failed,
                if failed { failure_text() } else if playing { t("Pause").into_owned() } else { t("Play").into_owned() },
            )
            .on_click(move |_, _, cx| press_play(&s2, Kind::Video, cx)),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .text_size(px(11.))
                .whitespace_nowrap()
                .when(rtl, |d| d.flex_row_reverse())
                .when(failed, |d| d.child(t("Try again").into_owned()))
                .when(!failed, |d| {
                    d.child(media_time(current)).child(div().opacity(0.65).child(format!(" / {}", media_time(duration))))
                }),
        )
        .child(
            button(
                format!("video-mute:{src}"),
                if muted { "speaker-slash" } else { "speaker-high" },
                false,
                if muted { t("Unmute").into_owned() } else { t("Mute").into_owned() },
            )
            .on_click(move |_, _, cx| {
                let c = clip(&s3, Kind::Video, cx);
                c.set_muted(!c.muted());
                cx.refresh_windows();
            }),
        )
        .child(
            button(format!("video-full:{src}"), "arrows-out", false, t("Fullscreen").into_owned())
                .on_click(move |_, window, cx| open_fullscreen(s4.clone(), window, cx)),
        );
    div()
        .id(SharedString::from(format!("video:{src}")))
        .relative()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .rounded(px(8.))
        .bg(tokens::hex(0x080A10))
        .text_color(fg)
        .child(div().absolute().inset_0().child(VideoSurface { src: src.to_owned() }))
        .children(big_play)
        .child(
            v_flex()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .pt(px(24.))
                .px(px(10.))
                .pb(px(6.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(gpui::transparent_black(), 0.),
                    linear_color_stop(tokens::rgba(8, 10, 18, 0.92), 1.),
                ))
                .child(seek)
                .child(toolbar),
        )
        .into_any_element()
}

/// The player for a message file, or `None` when the file is no voice
/// note, song or video (the chat then draws its file card). `url` is the
/// file's address on the media server (`/original` is added for playing).
pub fn attachment(f: &v0::File, url: &str, p: &Palette, cx: &App) -> Option<AnyElement> {
    let original = format!("{url}/original");
    let voice = is_voice_message_name(&f.filename)
        && matches!(f.metadata, v0::Metadata::Audio { .. } | v0::Metadata::Video { .. } | v0::Metadata::File { .. });
    if voice {
        return Some(voice_message(&original, None, None, None, p, cx));
    }
    match &f.metadata {
        v0::Metadata::Audio { .. } => Some(voice_message(
            &original,
            Some(f.filename.clone()),
            Some(crate::ui::composer_files::human_size(f.size.max(0) as u64)),
            Some(original.clone()),
            p,
            cx,
        )),
        v0::Metadata::Video { width, height, .. } => {
            // `SizedContent`: at most 400 × 300, the file's own shape
            let (w, h) = (*width as f32, *height as f32);
            let scale = (400. / w.max(1.)).min(300. / h.max(1.)).min(1.);
            let (w, h) = if w > 0. && h > 0. { (w * scale, h * scale) } else { (400., 225.) };
            Some(video_player(&original, w.max(160.), h.max(90.), p, cx))
        }
        _ => None,
    }
}

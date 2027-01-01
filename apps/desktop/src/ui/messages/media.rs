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

use gpui::TaskExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, linear_color_stop, linear_gradient,
    px,
};
use gpui_component::{h_flex, v_flex};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::is_rtl;
use crate::ui::menus::icons;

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
        if self.state() == State::Playing {
            self.pause()
        } else {
            self.play()
        }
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
        Self {
            inner: std::cell::RefCell::new(StubState {
                state: State::Idle,
                started: None,
                offset: 0.,
                volume: 1.,
                muted: false,
            }),
        }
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
fn open_fullscreen(src: String, title: Option<String>, window: &mut Window, cx: &mut App) {
    let bounds = window
        .display(cx)
        .map(|d| d.bounds())
        .unwrap_or_else(|| window.bounds());
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Fullscreen(bounds)),
        titlebar: None,
        ..Default::default()
    };
    // the task must live on: dropping it cancels the window
    cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| {
            crate::media::player::Player::new(src, title, crate::media::Kind::Video, true, cx)
        });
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
    cx.global_mut::<Clips>()
        .clips
        .entry(src.to_owned())
        .or_insert_with(|| engine_for(src, kind))
        .clone()
}

/// (media lane) Let go of the shared player of `src` (its row was not
/// drawn for a while and it is not playing): `crate::media::collect`.
pub fn forget_clip(src: &str, cx: &mut App) {
    if cx.has_global::<Clips>() {
        cx.global_mut::<Clips>().clips.remove(src);
    }
}

fn peek(src: &str, cx: &App) -> Option<Rc<dyn Playback>> {
    cx.try_global::<Clips>()
        .and_then(|c| c.clips.get(src).cloned())
        // (media lane) the engine the video's first draw made for its poster and duration
        .or_else(|| crate::media::peek_playback(src))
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
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let more = cx.update(|cx| {
                let playing = cx
                    .global::<Clips>()
                    .clips
                    .values()
                    .any(|c| c.state() == State::Playing);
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

thread_local! {
    /// The players drawn in the last frames, newest last (for dev commands).
    static SEEN: std::cell::RefCell<Vec<(String, Kind)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn seen(src: &str, kind: Kind) {
    // (media lane) drawn now: its engine is kept (idle engines not drawn
    // for a while are let go, see `crate::media::collect`)
    crate::media::touch(src);
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if s.last().is_some_and(|(l, _)| l == src) {
            return;
        }
        s.retain(|(l, _)| l != src);
        s.push((src.to_owned(), kind));
        if s.len() > 64 {
            s.remove(0);
        }
    })
}

/// Dev: the newest player of `kind` drawn ("video" / "audio" / any).
fn last_seen(kind: &str) -> Option<(String, Kind)> {
    SEEN.with(|s| {
        s.borrow()
            .iter()
            .rev()
            .find(|(_, k)| match kind {
                "video" => *k == Kind::Video,
                "audio" | "voice" => *k == Kind::Audio,
                _ => true,
            })
            .cloned()
    })
}

/// Dev (`msgx-play [video|audio]`): play or pause the newest player.
pub fn dev_play(kind: &str, cx: &mut App) {
    match last_seen(kind) {
        Some((src, k)) => press_play(&src, k, cx),
        None => log::warn!("msgx-play: no player on screen"),
    }
}

/// Dev (`clip-test-state`): what the newest video is doing, in the log.
#[cfg(debug_assertions)]
pub fn dev_state(cx: &App) {
    let Some((src, _)) = last_seen("video") else {
        return log::warn!("clip-test-state: no video on screen");
    };
    match peek(&src, cx) {
        Some(c) => log::info!(
            "clip-test-state {:?} at={:.1} of={:.1} muted={} volume={:.2}",
            c.state(),
            c.position(),
            c.duration(),
            c.muted(),
            c.volume()
        ),
        None => log::info!("clip-test-state no engine"),
    }
}

/// Dev (`msgx-volume [0..1]`): show the newest video's volume slider, and
/// set the volume when given.
pub fn dev_volume(value: Option<f32>, cx: &mut App) {
    let Some((src, _)) = last_seen("video") else {
        log::warn!("msgx-volume: no video on screen");
        return;
    };
    if let Some(v) = value {
        clip(&src, Kind::Video, cx).set_volume(v.clamp(0., 1.));
    }
    set_volume_hover(&src, 0, true, cx);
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
/// (lane media) The play button's tip, read while it shows: "Pause" once
/// the click started playback (the tip was built at hover time and kept
/// saying "Play").
fn play_tip(src: &str) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let src = src.to_owned();
    crate::ui::kit::tooltip::tooltip_live(move |cx| {
        let state = peek(&src, cx).map(|c| c.state()).unwrap_or(State::Idle);
        SharedString::from(match state {
            State::Failed => failure_text(),
            State::Playing => t("Pause").into_owned(),
            _ => t("Play").into_owned(),
        })
    })
}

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
    let Some(rest) = lower.strip_prefix("voice-message-") else {
        return false;
    };
    let Some((num, ext)) = rest.split_once('.') else {
        return false;
    };
    !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
        && matches!(ext, "ogg" | "webm" | "m4a" | "mp4")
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

enum Wave {
    Loading,
    Ready(Vec<f32>, f64),
    Failed,
}

thread_local! {
    static WAVES: std::cell::RefCell<HashMap<String, Wave>> = std::cell::RefCell::new(HashMap::new());
}

/// The voice note's bars and length (`readVoice`, decoded once off the UI
/// thread by `zrzur_media::wave`); `None` while it loads or when it failed
/// (the placeholder bars stay, as on the web).
fn wave(src: &str, cx: &App) -> Option<(Vec<f32>, f64)> {
    let known = WAVES.with(|w| match w.borrow().get(src) {
        Some(Wave::Ready(b, d)) => Some(Some((b.clone(), *d))),
        Some(_) => Some(None),
        None => None,
    });
    if let Some(k) = known {
        return k;
    }
    WAVES.with(|w| w.borrow_mut().insert(src.to_owned(), Wave::Loading));
    let src = src.to_owned();
    cx.spawn(async move |cx| {
        let s2 = src.clone();
        let r = cx
            .background_executor()
            .spawn(async move { zrzur_media::wave::read_voice(&s2, WAVEFORM_BARS) })
            .await;
        let w = match r {
            Ok((bars, d)) => Wave::Ready(bars, d),
            Err(e) => {
                log::warn!("voice waveform: {e:#}");
                Wave::Failed
            }
        };
        WAVES.with(|m| m.borrow_mut().insert(src, w));
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
    None
}

// ------------------------------------------------------------ voice note

/// `seekTo`: the pointer's share of the waveform's width (mirrored in RTL)
/// times the length. (lane media) The player is made if it is not yet, so
/// a seek before the first play starts there, as on the web.
fn seek_to(
    src: &str,
    duration: f64,
    b: Bounds<Pixels>,
    at: gpui::Point<Pixels>,
    rtl: bool,
    cx: &mut App,
) {
    let c = clip(src, Kind::Audio, cx);
    let d = if duration > 0. {
        duration
    } else {
        c.duration()
    };
    if !(d > 0.) {
        return;
    }
    let w = f32::from(b.size.width).max(1.);
    let mut ratio = (f32::from(at.x) - f32::from(b.origin.x)) / w;
    if rtl {
        ratio = 1. - ratio;
    }
    c.seek(ratio.clamp(0., 1.) as f64 * d);
    cx.refresh_windows();
}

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
    seen(src, Kind::Audio);
    let c = peek(src, cx);
    let state = c.as_ref().map(|c| c.state()).unwrap_or(State::Idle);
    let playing = state == State::Playing;
    let failed = state == State::Failed;
    // (lane media) `ended`: the web sets the position back to 0 (bars
    // empty, the length shown again)
    let current = if state == State::Ended {
        0.
    } else {
        c.as_ref().map(|c| c.position()).unwrap_or(0.)
    };
    // `readVoice`: voice notes get their real waveform and length once decoded
    let read = if title.is_none() { wave(src, cx) } else { None };
    // (lane media) the web's order: the decoded length first (recorded
    // WebM files report none to the player), then the player's
    let duration = read
        .as_ref()
        .map(|(_, d)| *d)
        .filter(|d| d.is_finite() && *d > 0.)
        .or_else(|| {
            c.as_ref()
                .map(|c| c.duration())
                .filter(|d| d.is_finite() && *d > 0.)
        })
        .unwrap_or(0.);
    let progress = if duration > 0. {
        (current / duration).min(1.)
    } else {
        0.
    };
    let bars = match read {
        Some((bars, _)) if !bars.is_empty() => bars,
        _ => placeholder_bars(src, WAVEFORM_BARS),
    };
    let n = bars.len();
    let played = p.accent_text;
    let rest = p.fg_primary.opacity(0.28);
    let wave_h = if title.is_some() { 20. } else { 26. };
    let id = SharedString::from(format!("voice:{src}"));
    let bounds: Rc<std::cell::Cell<Bounds<Pixels>>> =
        Rc::new(std::cell::Cell::new(Bounds::default()));
    let b2 = bounds.clone();
    let src_seek = src.to_owned();
    let wave = crate::ui::kit::hrow()
        .id(SharedString::from(format!("voice-wave:{src}")))
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(wave_h))
        .gap(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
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
        .on_mouse_down(MouseButton::Left, {
            let bounds = bounds.clone();
            let src_seek = src_seek.clone();
            move |ev: &MouseDownEvent, _, cx| {
                seek_to(&src_seek, duration, bounds.get(), ev.position, rtl, cx)
            }
        })
        // (lane media) `onPointerMove` with the pointer captured: drag to seek
        .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                seek_to(&src_seek, duration, bounds.get(), ev.position, rtl, cx);
            }
        });

    let src_play = src.to_owned();
    let play_hover = p.accent_hover;
    let play = div()
        .id(SharedString::from(format!("voice-play:{src}")))
        .flex_none()
        .size(px(32.))
        .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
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
        .tooltip(play_tip(src))
        .on_click(move |_, _, cx| press_play(&src_play, Kind::Audio, cx));

    let time = div()
        .flex_none()
        .min_w(px(34.))
        .text_size(px(12.))
        .text_color(p.fg_muted)
        .when(!rtl, |d| d.text_right())
        .when(rtl, |d| d.text_left())
        .child(if failed {
            t("Try again").into_owned()
        } else {
            media_time(if playing || current > 0. {
                current
            } else {
                duration
            })
        });

    let middle: AnyElement = match &title {
        None => wave.into_any_element(),
        Some(name) => v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .child(
                crate::ui::kit::hrow()
                    .min_w_0()
                    .gap(px(8.))
                    .items_baseline()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .children(detail.clone().map(|d| {
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(p.fg_muted)
                            .child(d)
                    })),
            )
            .child(wave)
            .into_any_element(),
    };

    // (media lane) saved into Downloads under the file's name, as the
    // desktop app does (`crate::media::download`), its progress shown here
    let download = download.map(|url| {
        crate::media::download::button(
            SharedString::from(format!("voice-download:{src}")),
            url,
            title.clone().unwrap_or_default(),
            34.,
            18.,
            p.fg_muted,
        )
    });

    crate::ui::kit::hrow()
        .id(id)
        // (lane screens) narrower windows: the player shrinks with the message
        .w_full()
        .max_w(px(320.))
        .h(px(48.))
        .gap(px(10.))
        .when(!rtl, |d| d.pl(px(8.)).pr(px(14.)))
        .when(rtl, |d| d.pr(px(8.)).pl(px(14.)))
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
    video_player_with(src, w, h, None, p, cx)
}

/// [`video_player`] with a download button (an attachment: its original URL
/// and file name), when the video is wide enough to hold it (media lane)
pub fn video_player_with(
    src: &str,
    w: f32,
    h: f32,
    download: Option<(String, String)>,
    p: &Palette,
    cx: &App,
) -> AnyElement {
    let rtl = is_rtl();
    let name = download.as_ref().map(|(_, name)| name.clone());
    let (n1, n2, n3) = (name.clone(), name.clone(), name);
    let group = SharedString::from(format!("video-group:{src}"));
    seen(src, Kind::Video);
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
            .child(if filled {
                icons::filled(icon, 18., fg)
            } else {
                icons::icon(icon, 18., fg)
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
    };
    let (s1, s2, s3, s4) = (
        src.to_owned(),
        src.to_owned(),
        src.to_owned(),
        src.to_owned(),
    );
    let big_play = (!playing && !failed).then(|| {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id(SharedString::from(format!("video-bigplay:{src}")))
                    .size(px(56.))
                    .rounded(px(12.)) // (lane buttons) no icon in a circle
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .cursor_pointer()
                    // (lane media) not also the picture's click under it
                    .occlude()
                    .child(icons::filled("play", 26., gpui::white()))
                    .on_click(move |_, _, cx| press_play(&s1, Kind::Video, cx)),
            )
    });
    let progress = if known {
        (current / duration).clamp(0., 1.) as f32
    } else {
        0.
    };
    let track = tokens::rgba(169, 177, 200, 0.25);
    let accent = p.accent;
    // (lane media) the seek bar takes the pointer: press or drag to jump
    // (it was drawn only); its box is kept for the pointer's share
    let seek_box: Rc<std::cell::Cell<Bounds<Pixels>>> =
        Rc::new(std::cell::Cell::new(Bounds::default()));
    let (sb1, sb2, sb3) = (seek_box.clone(), seek_box.clone(), seek_box);
    let (k1, k2) = (src.to_owned(), src.to_owned());
    let seek = div()
        .id(SharedString::from(format!("video-seek:{src}")))
        .relative()
        .w_full()
        .h(px(18.))
        .flex()
        .items_center()
        .when(known, |d| d.cursor_pointer())
        .when(!known, |d| d.opacity(0.4))
        .child(
            canvas(move |b, _, _| sb1.set(b), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            seek_video(&k1, sb2.get(), ev.position, rtl, cx);
        })
        .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                seek_video(&k2, sb3.get(), ev.position, rtl, cx);
            }
        })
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
        )
        // (lane rtlfix) the range's thumb (9 px, #c8cede); the range takes
        // the page's direction, so in Arabic it starts at the right
        .child(
            div()
                .absolute()
                .top(px(4.5))
                .size(px(9.))
                .rounded_full()
                .bg(tokens::hex(0xC8CEDE))
                .when(!rtl, |d| {
                    d.left(gpui::relative(progress)).ml(px(-9. * progress))
                })
                .when(rtl, |d| {
                    d.right(gpui::relative(progress)).mr(px(-9. * progress))
                }),
        );
    let toolbar = crate::ui::kit::hrow()
        .min_h(px(32.))
        .gap(px(6.))
        .child(
            div()
                .id(SharedString::from(format!("video-play:{src}")))
                .flex_none()
                .size(px(30.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |d| d.bg(btn_hover))
                .child(if failed {
                    icons::icon("arrow-clockwise", 18., fg)
                } else {
                    icons::filled(if playing { "pause" } else { "play" }, 18., fg)
                })
                .tooltip(play_tip(src))
                .on_click(move |_, _, cx| press_play(&s2, Kind::Video, cx)),
        )
        .child(
            h_flex() // ltr-ok: laid out for both directions (order and justify_end)
                .flex_1()
                .min_w_0()
                .text_size(px(11.))
                .whitespace_nowrap()
                .overflow_hidden()
                // (lane rtlfix) `{current}<span> / {duration}</span>` in a
                // right-to-left paragraph: the numbers keep their order
                // inside, the parts run right to left ("0:12 / 0:03" seen)
                .when(rtl, |d| d.justify_end())
                .when(failed, |d| d.child(t("Try again").into_owned()))
                .when(!failed && !rtl, |d| {
                    d.child(media_time(current)).child(
                        div()
                            .opacity(0.65)
                            .child(format!(" / {}", media_time(duration))),
                    )
                })
                .when(!failed && rtl, |d| {
                    d.child(
                        div()
                            .opacity(0.65)
                            .child(format!("{} / ", media_time(duration))),
                    )
                    .child(media_time(current))
                }),
        )
        .child({
            // `z-media-volume`: the speaker, and the volume above it while
            // the pointer is on either
            let (h1, h2) = (src.to_owned(), src.to_owned());
            div()
                .id(SharedString::from(format!("video-volume:{src}")))
                .relative()
                .on_hover(move |on, _, cx| set_volume_hover(&h1, 0, *on, cx))
                .child(
                    button(
                        format!("video-mute:{src}"),
                        if muted {
                            "speaker-slash"
                        } else {
                            "speaker-high"
                        },
                        false,
                        if muted {
                            t("Unmute").into_owned()
                        } else {
                            t("Mute").into_owned()
                        },
                    )
                    .on_click(move |_, _, cx| {
                        let c = clip(&s3, Kind::Video, cx);
                        c.set_muted(!c.muted());
                        cx.refresh_windows();
                    }),
                )
                .children(volume_open(src, cx).then(|| {
                    let v = if muted {
                        0.
                    } else {
                        c.as_ref().map(|c| c.volume()).unwrap_or(1.)
                    };
                    volume_slider(&h2, v, p)
                }))
        })
        .children(download.filter(|_| w >= 200.).map(|(url, name)| {
            crate::media::download::button(
                SharedString::from(format!("video-download:{src}")),
                url,
                name,
                30.,
                18.,
                fg,
            )
        }))
        .child(
            button(
                format!("video-full:{src}"),
                "arrows-out",
                false,
                t("Fullscreen").into_owned(),
            )
            .on_click(move |_, window, cx| open_fullscreen(s4.clone(), n1.clone(), window, cx)),
        );
    // (lane media) the web's keys on the focused player: Space/K, arrows
    // (5 s), M, F; a click on the picture plays or pauses and focuses it
    let focus = video_focus(src, cx);
    let (s5, s6, f2) = (src.to_owned(), src.to_owned(), focus.clone());
    let (f3, f4) = (focus.clone(), focus.clone());
    div()
        .id(SharedString::from(format!("video:{src}")))
        .group(group.clone())
        .track_focus(&focus)
        // (lane media) the keys work without a click first: the pointer on
        // the player gives it the keys unless a text field holds them (the
        // composer being typed in keeps its Space), and a press anywhere on
        // it (picture, bar, buttons) focuses it, as the web's region does
        .on_hover(move |on, window, cx| {
            let typing = window.context_stack().iter().any(|c| c.contains("Input"));
            if *on && !typing {
                f3.focus(window, cx);
            }
        })
        .capture_any_mouse_down(move |_, window, cx| f4.focus(window, cx))
        .on_key_down(move |ev: &gpui::KeyDownEvent, window, cx| {
            let m = &ev.keystroke.modifiers;
            if !(m.control || m.alt || m.platform)
                && video_key(&s5, n2.as_deref(), ev.keystroke.key.as_str(), window, cx)
            {
                cx.stop_propagation();
            }
        })
        .relative()
        // in a narrow chat (beside a call) smaller, in its own shape
        .w(px(w))
        .max_w_full()
        .aspect_ratio(w / h)
        .overflow_hidden()
        .rounded(px(8.))
        .bg(tokens::hex(0x080A10))
        .text_color(fg)
        .child(
            div()
                .id(SharedString::from(format!("video-surface:{src}")))
                .absolute()
                .inset_0()
                .child(VideoSurface {
                    src: src.to_owned(),
                })
                // twice: full screen (the second press undoes the first
                // one's play or pause)
                .on_click(move |ev: &gpui::ClickEvent, window, cx| {
                    f2.focus(window, cx);
                    press_play(&s6, Kind::Video, cx);
                    if ev.click_count() == 2 {
                        open_fullscreen(s6.clone(), n3.clone(), window, cx);
                    }
                }),
        )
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
                // (lane detailA) the player's bottom corners
                .rounded_b(px(8.))
                // while it plays the picture is free: the bar comes with the
                // pointer (as the web's), and stays while paused
                .when(playing, |d| {
                    d.opacity(0.).group_hover(group, |s| s.opacity(1.))
                })
                // (lane media) a press on the bar is the bar's, not also the
                // picture's play/pause under it
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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

thread_local! {
    /// (lane media) one focus handle per inline video, for its keys
    static VIDEO_FOCUS: std::cell::RefCell<HashMap<String, gpui::FocusHandle>> = std::cell::RefCell::new(HashMap::new());
}

fn video_focus(src: &str, cx: &App) -> gpui::FocusHandle {
    VIDEO_FOCUS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 256 {
            m.clear();
        }
        // the web's `tabIndex={0}`: Tab reaches the player too
        m.entry(src.to_owned())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    })
}

/// The seek bar's `seekTo` (mirrored in RTL, as the web's range)
fn seek_video(src: &str, b: Bounds<Pixels>, at: gpui::Point<Pixels>, rtl: bool, cx: &mut App) {
    let c = clip(src, Kind::Video, cx);
    let d = c.duration();
    if !(d.is_finite() && d > 0.) {
        return;
    }
    let w = f32::from(b.size.width).max(1.);
    let mut ratio = (f32::from(at.x) - f32::from(b.origin.x)) / w;
    if rtl {
        ratio = 1. - ratio;
    }
    c.seek(ratio.clamp(0., 1.) as f64 * d);
    crate::media::wake(cx);
    cx.refresh_windows();
}

/// `MediaPlayer`'s keys ([`crate::media::keys`]); up and down stay the
/// chat's. True when the key was one of the player's.
fn video_key(src: &str, name: Option<&str>, key: &str, window: &mut Window, cx: &mut App) -> bool {
    use crate::media::keys::{Act, act, target};
    let Some(a) = act(key) else { return false };
    match a {
        Act::Toggle => press_play(src, Kind::Video, cx),
        Act::By(_) | Act::To(_) => {
            let c = clip(src, Kind::Video, cx);
            if let Some(to) = target(a, c.position(), c.duration()) {
                c.seek(to);
                crate::media::wake(cx);
                cx.refresh_windows();
            }
        }
        Act::Mute => {
            let c = clip(src, Kind::Video, cx);
            c.set_muted(!c.muted());
            cx.refresh_windows();
        }
        Act::Full => open_fullscreen(src.to_owned(), name.map(str::to_owned), window, cx),
        Act::Volume(_) => return false,
    }
    true
}

/// Which player's volume is shown: the speaker (0) or the slider (1) hovered.
#[derive(Default)]
struct VolumeHover(HashMap<String, [bool; 2]>);
impl gpui::Global for VolumeHover {}

fn set_volume_hover(src: &str, part: usize, on: bool, cx: &mut App) {
    if !cx.has_global::<VolumeHover>() {
        cx.set_global(VolumeHover::default());
    }
    let e = cx
        .global_mut::<VolumeHover>()
        .0
        .entry(src.to_owned())
        .or_default();
    e[part] = on;
    cx.refresh_windows();
}

fn volume_open(src: &str, cx: &App) -> bool {
    cx.try_global::<VolumeHover>()
        .and_then(|v| v.0.get(src))
        .is_some_and(|e| e[0] || e[1])
}

/// `VolumeInput`: the upright volume slider over the speaker (28 × 86,
/// popover colour, radius 6); a press or a drag sets the volume and unmutes.
fn volume_slider(src: &str, volume: f32, p: &Palette) -> AnyElement {
    let bounds: Rc<std::cell::Cell<Bounds<Pixels>>> =
        Rc::new(std::cell::Cell::new(Bounds::default()));
    let (b1, b2, b3) = (bounds.clone(), bounds.clone(), bounds);
    let (s1, s2, s3) = (src.to_owned(), src.to_owned(), src.to_owned());
    let set = |b: Bounds<Pixels>, y: Pixels, src: &str, cx: &mut App| {
        let h = f32::from(b.size.height).max(1.);
        let v = (1. - (f32::from(y) - f32::from(b.origin.y)) / h).clamp(0., 1.);
        let c = clip(src, Kind::Video, cx);
        c.set_volume(v);
        c.set_muted(false);
        cx.refresh_windows();
    };
    let track = tokens::rgba(169, 177, 200, 0.25);
    v_flex()
        .id(SharedString::from(format!("video-volume-slider:{src}")))
        .absolute()
        .bottom_full()
        .right_0()
        .w(px(28.))
        .h(px(86.))
        .py(px(10.))
        .items_center()
        .rounded(px(6.))
        .bg(tokens::popover_bg())
        .cursor_pointer()
        .on_hover(move |on, _, cx| set_volume_hover(&s1, 1, *on, cx))
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            set(b2.get(), ev.position.y, &s2, cx)
        })
        .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                set(b3.get(), ev.position.y, &s3, cx)
            }
        })
        .child(
            div()
                .relative()
                .w(px(3.))
                .h_full()
                .rounded(px(10.))
                .bg(track)
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(gpui::relative(volume))
                        .rounded(px(10.))
                        .bg(p.accent),
                )
                .child(
                    canvas(move |b, _, _| b1.set(b), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                ),
        )
        .into_any_element()
}

/// The player for a message file, or `None` when the file is no voice
/// note, song or video (the chat then draws its file card). `url` is the
/// file's address on the media server (`/original` is added for playing).
pub fn attachment(f: &v0::File, url: &str, p: &Palette, cx: &App) -> Option<AnyElement> {
    let original = format!("{url}/original");
    let voice = is_voice_message_name(&f.filename)
        && matches!(
            f.metadata,
            v0::Metadata::Audio { .. } | v0::Metadata::Video { .. } | v0::Metadata::File { .. }
        );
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
            // `SizedContent` / `fitMessageMedia`: at least 160 × 120, at
            // most 420 a side, the file's own shape (media lane)
            let (w, h) = (*width as f32, *height as f32);
            let (w, h) = if w > 0. && h > 0. {
                let scale = 1f32.max(160. / w).max(120. / h).min(420. / w).min(420. / h);
                (w * scale, h * scale)
            } else {
                (160., 120.)
            };
            Some(video_player_with(
                &original,
                w,
                h,
                Some((original.clone(), f.filename.clone())),
                p,
                cx,
            ))
        }
        _ => None,
    }
}

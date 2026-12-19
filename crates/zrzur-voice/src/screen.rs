//! Sharing your screen (or one window) in the call, as Zrzur Voice and the
//! web app's desktop picker do: at the best size and frame rate your
//! account or the server's level allows (`GET /billing/entitlements`). The
//! picture is taken by WebRTC's own capturer (Windows Graphics Capture /
//! DXGI, ScreenCaptureKit on a Mac), turned to I420, made smaller when it
//! is bigger than allowed (the voice server drops a share above the limit),
//! and coded by the graphics card when there is one (H.264).
//!
//! Ported from Zrzur Voice's `src/screen.rs` (AGPL, same project); added
//! here: windows as well as screens, the picker's previews ([`sources`]),
//! the "optimise for" choice, and a small picture of your own share for
//! your tile ([`crate::video::Videos`]).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use livekit::options::{DegradationPreference, TrackPublishOptions, VideoCodec, VideoEncoderBackend, VideoEncoding};
use livekit::prelude::*;
use livekit::webrtc::desktop_capturer::{CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions, DesktopFrame};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};

use crate::colour::Matrix;
use crate::video::{VideoSource, Videos, to_bgra};

/// How big and how smooth a share may be
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Limit {
    /// What everyone may share (the server's default without Plus or a level)
    pub const BASIC: Limit = Limit { width: 1280, height: 720, fps: 30 };

    /// From `GET /billing/entitlements`: `video_resolution: [w, h]` (0 =
    /// no limit), `video_framerate`
    pub fn from_entitlements(v: &serde_json::Value) -> Limit {
        let res = v["video_resolution"].as_array();
        let side = |i: usize, default: u64, max: u32| match res.and_then(|r| r.get(i)).and_then(|x| x.as_u64()).unwrap_or(default) {
            0 => max,
            n => (n as u32).min(max),
        };
        let (w, h) = (side(0, 1280, 3840), side(1, 720, 2160));
        let fps = v["video_framerate"].as_u64().unwrap_or(30) as u32;
        Limit { width: w.max(320), height: h.max(240), fps: fps.clamp(5, 120) }
    }

    /// The qualities offered within the limit, best first (the web's
    /// `screenShareQualities`: 720p 30 always; 1080p 30 where the size
    /// allows it, 1080p 60 from a 60 FPS limit, 1080p 120 from 120)
    pub fn offered(self) -> Vec<Limit> {
        let mut list = Vec::new();
        if self.width >= 1920 && self.height >= 1080 {
            if self.fps >= 120 {
                list.push(Limit { width: 1920, height: 1080, fps: 120 });
            }
            if self.fps >= 60 {
                list.push(Limit { width: 1920, height: 1080, fps: 60 });
            }
            list.push(Limit { width: 1920, height: 1080, fps: 30 });
        }
        list.push(Limit::BASIC);
        list
    }

    /// `capShareLimits`: a commentary room's cap (720 = 720p 30, 1080 =
    /// 1080p 60) comes last, never above it: the size stays when it fits
    /// in the cap's, else the cap's; the lower frame rate
    pub fn capped(self, cap: Option<u32>) -> Limit {
        let Some(cap) = cap else { return self };
        let (w, h, fps) = if cap == 720 { (1280, 720, 30) } else { (1920, 1080, 60) };
        let fits = self.width != 0 && self.height != 0 && self.width * self.height <= w * h;
        let (width, height) = if fits { (self.width, self.height) } else { (w, h) };
        Limit { width, height, fps: self.fps.min(fps) }
    }

    /// The web's quality name: "720p30", "1080p60"…
    pub fn name(self) -> String {
        format!("{}p{}", self.height, self.fps)
    }

    /// The bits a second: a little above the web app's, so a fast game
    /// stays sharp (screen pictures change all at once when the camera turns)
    pub fn bitrate(self) -> u64 {
        let pixels = self.width as u64 * self.height as u64;
        match (pixels, self.fps) {
            (p, f) if p <= 1280 * 720 && f <= 30 => 3_000_000,
            (p, _) if p <= 1280 * 720 => 5_000_000,
            (p, f) if p <= 1920 * 1080 && f <= 30 => 6_000_000,
            (p, f) if p <= 1920 * 1080 && f <= 60 => 10_000_000,
            (p, _) if p <= 1920 * 1080 => 14_000_000,
            // 1440p and up
            (_, f) if f <= 30 => 10_000_000,
            _ => 16_000_000,
        }
    }

    /// "1080p · 60 FPS" (the web's quality names)
    pub fn label(self) -> String {
        format!("{}p · {} FPS", self.height, self.fps)
    }
}

/// The size a frame is sent at: the screen's, made smaller (same shape,
/// even sides) until it fits the limit
pub fn fit(w: u32, h: u32, limit: Limit) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (0, 0);
    }
    let scale = (limit.width as f64 / w as f64).min(limit.height as f64 / h as f64).min(1.0);
    let even = |x: f64| ((x as u32) & !1).max(2);
    (even(w as f64 * scale), even(h as f64 * scale))
}

/// What the picture is tuned for (the picker's "Optimise for")
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Content {
    /// Text and slides: sharp, frames may drop
    Detail,
    /// Video and games: smooth, the size may drop
    #[default]
    Motion,
}

impl Content {
    /// libwebrtc's own encoders, as Chrome shares a screen: VP9 for text and
    /// slides (screen-content coding, sharp edges), VP8 for games and video
    /// (lighter, keeps 60 fps). Every client decodes both.
    pub fn codec(self) -> VideoCodec {
        match self {
            Content::Detail => VideoCodec::VP9,
            Content::Motion => VideoCodec::VP8,
        }
    }

    /// The colour matrix the picture is sent in: the one viewers read the
    /// codec with ([`Matrix::of_codec`])
    pub fn matrix(self) -> Matrix {
        Matrix::of_codec(self.codec().as_str())
    }
}

/// Screens or windows (the picker's two tabs)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Screen,
    Window,
}

impl Kind {
    fn capture(self) -> DesktopCaptureSourceType {
        match self {
            Kind::Screen => DesktopCaptureSourceType::Screen,
            Kind::Window => DesktopCaptureSourceType::Window,
        }
    }
}

/// Something that can be shared, with a small picture of it
#[derive(Clone, Debug)]
pub struct Source {
    pub kind: Kind,
    /// The capturer's id of the screen or window
    pub id: u64,
    /// The window's title (empty for a screen)
    pub title: String,
    /// A preview, BGRA, at most [`THUMB_WIDTH`] wide
    pub thumb: Option<(u32, u32, Vec<u8>)>,
}

/// (fixK) 480: the share window's previews are 440 px wide (Discord's), a
/// 320 px picture was soft there
pub const THUMB_WIDTH: u32 = 480;


fn frame_to_i420(frame: &DesktopFrame, matrix: Matrix) -> Option<I420Buffer> {
    bgra_to_i420(frame.data(), frame.stride(), frame.width().max(0) as u32, frame.height().max(0) as u32, matrix)
}

/// A captured picture (B, G, R, A in memory, as the capturer gives it) as
/// I420 in the colour matrix viewers will read it with (VP9: BT.709, VP8:
/// BT.601, see [`crate::colour`]), cut to even sizes
pub fn bgra_to_i420(data: &[u8], stride: u32, width: u32, height: u32, matrix: Matrix) -> Option<I420Buffer> {
    let (w, h) = (width & !1, height & !1);
    if w < 2 || h < 2 || data.len() < (stride as usize) * (h as usize - 1) + w as usize * 4 {
        return None;
    }
    let mut full = I420Buffer::new(w, h);
    match matrix {
        Matrix::Bt601 => {
            let (sy, su, sv) = full.strides();
            let (y, u, v) = full.data_mut();
            yuv_helper::argb_to_i420(data, stride, y, sy, u, su, v, sv, w as i32, h as i32);
        }
        Matrix::Bt709 => crate::colour::bgra_to_i420_709(data, stride as usize, w, h, &mut full),
    }
    Some(full)
}

/// Screens and windows that can be shared now, each with a preview (taken
/// once, on a thread of its own: the capturer is not `Send`). A minimised
/// window is not listed. Blocks: call it off the UI thread.
pub fn sources() -> Vec<Source> {
    let mut out = Vec::new();
    for kind in [Kind::Screen, Kind::Window] {
        let options = DesktopCapturerOptions::new(kind.capture());
        let Some(lister) = DesktopCapturer::new(options) else { continue };
        for s in lister.get_source_list() {
            let thumb = thumbnail(kind, s.id());
            if kind == Kind::Window && thumb.is_none() {
                // a window that gives no picture (minimised, cloaked) can't be shared
                continue;
            }
            out.push(Source { kind, id: s.id(), title: s.title(), thumb });
        }
    }
    out
}

/// One picture of a screen or window, made small
fn thumbnail(kind: Kind, id: u64) -> Option<(u32, u32, Vec<u8>)> {
    let Some(mut capturer) = DesktopCapturer::new(DesktopCapturerOptions::new(kind.capture())) else { return None };
    let source = capturer.get_source_list().into_iter().find(|s| s.id() == id)?;
    let got: Arc<Mutex<Option<(u32, u32, Vec<u8>)>>> = Arc::new(Mutex::new(None));
    let g = got.clone();
    capturer.start_capture(Some(source), move |result| {
        if let Ok(frame) = result
            && let Some(mut i420) = frame_to_i420(&frame, Matrix::Bt601)
            && let Ok(mut slot) = g.lock()
        {
            *slot = Some(to_bgra(&mut i420, THUMB_WIDTH, Matrix::Bt601));
        }
    });
    // the first frames of a new capture may be empty: a few tries
    for _ in 0..6 {
        capturer.capture_frame();
        if got.lock().ok().is_some_and(|g| g.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    got.lock().ok().and_then(|mut g| g.take())
}

/// A share going on: stopping it takes the picture out of the call
pub struct Share {
    stop: Arc<AtomicBool>,
    /// The capture thread is over (its last tiny frames sent)
    done: Arc<AtomicBool>,
    sid: TrackSid,
    pub limit: Limit,
    /// The size sent now (`w << 16 | h`)
    sent: Arc<AtomicU32>,
}

/// (lane perffix) The size of the last frames a share sends before it goes
const TINY: (u32, u32) = (64, 36);

impl Share {
    /// Take the screen out of the call
    pub async fn end(self, room: &Room) {
        self.stop.store(true, Ordering::Relaxed);
        // (lane perffix) WebRTC keeps the sender of an unpublished track, and
        // with it the encoder at the share's size (OpenH264's screen mode
        // holds many reference pictures: ~45 MB at 1080p, and it went on
        // repeating the last picture: CPU). The capture thread ends with a
        // few tiny black frames, so what stays behind is 64 x 36.
        for _ in 0..50 {
            if self.done.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _ = room.local_participant().unpublish_track(&self.sid).await;
    }

    /// The size sent now
    pub fn sent_size(&self) -> (u32, u32) {
        let s = self.sent.load(Ordering::Relaxed);
        (s >> 16, s & 0xffff)
    }

    /// The capture stopped by itself (the window was closed)
    pub fn ended(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The last picture sent: sent again when the screen has not changed, so
/// the share keeps its frame rate (Windows gives no new frame for a still
/// screen, and the others would see it fall to 0 fps)
type Last = Arc<Mutex<Option<VideoFrame<I420Buffer>>>>;

struct Sender {
    source: NativeVideoSource,
    limit: Limit,
    sent: Arc<AtomicU32>,
    started: Instant,
    last: Last,
    /// Your own tile's picture: every few frames, small
    preview: Option<(Arc<Videos>, String)>,
    count: u32,
    /// The colour matrix of the codec (your own tile reads it back the same way)
    matrix: Matrix,
}

impl Sender {
    /// One frame from the screen into the call
    fn send(&mut self, frame: &DesktopFrame) {
        let Some(mut full) = frame_to_i420(frame, self.matrix) else { return };
        let (w, h) = (full.width(), full.height());
        let (tw, th) = fit(w, h, self.limit);
        let mut buffer = if (tw, th) == (w, h) { full } else { full.scale(tw as i32, th as i32) };
        self.sent.store(tw << 16 | th, Ordering::Relaxed);
        // your own tile: what the others get, about 30 pictures a second
        // at the width the tile is drawn (it was 640 at 5: in the pop-out or
        // a large tile your share looked blurred and jerky, Maher 2026-12-16)
        self.count = self.count.wrapping_add(1);
        if let Some((videos, me)) = &self.preview
            && self.count % (self.limit.fps / 30).max(1) == 0
        {
            // as wide as your own tile is drawn (full size focused or full screen)
            let (pw, ph, px) = to_bgra(&mut buffer, videos.width_for(me, VideoSource::Screen), self.matrix);
            videos.put(me, VideoSource::Screen, pw, ph, px);
        }
        let frame = VideoFrame { rotation: VideoRotation::VideoRotation0, timestamp_us: self.started.elapsed().as_micros() as i64, frame_metadata: None, buffer };
        self.source.capture_frame(&frame);
        if let Ok(mut l) = self.last.lock() {
            *l = Some(frame);
        }
    }

    /// The screen did not change: the last picture again, with the time of now
    fn send_again(&self) {
        if let Ok(mut l) = self.last.lock()
            && let Some(frame) = l.as_mut()
        {
            frame.timestamp_us = self.started.elapsed().as_micros() as i64;
            self.source.capture_frame(frame);
        }
    }
}

/// Put a screen or window in the call. `preview`: where your own tile's
/// picture goes (the videos of the call and your id).
pub async fn start(room: &Room, kind: Kind, id: Option<u64>, limit: Limit, content: Content, preview: Option<(Arc<Videos>, String)>) -> anyhow::Result<Share> {
    let source = NativeVideoSource::new(VideoResolution { width: limit.width, height: limit.height }, true);
    let stop = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(AtomicU32::new(0));
    let done = Arc::new(AtomicBool::new(false));

    // the capturer lives on its own thread (it is not Send); it says at once
    // whether the screen can be taken
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    {
        let (source, stop, sent, done) = (source.clone(), stop.clone(), sent.clone(), done.clone());
        std::thread::Builder::new().name("screen-share".into()).spawn(move || {
            let mut options = DesktopCapturerOptions::new(kind.capture());
            options.set_include_cursor(true);
            let Some(mut capturer) = DesktopCapturer::new(options) else {
                let _ = ready_tx.send(Err("This computer doesn't let Zrzur see the screen.".into()));
                return;
            };
            // on a Mac the system's own picker asks which screen (and the
            // permission to record it): no source is chosen here
            let list = if cfg!(target_os = "macos") { Vec::new() } else { capturer.get_source_list() };
            // the one picked, or (nothing picked) the first; a picked window
            // that is gone never falls back to something else
            let chosen = match id {
                Some(id) => list.iter().find(|s| s.id() == id).cloned(),
                None => list.first().cloned(),
            };
            if chosen.is_none() && !cfg!(target_os = "macos") {
                let _ = ready_tx.send(Err("No screen found to share.".into()));
                return;
            }
            let sender = Arc::new(Mutex::new(Sender { source, limit, sent, started: Instant::now(), last: Arc::new(Mutex::new(None)), preview, count: 0, matrix: content.matrix() }));
            let failed = Arc::new(AtomicBool::new(false));
            let fresh = Arc::new(AtomicBool::new(false));
            let (f, fr, s) = (failed.clone(), fresh.clone(), sender.clone());
            capturer.start_capture(chosen, move |result| match result {
                Ok(frame) => {
                    if let Ok(mut s) = s.lock() {
                        s.send(&frame);
                    }
                    fr.store(true, Ordering::Relaxed);
                }
                Err(CaptureError::Temporary) => {}
                Err(e) => {
                    log::debug!("screen frame: {e:?}");
                    f.store(true, Ordering::Relaxed);
                }
            });
            let _ = ready_tx.send(Ok(()));
            // one picture per frame time; a slow frame does not pile up
            let every = Duration::from_secs_f64(1.0 / limit.fps.max(1) as f64);
            let mut next = Instant::now();
            let mut misses = 0u32;
            while !stop.load(Ordering::Relaxed) {
                fresh.store(false, Ordering::Relaxed);
                failed.store(false, Ordering::Relaxed);
                capturer.capture_frame();
                if !fresh.load(Ordering::Relaxed) {
                    if let Ok(s) = sender.lock() {
                        s.send_again();
                    }
                }
                // a shared window that closed gives only errors: the share ends
                misses = if failed.load(Ordering::Relaxed) { misses + 1 } else { 0 };
                if kind == Kind::Window && misses > limit.fps * 2 {
                    log::info!("screen share: the window is gone");
                    stop.store(true, Ordering::Relaxed);
                }
                next += every;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now;
                }
            }
            // (lane perffix) the capturer (and its frames) go now
            drop(capturer);
            if let Ok(s) = sender.lock() {
                if let Some((videos, me)) = &s.preview {
                    videos.remove(me, VideoSource::Screen);
                }
                if let Ok(mut l) = s.last.lock() {
                    *l = None;
                }
                // (lane perffix) a few tiny black frames before the track is
                // unpublished: the encoder WebRTC keeps behind shrinks to them
                // (see `Share::end`)
                for _ in 0..4 {
                    let frame = VideoFrame {
                        rotation: VideoRotation::VideoRotation0,
                        timestamp_us: s.started.elapsed().as_micros() as i64,
                        frame_metadata: None,
                        buffer: I420Buffer::new_black(TINY.0, TINY.1),
                    };
                    s.source.capture_frame(&frame);
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            done.store(true, Ordering::Relaxed);
        })?;
    }
    match tokio::task::spawn_blocking(move || ready_rx.recv_timeout(Duration::from_secs(10))).await? {
        Ok(Ok(())) => {}
        Ok(Err(why)) => anyhow::bail!(why),
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The screen didn't start in time.");
        }
    }

    let track = LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source));
    let options = TrackPublishOptions {
        source: TrackSource::Screenshare,
        // (Maher 2026-12-16: "screen share quality is awful, the colours
        // are off") "Hardware" H.264 never was: webrtc-sys 0.3.55 builds no
        // hardware encoder on Windows (NVENC is Linux only in its build.rs),
        // so every share fell back to OpenH264 in software at up to 1080p60,
        // which also mistook the frame timing ("framerate 0") and starved its
        // rate control. Now libwebrtc's own (`Content::codec`), and each
        // frame in the colour matrix viewers read that codec with
        // (`Content::matrix`, Maher 2026-12-18 "the colours are wrong").
        video_codec: content.codec(),
        video_encoder: VideoEncoderBackend::Software,
        video_encoding: Some(VideoEncoding { max_bitrate: limit.bitrate(), max_framerate: limit.fps as f64 }),
        // one layer, the chosen one, as the web (screenShare.ts
        // `publishOptions`): with smaller copies the voice server moved
        // viewers down whenever their connection dipped (Maher, 2026-12-06)
        simulcast: false,
        // motion: the size and the frame rate chosen, both (LiveKit's default
        // for a screen keeps the size by dropping frames: 60 fps fell to 0
        // and back, wrong for games); detail: sharp text first
        degradation_preference: Some(match content {
            Content::Motion => DegradationPreference::MaintainFramerateAndResolution,
            Content::Detail => DegradationPreference::MaintainResolution,
        }),
        ..Default::default()
    };
    match room.local_participant().publish_track(LocalTrack::Video(track), options).await {
        Ok(publication) => Ok(Share { stop, done, sid: publication.sid(), limit, sent }),
        Err(e) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The call doesn't allow sharing your screen here ({e}).")
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_share_is_sent_in_the_matrix_its_codec_is_read_with() {
        use crate::colour::Matrix;
        assert_eq!(Content::Detail.matrix(), Matrix::Bt709);
        assert_eq!(Content::Motion.matrix(), Matrix::Bt601);
        // a captured red pixel: BT.709 values for VP9, BT.601 for VP8
        let red: Vec<u8> = (0..4).flat_map(|_| [0, 0, 255, 255]).collect();
        let y = |m| bgra_to_i420(&red, 8, 2, 2, m).unwrap().data().0[0];
        assert_eq!(y(Matrix::Bt709), 63);
        assert_eq!(y(Matrix::Bt601), 82);
        assert!(bgra_to_i420(&red[..8], 8, 2, 2, Matrix::Bt709).is_none());
    }

    use super::*;

    /// `screenShare.test.ts` "capShareLimits"
    #[test]
    fn the_commentary_cap_comes_last() {
        let big = Limit { width: 2560, height: 1440, fps: 120 };
        assert_eq!(big.capped(None), big);
        assert_eq!(big.capped(Some(720)), Limit { width: 1280, height: 720, fps: 30 });
        assert_eq!(big.capped(Some(1080)), Limit { width: 1920, height: 1080, fps: 60 });
        assert_eq!(Limit::BASIC.capped(Some(1080)), Limit::BASIC);
    }

    #[test]
    fn a_big_screen_is_made_to_fit() {
        let l = Limit { width: 1920, height: 1080, fps: 60 };
        assert_eq!(fit(3840, 2160, l), (1920, 1080));
        assert_eq!(fit(2560, 1440, l), (1920, 1080));
        // an ultrawide keeps its shape
        assert_eq!(fit(3440, 1440, l), (1920, 802));
        assert_eq!(fit(1280, 720, l), (1280, 720));
        assert_eq!(fit(1365, 767, l), (1364, 766));
    }

    #[test]
    fn limits_from_the_account() {
        let l = Limit::from_entitlements(&serde_json::json!({"video_resolution": [1920, 1080], "video_framerate": 60}));
        assert_eq!(l, Limit { width: 1920, height: 1080, fps: 60 });
        assert_eq!(l.bitrate(), 10_000_000);
        assert_eq!(Limit::BASIC.bitrate(), 3_000_000);
        assert_eq!(Limit::from_entitlements(&serde_json::json!({})), Limit::BASIC);
        assert_eq!(l.label(), "1080p · 60 FPS");
        assert_eq!(l.offered().len(), 3);
        let unlimited = Limit::from_entitlements(&serde_json::json!({"video_resolution": [0, 0], "video_framerate": 120}));
        assert_eq!(unlimited.offered().first().map(|q| q.label()).unwrap(), "1080p · 120 FPS");
        assert_eq!(Limit::BASIC.offered(), vec![Limit::BASIC]);
    }
}

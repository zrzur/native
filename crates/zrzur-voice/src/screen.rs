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

use livekit::options::{
    DegradationPreference, TrackPublishOptions, VideoCodec, VideoEncoderBackend, VideoEncoding,
};
use livekit::prelude::*;
use livekit::webrtc::desktop_capturer::{
    CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions, DesktopFrame,
};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};

use crate::colour::Matrix;
use crate::video::{VideoSource, Videos, to_bgra};

/// Films are made at this rate: with fewer pictures each one is sharper
pub const FILM: u32 = 24;

/// How much of the usual data a share takes, in percent (`set_data`)
static DATA: AtomicU32 = AtomicU32::new(100);

/// Less for a slow upload, more for a sharper picture; for the next share
pub fn set_data(percent: u32) {
    DATA.store(percent.clamp(25, 200), Ordering::Relaxed);
}

/// How big and how smooth a share may be
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Limit {
    /// What everyone may share (the server's default without Plus or a level)
    pub const BASIC: Limit = Limit {
        width: 1280,
        height: 720,
        fps: 30,
    };

    /// From `GET /billing/entitlements`: `video_resolution: [w, h]` (0 =
    /// no limit), `video_framerate`
    pub fn from_entitlements(v: &serde_json::Value) -> Limit {
        let res = v["video_resolution"].as_array();
        let side = |i: usize, default: u64, max: u32| match res
            .and_then(|r| r.get(i))
            .and_then(|x| x.as_u64())
            .unwrap_or(default)
        {
            0 => max,
            n => (n as u32).min(max),
        };
        let (w, h) = (side(0, 1280, 3840), side(1, 720, 2160));
        let fps = v["video_framerate"].as_u64().unwrap_or(30) as u32;
        Limit {
            width: w.max(320),
            height: h.max(240),
            fps: fps.clamp(5, 120),
        }
    }

    /// The qualities offered within the limit, best first (the web's
    /// `screenShareQualities`: 720p 30 always; 1080p 30 where the size
    /// allows it, 1080p 60 from a 60 FPS limit, 1080p 120 from 120)
    pub fn offered(self) -> Vec<Limit> {
        let mut list = Vec::new();
        if self.width >= 1920 && self.height >= 1080 {
            if self.fps >= 120 {
                list.push(Limit {
                    width: 1920,
                    height: 1080,
                    fps: 120,
                });
            }
            if self.fps >= 60 {
                list.push(Limit {
                    width: 1920,
                    height: 1080,
                    fps: 60,
                });
            }
            list.push(Limit {
                width: 1920,
                height: 1080,
                fps: 30,
            });
        }
        list.push(Limit::BASIC);
        list
    }

    /// (0058 B6) Every size and frame rate the account allows, chosen apart
    /// (as Discord's Resolution and Frame rate rows): 4K, 1440p and 1080p
    /// when allowed and 720p, each at 15 / 24 / 30 / 60 / 120 FPS up to the
    /// allowed rate; best first. `offered` stays the short list of the settings page.
    pub fn combos(self) -> Vec<Limit> {
        let mut sizes = vec![];
        for (width, height) in [(3840, 2160), (2560, 1440)] {
            if self.width >= width && self.height >= height {
                sizes.push((width, height));
            }
        }
        if self.width >= 1920 && self.height >= 1080 {
            sizes.push((1920, 1080));
        }
        sizes.push((1280, 720));
        let mut list = vec![];
        for (width, height) in sizes {
            for fps in [120, 60, 30, FILM, 15] {
                // 4K at 120 is more than the video format and any viewer takes
                if fps <= self.fps && (fps <= 60 || height <= 1440) {
                    list.push(Limit { width, height, fps });
                }
            }
        }
        list
    }

    /// `capShareLimits`: a commentary room's cap (720 = 720p 30, 1080 =
    /// 1080p 60) comes last, never above it: the size stays when it fits
    /// in the cap's, else the cap's; the lower frame rate
    pub fn capped(self, cap: Option<u32>) -> Limit {
        let Some(cap) = cap else { return self };
        let (w, h, fps) = if cap == 720 {
            (1280, 720, 30)
        } else {
            (1920, 1080, 60)
        };
        let fits = self.width != 0 && self.height != 0 && self.width * self.height <= w * h;
        let (width, height) = if fits {
            (self.width, self.height)
        } else {
            (w, h)
        };
        Limit {
            width,
            height,
            fps: self.fps.min(fps),
        }
    }

    /// What a processor may be asked to compress beside a game, by its
    /// threads: without a hardware encoder 1080p60 takes about 1.4 cores,
    /// which a small computer does not have to give. Never above `self`.
    pub fn for_processor(self, threads: usize) -> Limit {
        let (w, h, fps) = match threads {
            0..=2 => (1280, 720, 15),
            3..=4 => (1280, 720, 30),
            5..=8 => (1920, 1080, 30),
            _ => (1920, 1080, 60),
        };
        let fits = self.width * self.height <= w * h;
        let (width, height) = if fits {
            (self.width, self.height)
        } else {
            (w, h)
        };
        Limit {
            width,
            height,
            fps: self.fps.min(fps),
        }
    }

    /// Text and slides are always compressed by the processor (VP9): above
    /// 1080p fewer pictures a second, and a small computer stays at 1080p.
    pub fn for_text(self, threads: usize) -> Limit {
        if self.width * self.height <= 1920 * 1080 {
            return self;
        }
        match threads {
            0..=4 => Limit {
                width: 1920,
                height: 1080,
                fps: self.fps.min(30),
            },
            5..=8 => Limit {
                fps: self.fps.min(15),
                ..self
            },
            _ => Limit {
                fps: self.fps.min(30),
                ..self
            },
        }
    }

    /// The web's quality name: "720p30", "1080p60"…
    pub fn name(self) -> String {
        format!("{}p{}", self.height, self.fps)
    }

    /// The bits a second: a little above the web app's, so a fast game
    /// stays sharp (screen pictures change all at once when the camera turns)
    pub fn bitrate(self) -> u64 {
        self.usual_bitrate() * u64::from(DATA.load(Ordering::Relaxed)) / 100
    }

    fn usual_bitrate(self) -> u64 {
        let pixels = self.width as u64 * self.height as u64;
        match (pixels, self.fps) {
            (p, f) if p <= 1280 * 720 && f <= 30 => 3_000_000,
            (p, _) if p <= 1280 * 720 => 5_000_000,
            (p, f) if p <= 1920 * 1080 && f <= 30 => 6_000_000,
            (p, f) if p <= 1920 * 1080 && f <= 60 => 10_000_000,
            (p, _) if p <= 1920 * 1080 => 14_000_000,
            (p, f) if p <= 2560 * 1440 && f <= 30 => 10_000_000,
            (p, _) if p <= 2560 * 1440 => 16_000_000,
            // 4K
            (_, f) if f <= 30 => 18_000_000,
            _ => 28_000_000,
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
    let scale = (limit.width as f64 / w as f64)
        .min(limit.height as f64 / h as f64)
        .min(1.0);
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    bgra_to_i420(
        frame.data(),
        frame.stride(),
        frame.width().max(0) as u32,
        frame.height().max(0) as u32,
        matrix,
    )
}

/// A captured picture (B, G, R, A in memory, as the capturer gives it) as
/// I420 in the colour matrix viewers will read it with (VP9: BT.709, VP8:
/// BT.601, see [`crate::colour`]), cut to even sizes
pub fn bgra_to_i420(
    data: &[u8],
    stride: u32,
    width: u32,
    height: u32,
    matrix: Matrix,
) -> Option<I420Buffer> {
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

/// The capturer for screens or windows. On a Mac without the system's own
/// picker: ours chose already, and with it the choice was asked twice.
fn options(kind: Kind) -> DesktopCapturerOptions {
    #[allow(unused_mut)]
    let mut options = DesktopCapturerOptions::new(kind.capture());
    #[cfg(target_os = "macos")]
    options.set_sck_system_picker(false);
    options
}

/// May Zrzur see the screen? A Mac asks the person once (`ask`), and gives
/// it to the app after its next start; everywhere else yes.
pub fn allowed(ask: bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGPreflightScreenCaptureAccess() -> bool;
            fn CGRequestScreenCaptureAccess() -> bool;
        }
        // SAFETY: both take nothing and only answer
        unsafe { CGPreflightScreenCaptureAccess() || (ask && CGRequestScreenCaptureAccess()) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ask;
        true
    }
}

/// Screens and windows that can be shared now, each with a preview. Blocks
/// for as long as the slowest preview: the picker uses [`list`] and
/// [`thumbnails`] instead, to show the list at once.
pub fn sources() -> Vec<Source> {
    let mut out = list();
    let keys: Vec<(Kind, u64)> = out.iter().map(|s| (s.kind, s.id)).collect();
    let got = Mutex::new(Vec::new());
    thumbnails(&keys, |kind, id, thumb| {
        if let Ok(mut g) = got.lock() {
            g.push((kind, id, thumb));
        }
    });
    let got = got.into_inner().unwrap_or_default();
    out.retain_mut(|s| {
        match got
            .iter()
            .position(|(k, id, _)| *k == s.kind && *id == s.id)
        {
            Some(i) => {
                s.thumb = got[i].2.clone();
                // a window that gives no picture (cloaked, closing) can't be shared
                s.kind == Kind::Screen || s.thumb.is_some()
            }
            None => s.kind == Kind::Screen,
        }
    });
    out
}

/// (fixW) Screens and windows that can be shared now, without pictures:
/// only the system's list (milliseconds once [`warm`]), so the picker shows
/// them at once and the previews come after ([`thumbnails`]). A minimised
/// window is left out (it gives no picture). Blocks briefly: call it off the
/// UI thread.
pub fn list() -> Vec<Source> {
    // without the Mac's permission its windows have no names and no picture
    if !allowed(false) {
        return Vec::new();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if worker().send(Ask::List(tx)).is_err() {
        return Vec::new();
    }
    rx.recv().unwrap_or_default()
}

/// (fixW) Make the capturers that list the screens and windows now, off the
/// UI thread, so the picker's first list does not wait for them: making the
/// screen capturer takes 250-330 ms (the graphics card's duplication set up),
/// listing with it 1 ms. The app calls this while you are in a call.
pub fn warm() {
    let _ = worker().send(Ask::Warm);
}

/// What the sources thread is asked
enum Ask {
    Warm,
    List(std::sync::mpsc::Sender<Vec<Source>>),
    /// A preview of a screen, from its capture kept running between asks
    Screen(u64, std::sync::mpsc::Sender<Option<(u32, u32, Vec<u8>)>>),
}

/// (fixW) The thread that keeps the listers (the capturer is not `Send`) and
/// one capture per screen for the previews: making a screen capturer costs
/// 250-330 ms, so it is made once and kept, not made for every preview
/// every 3 s. The screens' captures stop after 30 s without an ask, the
/// listers after a minute.
fn worker() -> std::sync::mpsc::Sender<Ask> {
    static WORKER: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<Ask>>> =
        std::sync::OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Ask>();
            let _ = std::thread::Builder::new()
                .name("share-lister".into())
                .spawn(move || serve(rx));
            Mutex::new(tx)
        })
        .lock()
        .map(|t| t.clone())
        .unwrap_or_else(|e| e.into_inner().clone())
}

type Slot = Arc<Mutex<Option<(u32, u32, Vec<u8>)>>>;

fn serve(rx: std::sync::mpsc::Receiver<Ask>) {
    let mut listers: Option<(Option<DesktopCapturer>, Option<DesktopCapturer>)> = None;
    let mut screens: std::collections::HashMap<u64, (DesktopCapturer, Slot)> =
        std::collections::HashMap::new();
    let mut last_ask = Instant::now();
    loop {
        let ask = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(ask) => ask,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                screens.clear();
                // (27.0.1) a minute, not ten: each lister holds a graphics device
                if last_ask.elapsed() > Duration::from_secs(60) {
                    listers = None;
                }
                continue;
            }
            Err(_) => return,
        };
        last_ask = Instant::now();
        let (screen_lister, window_lister) = listers.get_or_insert_with(|| {
            let began = Instant::now();
            let made = (
                DesktopCapturer::new(options(Kind::Screen)),
                DesktopCapturer::new(options(Kind::Window)),
            );
            log::info!(
                "share sources: listers made in {} ms",
                began.elapsed().as_millis()
            );
            made
        });
        match ask {
            Ask::Warm => {}
            Ask::List(reply) => {
                let mut out = Vec::new();
                for (kind, lister) in [
                    (Kind::Screen, &*screen_lister),
                    (Kind::Window, &*window_lister),
                ] {
                    let Some(lister) = lister else { continue };
                    for s in lister.get_source_list() {
                        if kind == Kind::Window && minimised(s.id()) {
                            continue;
                        }
                        out.push(Source {
                            kind,
                            id: s.id(),
                            title: s.title(),
                            thumb: None,
                        });
                    }
                }
                screens.retain(|id, _| out.iter().any(|s| s.kind == Kind::Screen && s.id == *id));
                let _ = reply.send(out);
            }
            Ask::Screen(id, reply) => {
                if !screens.contains_key(&id) {
                    let Some(source) = screen_lister
                        .as_ref()
                        .and_then(|l| l.get_source_list().into_iter().find(|s| s.id() == id))
                    else {
                        let _ = reply.send(None);
                        continue;
                    };
                    let Some(mut capturer) = DesktopCapturer::new(options(Kind::Screen)) else {
                        let _ = reply.send(None);
                        continue;
                    };
                    let slot: Slot = Arc::new(Mutex::new(None));
                    capturer.start_capture(Some(source), picture_into(slot.clone()));
                    screens.insert(id, (capturer, slot));
                }
                let Some((capturer, slot)) = screens.get_mut(&id) else {
                    continue;
                };
                // a fresh frame when one comes; the last one when the screen
                // gives none (nothing on it moved)
                let last = slot.lock().ok().and_then(|mut g| g.take());
                let got = first_frame(capturer, slot).or(last);
                if let (Some(g), Ok(mut s)) = (&got, slot.lock()) {
                    *s = Some(g.clone());
                }
                let _ = reply.send(got);
            }
        }
    }
}

/// The capture callback that keeps the newest frame, made small
fn picture_into(slot: Slot) -> impl FnMut(Result<DesktopFrame, CaptureError>) + Send + 'static {
    move |result| {
        if let Ok(frame) = result
            && let Some(mut i420) = frame_to_i420(&frame, Matrix::Bt601)
            && let Ok(mut s) = slot.lock()
        {
            *s = Some(to_bgra(&mut i420, THUMB_WIDTH, Matrix::Bt601));
        }
    }
}

/// (fixW) Ask for frames until one comes: often (every 10 ms) rather than
/// 6 times 30 ms apart, so a quick source is not held up, a slow one has up
/// to 400 ms
fn first_frame(capturer: &mut DesktopCapturer, slot: &Slot) -> Option<(u32, u32, Vec<u8>)> {
    let began = Instant::now();
    loop {
        capturer.capture_frame();
        if slot.lock().ok().is_some_and(|g| g.is_some())
            || began.elapsed() > Duration::from_millis(400)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    slot.lock().ok().and_then(|mut g| g.take())
}

#[cfg(windows)]
fn minimised(id: u64) -> bool {
    // the window capturer's id is the window's handle
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::IsIconic(windows::Win32::Foundation::HWND(
            id as usize as *mut _,
        ))
        .as_bool()
    }
}

#[cfg(not(windows))]
fn minimised(_: u64) -> bool {
    false
}

/// (fixW) How many previews are taken at once: each is its own capture
/// session (Windows Graphics Capture), most of their time is waiting for the
/// first frame, so several side by side cost little more than one
const THUMB_THREADS: usize = 8;

/// (fixW) A preview of each of `items`, several at a time on threads of
/// their own (the capturer is not `Send`); `each` gets every one as soon as
/// it is taken (`None`: the source gave no picture). Screens come from their
/// kept capture on the sources thread. Blocks until all are done.
pub fn thumbnails(
    items: &[(Kind, u64)],
    each: impl Fn(Kind, u64, Option<(u32, u32, Vec<u8>)>) + Sync,
) {
    let screens: Vec<u64> = items
        .iter()
        .filter(|(k, _)| *k == Kind::Screen)
        .map(|(_, id)| *id)
        .collect();
    let windows: Vec<u64> = items
        .iter()
        .filter(|(k, _)| *k == Kind::Window)
        .map(|(_, id)| *id)
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (screens, windows, next, each) = (&screens, &windows, &next, &each);
    std::thread::scope(|scope| {
        if !screens.is_empty() {
            scope.spawn(move || {
                for &id in screens {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let got = if worker().send(Ask::Screen(id, tx)).is_ok() {
                        rx.recv().ok().flatten()
                    } else {
                        None
                    };
                    each(Kind::Screen, id, got);
                }
            });
        }
        for _ in 0..THUMB_THREADS.min(windows.len()) {
            scope.spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&id) = windows.get(i) else { break };
                    each(Kind::Window, id, thumbnail(Kind::Window, id));
                }
            });
        }
    });
}

/// One picture of a screen or window, made small
pub fn thumbnail(kind: Kind, id: u64) -> Option<(u32, u32, Vec<u8>)> {
    let Some(mut capturer) = DesktopCapturer::new(options(kind)) else {
        return None;
    };
    let source = capturer
        .get_source_list()
        .into_iter()
        .find(|s| s.id() == id)?;
    let slot: Slot = Arc::new(Mutex::new(None));
    capturer.start_capture(Some(source), picture_into(slot.clone()));
    first_frame(&mut capturer, &slot)
}

/// What someone else's picture taker says
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Got {
    New,
    /// nothing changed since the last one
    Same,
    /// this time not; too often in a row ends the share
    Failed,
    /// what was shown is over
    Gone,
}

/// Gives the newest picture (B, G, R, A; bytes in a row; width; height)
pub type Pictures = Box<dyn FnMut(&mut dyn FnMut(&[u8], u32, u32, u32)) -> Got + Send>;

/// Where a share's pictures come from
pub enum What {
    Screen(Kind, Option<u64>),
    /// An activity's page, taken by the app; its track carries [`ACTIVITY`]
    Activity(Pictures),
}

/// The name of the track of a streamed activity: the others see by it that
/// it is no screen
pub const ACTIVITY: &str = "activity";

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
    /// nothing goes out before the encryption is known to be there
    open: Arc<AtomicBool>,
    limit: Limit,
    sent: Arc<AtomicU32>,
    started: Instant,
    last: Last,
    /// Your own tile's picture: every few frames, small
    preview: Option<(Arc<Videos>, String)>,
    count: u32,
    /// The preview is the small still of a tile not on screen
    preview_small: bool,
    /// The colour matrix of the codec (your own tile reads it back the same way)
    matrix: Matrix,
    /// The graphics card compresses the share; without it `source` does
    #[cfg(windows)]
    gpu: Option<crate::gpu_share::GpuShare>,
}

impl Sender {
    /// One picture to whoever compresses it
    fn give(&self, frame: &VideoFrame<I420Buffer>) {
        #[cfg(windows)]
        if let Some(gpu) = &self.gpu {
            gpu.push(&frame.buffer, frame.timestamp_us);
            return;
        }
        self.source.capture_frame(frame);
    }

    /// One frame from the screen into the call
    fn send(&mut self, mut full: I420Buffer) {
        let (w, h) = (full.width(), full.height());
        let (tw, th) = fit(w, h, self.limit);
        let mut buffer = if (tw, th) == (w, h) {
            full
        } else {
            full.scale(tw as i32, th as i32)
        };
        self.sent.store(tw << 16 | th, Ordering::Relaxed);
        // your own tile: what the others get, about 30 pictures a second
        // at the width the tile is drawn (it was 640 at 5: in the pop-out or
        // a large tile your share looked blurred and jerky, Maher 2026-12-16)
        self.count = self.count.wrapping_add(1);
        // not drawn (your tile scrolled away or the call on another page): a
        // small still every 2 s instead of a full-size picture 30 times a
        // second (27.0.0 made it at 1920 px whether or not it was seen)
        let hidden = self
            .preview
            .as_ref()
            .is_some_and(|(videos, me)| videos.is_drawn(me, VideoSource::Screen) == Some(false));
        let every = if hidden {
            (self.limit.fps * 2).max(1)
        } else {
            (self.limit.fps / 30).max(1)
        };
        if let Some((videos, me)) = &self.preview
            && self.count % every == 0
        {
            // as wide as your own tile is drawn (full size focused or full screen)
            let width = if hidden {
                crate::video::HIDDEN_WIDTH
            } else {
                videos.width_for(me, VideoSource::Screen)
            };
            let (pw, ph, px) = to_bgra(&mut buffer, width, self.matrix);
            videos.put(me, VideoSource::Screen, pw, ph, px);
            self.preview_small = hidden;
        }
        let frame = VideoFrame {
            rotation: VideoRotation::VideoRotation0,
            timestamp_us: self.started.elapsed().as_micros() as i64,
            frame_metadata: None,
            buffer,
        };
        if self.open.load(Ordering::Acquire) {
            self.give(&frame);
        }
        if let Ok(mut l) = self.last.lock() {
            *l = Some(frame);
        }
    }

    /// The screen did not change: the last picture again, with the time of now
    fn send_again(&mut self) {
        if let Ok(mut l) = self.last.lock()
            && let Some(frame) = l.as_mut()
        {
            frame.timestamp_us = self.started.elapsed().as_micros() as i64;
            if self.open.load(Ordering::Acquire) {
                self.give(frame);
            }
            // your tile is on screen again and the picture shared stands
            // still: made once at its size (it stayed the blurred still)
            if self.preview_small
                && let Some((videos, me)) = &self.preview
                && videos.is_drawn(me, VideoSource::Screen) != Some(false)
            {
                let width = videos.width_for(me, VideoSource::Screen);
                let (pw, ph, px) = to_bgra(&mut frame.buffer, width, self.matrix);
                videos.put(me, VideoSource::Screen, pw, ph, px);
                self.preview_small = false;
            }
        }
    }
}

/// The system's capturer for a screen or a window
fn of_screen(
    kind: Kind,
    id: Option<u64>,
    sender: Arc<Mutex<Sender>>,
) -> Result<Box<dyn FnMut() -> Got>, String> {
    let mut options = options(kind);
    options.set_include_cursor(true);
    let mut capturer =
        DesktopCapturer::new(options).ok_or("This computer doesn't let Zrzur see the screen.")?;
    let list = capturer.get_source_list();
    // the one picked, or (nothing picked) the first; a picked window
    // that is gone never falls back to something else
    let chosen = match id {
        Some(id) => list.iter().find(|s| s.id() == id).cloned(),
        None => list.first().cloned(),
    };
    if chosen.is_none() {
        return Err("No screen found to share.".into());
    }
    let failed = Arc::new(AtomicBool::new(false));
    let fresh = Arc::new(AtomicBool::new(false));
    let (f, fr) = (failed.clone(), fresh.clone());
    capturer.start_capture(chosen, move |result| match result {
        Ok(frame) => {
            if let Ok(mut s) = sender.lock()
                && let Some(full) = frame_to_i420(&frame, s.matrix)
            {
                s.send(full);
            }
            fr.store(true, Ordering::Relaxed);
        }
        Err(CaptureError::Temporary) => {}
        Err(e) => {
            log::debug!("screen frame: {e:?}");
            f.store(true, Ordering::Relaxed);
        }
    });
    Ok(Box::new(move || {
        fresh.store(false, Ordering::Relaxed);
        failed.store(false, Ordering::Relaxed);
        capturer.capture_frame();
        match () {
            _ if fresh.load(Ordering::Relaxed) => Got::New,
            _ if failed.load(Ordering::Relaxed) => Got::Failed,
            _ => Got::Same,
        }
    }))
}

/// Put a screen or window in the call. `preview`: where your own tile's
/// picture goes (the videos of the call and your id).
pub async fn start(
    room: &Room,
    from: What,
    limit: Limit,
    content: Content,
    preview: Option<(Arc<Videos>, String)>,
) -> anyhow::Result<Share> {
    let stop = Arc::new(AtomicBool::new(false));
    // games and video on the graphics card: at 1080p60 VP8 took 1.4 cores from
    // the game, the card's own encoder 0.13 (RTX 3060, 2026-12-30). Text and
    // slides stay VP9, which is much sharper for them.
    #[cfg(windows)]
    let gpu = {
        let stop = stop.clone();
        match content {
            Content::Motion => {
                tokio::task::spawn_blocking(move || crate::gpu_share::GpuShare::start(limit, stop))
                    .await?
            }
            Content::Detail => None,
        }
    };
    #[cfg(windows)]
    let ready = gpu.as_ref().map(|g| g.source.clone());
    #[cfg(not(windows))]
    let ready: Option<NativeVideoSource> = None;
    let on_gpu = ready.is_some();
    // no hardware encoder: only as much as this processor has to give
    let limit = if on_gpu {
        limit
    } else {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let fits = if content == Content::Detail {
            limit.for_text(threads)
        } else {
            limit.for_processor(threads)
        };
        if fits != limit {
            log::info!(
                "screen share: {} instead of {}, for this processor",
                fits.name(),
                limit.name()
            );
        }
        fits
    };
    let source = ready.unwrap_or_else(|| {
        NativeVideoSource::new(
            VideoResolution {
                width: limit.width,
                height: limit.height,
            },
            true,
        )
    });
    let (codec, encoder) = if on_gpu {
        (VideoCodec::H264, VideoEncoderBackend::PreEncoded)
    } else {
        (content.codec(), VideoEncoderBackend::Software)
    };
    let matrix = Matrix::of_codec(codec.as_str());
    let sent = Arc::new(AtomicU32::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let open = Arc::new(AtomicBool::new(false));
    let name = if matches!(from, What::Activity(_)) {
        ACTIVITY
    } else {
        "screen"
    };

    // the capturer lives on its own thread (it is not Send); it says at once
    // whether the screen can be taken
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    {
        let (source, stop, sent, done, open) = (
            source.clone(),
            stop.clone(),
            sent.clone(),
            done.clone(),
            open.clone(),
        );
        std::thread::Builder::new()
            .name("screen-share".into())
            .spawn(move || {
                let sender = Arc::new(Mutex::new(Sender {
                    source,
                    open,
                    limit,
                    sent,
                    started: Instant::now(),
                    last: Arc::new(Mutex::new(None)),
                    preview,
                    count: 0,
                    preview_small: false,
                    matrix,
                    #[cfg(windows)]
                    gpu,
                }));
                // a shared window that closed gives only errors; a screen's pass
                let ends = !matches!(from, What::Screen(Kind::Screen, _));
                let mut take: Box<dyn FnMut() -> Got> = match from {
                    What::Screen(kind, id) => match of_screen(kind, id, sender.clone()) {
                        Ok(take) => take,
                        Err(why) => {
                            let _ = ready_tx.send(Err(why));
                            return;
                        }
                    },
                    What::Activity(mut pictures) => {
                        let sender = sender.clone();
                        Box::new(move || {
                            pictures(&mut |data, stride, w, h| {
                                if let Ok(mut s) = sender.lock()
                                    && let Some(full) = bgra_to_i420(data, stride, w, h, s.matrix)
                                {
                                    s.send(full);
                                }
                            })
                        })
                    }
                };
                let _ = ready_tx.send(Ok(()));
                // one picture per frame time; a slow frame does not pile up
                let every = Duration::from_secs_f64(1.0 / limit.fps.max(1) as f64);
                let mut next = Instant::now();
                let mut misses = 0u32;
                while !stop.load(Ordering::Relaxed) {
                    let got = take();
                    if got == Got::Gone {
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    if got != Got::New {
                        if let Ok(mut s) = sender.lock() {
                            s.send_again();
                        }
                    }
                    // a shared window that closed gives only errors: the share ends
                    misses = if got == Got::Failed { misses + 1 } else { 0 };
                    if ends && misses > limit.fps * 2 {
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
                drop(take);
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
                    // (the card's encoder goes with its share, nothing stays behind)
                    for _ in 0..if on_gpu { 0 } else { 4 } {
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
    match tokio::task::spawn_blocking(move || ready_rx.recv_timeout(Duration::from_secs(10)))
        .await?
    {
        Ok(Ok(())) => {}
        Ok(Err(why)) => anyhow::bail!(why),
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The screen didn't start in time.");
        }
    }

    let track = LocalVideoTrack::create_video_track(name, RtcVideoSource::Native(source));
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
        // On Windows the card's encoder is ours (`gpu_share`), for games.
        video_codec: codec,
        video_encoder: encoder,
        video_encoding: Some(VideoEncoding {
            max_bitrate: limit.bitrate(),
            max_framerate: limit.fps as f64,
        }),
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
    match room
        .local_participant()
        .publish_track(LocalTrack::Video(track), options)
        .await
    {
        // never in the clear in an encrypted call
        Ok(publication)
            if room.e2ee_manager().enabled()
                && publication.encryption_type() == livekit::e2ee::EncryptionType::None =>
        {
            stop.store(true, Ordering::Relaxed);
            let _ = room
                .local_participant()
                .unpublish_track(&publication.sid())
                .await;
            anyhow::bail!("This share could not be encrypted")
        }
        Ok(publication) => {
            open.store(true, Ordering::Release);
            Ok(Share {
                stop,
                done,
                sid: publication.sid(),
                limit,
                sent,
            })
        }
        Err(e) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The call doesn't allow sharing your screen here ({e}).")
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_small_processor_is_asked_for_less() {
        use super::Limit;
        let hd = Limit {
            width: 1920,
            height: 1080,
            fps: 120,
        };
        assert_eq!(
            hd.for_processor(2),
            Limit {
                width: 1280,
                height: 720,
                fps: 15
            }
        );
        assert_eq!(
            hd.for_processor(4),
            Limit {
                width: 1280,
                height: 720,
                fps: 30
            }
        );
        assert_eq!(
            hd.for_processor(8),
            Limit {
                width: 1920,
                height: 1080,
                fps: 30
            }
        );
        assert_eq!(
            hd.for_processor(16),
            Limit {
                width: 1920,
                height: 1080,
                fps: 60
            }
        );
        let four_k = Limit {
            width: 3840,
            height: 2160,
            fps: 60,
        };
        assert_eq!(
            four_k.for_processor(16),
            Limit {
                width: 1920,
                height: 1080,
                fps: 60
            }
        );
        assert_eq!(
            four_k.for_text(4),
            Limit {
                width: 1920,
                height: 1080,
                fps: 30
            }
        );
        assert_eq!(four_k.for_text(16), Limit { fps: 30, ..four_k });
        assert_eq!(hd.for_text(2), hd);
        // never more than was chosen
        assert_eq!(Limit::BASIC.for_processor(16), Limit::BASIC);
    }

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
        let big = Limit {
            width: 2560,
            height: 1440,
            fps: 120,
        };
        assert_eq!(big.capped(None), big);
        assert_eq!(
            big.capped(Some(720)),
            Limit {
                width: 1280,
                height: 720,
                fps: 30
            }
        );
        assert_eq!(
            big.capped(Some(1080)),
            Limit {
                width: 1920,
                height: 1080,
                fps: 60
            }
        );
        assert_eq!(Limit::BASIC.capped(Some(1080)), Limit::BASIC);
    }

    #[test]
    fn large_shares_are_offered_only_where_allowed() {
        let of = |w, h, fps| {
            Limit {
                width: w,
                height: h,
                fps,
            }
            .combos()
            .into_iter()
            .map(Limit::name)
            .collect::<Vec<_>>()
        };
        assert_eq!(of(2560, 1440, 30)[..2], ["1440p30", "1440p24"]);
        // 4K stops at 60 pictures a second, the others go on
        assert_eq!(of(3840, 2160, 120)[0], "2160p60");
        assert!(of(3840, 2160, 120).contains(&"1440p120".to_owned()));
        assert!(!of(1920, 1080, 120).iter().any(|n| n.starts_with("1440p")));
        assert!(of(1280, 720, 15) == ["720p15"]);
    }

    #[test]
    fn a_big_screen_is_made_to_fit() {
        let l = Limit {
            width: 1920,
            height: 1080,
            fps: 60,
        };
        assert_eq!(fit(3840, 2160, l), (1920, 1080));
        assert_eq!(fit(2560, 1440, l), (1920, 1080));
        // an ultrawide keeps its shape
        assert_eq!(fit(3440, 1440, l), (1920, 802));
        assert_eq!(fit(1280, 720, l), (1280, 720));
        assert_eq!(fit(1365, 767, l), (1364, 766));
    }

    #[test]
    fn limits_from_the_account() {
        let l = Limit::from_entitlements(
            &serde_json::json!({"video_resolution": [1920, 1080], "video_framerate": 60}),
        );
        assert_eq!(
            l,
            Limit {
                width: 1920,
                height: 1080,
                fps: 60
            }
        );
        assert_eq!(l.bitrate(), 10_000_000);
        assert_eq!(Limit::BASIC.bitrate(), 3_000_000);
        assert_eq!(
            Limit::from_entitlements(&serde_json::json!({})),
            Limit::BASIC
        );
        assert_eq!(l.label(), "1080p · 60 FPS");
        assert_eq!(l.offered().len(), 3);
        let unlimited = Limit::from_entitlements(
            &serde_json::json!({"video_resolution": [0, 0], "video_framerate": 120}),
        );
        assert_eq!(
            unlimited.offered().first().map(|q| q.label()).unwrap(),
            "1080p · 120 FPS"
        );
        assert_eq!(Limit::BASIC.offered(), vec![Limit::BASIC]);
        // chosen apart: 720p 30 and 15 for everyone, 1080p and 60 with the account's limit
        let names = |l: Limit| l.combos().into_iter().map(Limit::name).collect::<Vec<_>>();
        assert_eq!(names(Limit::BASIC), ["720p30", "720p24", "720p15"]);
        assert_eq!(
            names(l),
            [
                "1080p60", "1080p30", "1080p24", "1080p15", "720p60", "720p30", "720p24", "720p15"
            ]
        );
        assert_eq!(
            unlimited.combos().first().copied(),
            Some(Limit {
                width: 3840,
                height: 2160,
                fps: 60
            })
        );
    }
}

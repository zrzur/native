//! Cameras and shared screens in a call, as pictures an app can draw: the
//! latest frame of each video, turned to BGRA (what GPUI's images take),
//! made smaller when it is bigger than a tile can show, and at most
//! [`MAX_FPS`] a second. Only the last frame of each video is kept.
//!
//! Videos are received only while the app asks for them
//! (`Call::set_video`): the call view open. Outside it nothing is
//! downloaded, as the web app's tiles subscribe only while shown.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use livekit::prelude::*;
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer};
use livekit::webrtc::video_stream::native::NativeVideoStream;
use parking_lot::Mutex;

use crate::colour::Matrix;

/// Which picture of a person
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VideoSource {
    Camera,
    Screen,
}

impl VideoSource {
    pub fn of(source: TrackSource) -> Option<Self> {
        match source {
            TrackSource::Camera => Some(VideoSource::Camera),
            TrackSource::Screenshare => Some(VideoSource::Screen),
            _ => None,
        }
    }
}

/// The widest picture kept (a 4K screen is drawn at this size at most:
/// a tile is never wider, and it keeps memory low)
pub const MAX_WIDTH: u32 = 1920;
/// The most pictures a second turned for the screen: a camera 30, a shared
/// screen up to 60 (a "1080p 60" share was shown at 30)
pub const MAX_FPS: u32 = 30;
/// How often a video no view draws is renewed, and how wide it is kept
pub const HIDDEN_EVERY: Duration = Duration::from_secs(2);
pub const HIDDEN_WIDTH: u32 = 256;
pub const MAX_SCREEN_FPS: u32 = 60;

/// One picture, BGRA, `width * height * 4` bytes
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Grows with each new picture of any video (to see a change)
    pub serial: u64,
}

/// The latest picture of every video in the call
#[derive(Default)]
pub struct Videos {
    frames: Mutex<HashMap<(String, VideoSource), Picture>>,
    serial: AtomicU64,
    /// How wide each video is drawn now, in device px ([`Videos::set_drawn`])
    drawn: Mutex<HashMap<(String, VideoSource), u32>>,
    /// The call is not on screen at all ([`Videos::set_nothing_drawn`])
    nothing_drawn: std::sync::atomic::AtomicBool,
}

/// The width a picture is made for a view `drawn` device px wide: a step
/// of 128 at or above it, so the GPU only ever shrinks it a little. (Maher,
/// 2026-12-16: a 1920 px share squeezed into a 500 px tile by the GPU, which
/// has no smoothing for that, broke text into jagged blocks; libyuv's box
/// filter shrinks it cleanly.)
pub fn width_for(drawn: Option<u32>) -> u32 {
    match drawn {
        None => MAX_WIDTH,
        Some(w) => (w.div_ceil(128) * 128).clamp(256, MAX_WIDTH),
    }
}

impl Videos {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The views on screen and their width in device px (the biggest of
    /// each video). A video not listed is made at full size.
    pub fn set_drawn(&self, drawn: HashMap<(String, VideoSource), u32>) {
        *self.drawn.lock() = drawn;
        self.nothing_drawn.store(false, Ordering::Relaxed);
    }

    /// The call is not on screen (another page, minimised): no video is drawn
    pub fn set_nothing_drawn(&self) {
        self.nothing_drawn.store(true, Ordering::Relaxed);
    }

    /// Whether `id`'s video is drawn now: `None` while no view has said
    /// what it draws (then everything counts as drawn).
    pub fn is_drawn(&self, id: &str, source: VideoSource) -> Option<bool> {
        if self.nothing_drawn.load(Ordering::Relaxed) {
            return Some(false);
        }
        let drawn = self.drawn.lock();
        if drawn.is_empty() {
            return None;
        }
        Some(drawn.contains_key(&(id.to_owned(), source)))
    }

    /// The width to make `id`'s video at now ([`width_for`])
    pub fn width_for(&self, id: &str, source: VideoSource) -> u32 {
        width_for(self.drawn.lock().get(&(id.to_owned(), source)).copied())
    }

    pub fn get(&self, id: &str, source: VideoSource) -> Option<Picture> {
        self.frames.lock().get(&(id.to_owned(), source)).cloned()
    }

    /// The pictures newer than `since`, taken out (their bytes move to the
    /// caller: one copy of a picture in memory), and every video there now
    pub fn take_new(
        &self,
        since: u64,
    ) -> (
        Vec<((String, VideoSource), Picture)>,
        Vec<(String, VideoSource)>,
    ) {
        let mut frames = self.frames.lock();
        let present = frames.keys().cloned().collect();
        let new = frames
            .iter_mut()
            .filter(|(_, p)| p.serial > since && !p.bgra.is_empty())
            .map(|(k, p)| {
                (
                    k.clone(),
                    Picture {
                        width: p.width,
                        height: p.height,
                        bgra: std::mem::take(&mut p.bgra),
                        serial: p.serial,
                    },
                )
            })
            .collect();
        (new, present)
    }

    /// Changes with every new picture: nothing new while it stays the same
    pub fn serial(&self) -> u64 {
        self.serial.load(Ordering::Relaxed)
    }

    pub fn is_empty(&self) -> bool {
        self.frames.lock().is_empty()
    }

    pub fn put(&self, id: &str, source: VideoSource, width: u32, height: u32, bgra: Vec<u8>) {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed) + 1;
        self.frames.lock().insert(
            (id.to_owned(), source),
            Picture {
                width,
                height,
                bgra,
                serial,
            },
        );
    }

    pub fn remove(&self, id: &str, source: VideoSource) {
        if self
            .frames
            .lock()
            .remove(&(id.to_owned(), source))
            .is_some()
        {
            self.serial.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Everyone's pictures but your own
    pub fn clear_remote(&self, me: &str) {
        self.frames.lock().retain(|(id, _), _| id == me);
        self.serial.fetch_add(1, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.frames.lock().clear();
        self.serial.fetch_add(1, Ordering::Relaxed);
    }
}

/// The size a picture is kept at: the same shape, at most `max` wide, even
pub fn fit_width(w: u32, h: u32, max: u32) -> (u32, u32) {
    if w <= max || w == 0 {
        return (w & !1, h & !1);
    }
    let nh = (h as u64 * max as u64 / w as u64) as u32;
    (max & !1, (nh & !1).max(2))
}

/// An I420 picture in colour matrix `matrix` as BGRA, made at most `max` wide
pub fn to_bgra(i420: &mut I420Buffer, max: u32, matrix: Matrix) -> (u32, u32, Vec<u8>) {
    let (w, h) = (i420.width(), i420.height());
    let (tw, th) = fit_width(w, h, max);
    let scaled;
    let src = if (tw, th) != (w, h) && tw >= 2 && th >= 2 {
        scaled = i420.scale(tw as i32, th as i32);
        &scaled
    } else {
        &*i420
    };
    let (w, h) = (src.width(), src.height());
    let (sy, su, sv) = src.strides();
    let (y, u, v) = src.data();
    let mut out = vec![0u8; (w * h * 4) as usize];
    match matrix {
        // libyuv's "ARGB" is B, G, R, A in memory: GPUI's order
        Matrix::Bt601 => {
            yuv_helper::i420_to_argb(y, sy, u, su, v, sv, &mut out, w * 4, w as i32, h as i32)
        }
        Matrix::Bt709 => crate::colour::i420_709_to_bgra(src, &mut out),
    }
    (w, h, out)
}

/// Read a remote video into `videos` until the track ends (the task is
/// aborted when it is unsubscribed). The codec says the colour matrix
/// ([`Matrix::of_codec`]): the one the connection negotiated, looked up at
/// the first frames; until then `codec`, the publication's (`video/VP9`).
pub(crate) fn spawn_reader(
    track: RemoteVideoTrack,
    id: String,
    source: VideoSource,
    videos: Arc<Videos>,
    codec: String,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut matrix = Matrix::of_codec(&codec);
        // looked up on the first frames that are drawn (the statistics may
        // not list the codec before the first packets)
        let mut lookups = 0u32;
        // one frame waiting at most: a slow screen skips, never piles up
        let mut stream = NativeVideoStream::new(track.rtc_track());
        let fps = if source == VideoSource::Screen {
            MAX_SCREEN_FPS
        } else {
            MAX_FPS
        };
        // a little under the frame time: frames that come a hair early are not skipped
        let every = Duration::from_secs_f64(0.9 / fps as f64);
        let mut last = Instant::now() - every;
        // (lane callvideo) what arrives: size and frames a second, every 5 s
        let (mut counted, mut since) = (0u32, Instant::now());
        while let Some(frame) = stream.next().await {
            counted += 1;
            let size = (frame.buffer.width(), frame.buffer.height());
            if since.elapsed() >= Duration::from_secs(5) {
                let fps = counted as f64 / since.elapsed().as_secs_f64();
                log::info!(
                    "video in: {id} {source:?} {}x{} at {fps:.1} fps",
                    size.0,
                    size.1
                );
                (counted, since) = (0, Instant::now());
            }
            // a video no view draws (scrolled away, behind a focused one,
            // the call on another page) is kept as a small still, renewed
            // every 2 s, instead of full-size pictures at full rate: with
            // many people in a room each undrawn video cost a 1920 px
            // conversion 30-60 times a second
            let hidden = videos.is_drawn(&id, source) == Some(false);
            let wait = if hidden { HIDDEN_EVERY } else { every };
            if last.elapsed() < wait {
                continue;
            }
            last = Instant::now();
            if lookups < 5 {
                lookups += 1;
                if let Some(c) = negotiated_codec(&track).await {
                    matrix = Matrix::of_codec(&c);
                    lookups = u32::MAX;
                    log::info!("video in: {id} {source:?} {c}, colour matrix {matrix:?}");
                }
            }
            let mut i420 = frame.buffer.to_i420();
            let width = if hidden {
                HIDDEN_WIDTH
            } else {
                videos.width_for(&id, source)
            };
            let (w, h, bgra) = to_bgra(&mut i420, width, matrix);
            if w >= 2 && h >= 2 {
                videos.put(&id, source, w, h, bgra);
            }
        }
        videos.remove(&id, source);
    })
}

/// The codec a received video came in, from the connection's statistics
async fn negotiated_codec(track: &RemoteVideoTrack) -> Option<String> {
    use livekit::webrtc::stats::RtcStats;
    let stats = track.get_stats().await.ok()?;
    stats.into_iter().find_map(|s| match s {
        RtcStats::Codec(c) if c.codec.mime_type.to_ascii_lowercase().starts_with("video/") => {
            Some(c.codec.mime_type)
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_made_a_little_wider_than_drawn() {
        assert_eq!(width_for(None), MAX_WIDTH);
        assert_eq!(width_for(Some(500)), 512);
        assert_eq!(width_for(Some(100)), 256);
        assert_eq!(width_for(Some(1280)), 1280);
        assert_eq!(width_for(Some(5000)), MAX_WIDTH);
    }

    #[test]
    fn big_pictures_keep_their_shape() {
        assert_eq!(fit_width(3840, 2160, 1920), (1920, 1080));
        assert_eq!(fit_width(1280, 720, 1920), (1280, 720));
        assert_eq!(fit_width(3441, 1441, 1920), (1920, 804));
    }

    #[test]
    fn a_picture_turns_to_bgra() {
        let mut b = I420Buffer::new(64, 36);
        let (w, h, px) = to_bgra(&mut b, 32, Matrix::Bt601);
        assert_eq!((w, h), (32, 18));
        assert_eq!(px.len(), 32 * 18 * 4);
        // alpha is opaque
        assert_eq!(px[3], 255);
    }

    #[test]
    fn videos_keep_only_the_last_picture() {
        let v = Videos::new();
        v.put("a", VideoSource::Screen, 2, 2, vec![0; 16]);
        let s = v.serial();
        v.put("a", VideoSource::Screen, 2, 2, vec![1; 16]);
        assert!(v.serial() > s);
        assert_eq!(v.get("a", VideoSource::Screen).unwrap().bgra[0], 1);
        let (new, present) = v.take_new(s);
        assert_eq!((new.len(), present.len()), (1, 1));
        assert!(v.take_new(s).0.is_empty());
        v.clear_remote("me");
        assert!(v.is_empty());
    }
}

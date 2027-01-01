//! A screen share compressed by the graphics card: the thread that owns the
//! encoder ([`crate::gpu_encode`]) and hands its pictures to the call. Only the
//! newest picture waits, so a busy card drops pictures and never falls behind.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::{
    EncodedFrameType, EncodedVideoCodec, EncodedVideoFrame, I420Buffer, VideoBuffer,
};
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_source::native::NativeVideoSource;
use parking_lot::{Condvar, Mutex};

use crate::gpu_encode::Encoder;
use crate::screen::Limit;

/// The card failed in this run of the app: shares use the processor from now on
static BROKEN: AtomicBool = AtomicBool::new(false);

struct Picture {
    width: u32,
    height: u32,
    nv12: Vec<u8>,
    timestamp_us: i64,
}

#[derive(Default)]
struct Slot {
    next: Option<Picture>,
    /// A picture's memory, to be used again
    spare: Option<Vec<u8>>,
    over: bool,
}

/// A weak or busy card: when it leaves many pictures lying, every second one
/// (then every fourth) goes to it, evenly, instead of a share that stutters
/// and a game that waits for the card. Back up after a calm while.
struct Pace {
    one_in: u32,
    count: u32,
    given: u32,
    late: u32,
    calm: u32,
}

impl Pace {
    /// Pictures looked at together: some seconds
    const WINDOW: u32 = 240;
    /// Calm windows before more is tried again
    const CALM: u32 = 6;

    fn new() -> Pace {
        Pace {
            one_in: 1,
            count: 0,
            given: 0,
            late: 0,
            calm: 0,
        }
    }

    /// Does this picture go to the card?
    fn take(&mut self) -> bool {
        self.count = self.count.wrapping_add(1);
        if self.count % self.one_in != 0 {
            return false;
        }
        self.given += 1;
        if self.given >= Pace::WINDOW / self.one_in {
            let before = self.one_in;
            if self.late * 5 > self.given {
                self.one_in = (self.one_in * 2).min(4);
                self.calm = 0;
            } else {
                self.calm += 1;
                if self.calm >= Pace::CALM {
                    self.one_in = (self.one_in / 2).max(1);
                    self.calm = 0;
                }
            }
            if before != self.one_in {
                log::info!(
                    "screen share: one picture in {} goes to the graphics card",
                    self.one_in
                );
            }
            (self.given, self.late) = (0, 0);
        }
        true
    }
}

pub struct GpuShare {
    slot: Arc<(Mutex<Slot>, Condvar)>,
    pace: Mutex<Pace>,
    pub source: NativeVideoSource,
}

impl GpuShare {
    /// None: no hardware encoder here, or it does not take this size. Blocks
    /// while the card is opened (tenths of a second). `stop` is set when the
    /// card fails for good during the share.
    pub fn start(limit: Limit, stop: Arc<AtomicBool>) -> Option<GpuShare> {
        if BROKEN.load(Ordering::Relaxed) || std::env::var_os("ZRZUR_SHARE_SOFTWARE").is_some() {
            return None;
        }
        let source = NativeVideoSource::new_encoded(VideoResolution {
            width: limit.width,
            height: limit.height,
        });
        let slot = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let share = GpuShare {
            slot: slot.clone(),
            pace: Mutex::new(Pace::new()),
            source: source.clone(),
        };
        std::thread::Builder::new()
            .name("share-gpu".into())
            .spawn(move || {
                match Encoder::new(
                    limit.width & !1,
                    limit.height & !1,
                    limit.fps,
                    limit.bitrate() as u32,
                ) {
                    Ok(encoder) => {
                        log::info!(
                            "screen share: compressed by the graphics card ({})",
                            encoder.name
                        );
                        let _ = tx.send(true);
                        run(encoder, limit, &source, &slot, &stop);
                    }
                    Err(why) => {
                        log::info!("screen share: compressed by the processor ({why})");
                        let _ = tx.send(false);
                    }
                }
            })
            .ok()?;
        // a card that does not answer: the share goes on without it (its
        // thread ends as soon as the slot says so)
        match rx.recv_timeout(Duration::from_secs(4)) {
            Ok(true) => Some(share),
            _ => None,
        }
    }

    pub fn push(&self, buffer: &I420Buffer, timestamp_us: i64) {
        let (width, height) = (buffer.width(), buffer.height());
        if width % 2 != 0 || height % 2 != 0 || !self.pace.lock().take() {
            return;
        }
        let mut nv12 = self.slot.0.lock().spare.take().unwrap_or_default();
        let luma = width as usize * height as usize;
        nv12.resize(luma * 3 / 2, 0);
        let (sy, su, sv) = buffer.strides();
        let (y, u, v) = buffer.data();
        let (to_y, to_uv) = nv12.split_at_mut(luma);
        yuv_helper::i420_to_nv12(
            y,
            sy,
            u,
            su,
            v,
            sv,
            to_y,
            width,
            to_uv,
            width,
            width as i32,
            height as i32,
        );
        let mut slot = self.slot.0.lock();
        if let Some(late) = slot.next.replace(Picture {
            width,
            height,
            nv12,
            timestamp_us,
        }) {
            slot.spare = Some(late.nv12);
            self.pace.lock().late += 1;
        }
        self.slot.1.notify_one();
    }
}

impl Drop for GpuShare {
    fn drop(&mut self) {
        self.slot.0.lock().over = true;
        self.slot.1.notify_one();
    }
}

/// What the encoder is told, from what the connection takes: never above the
/// share's own, and never nothing (0 means "paused": the pictures are then
/// dropped behind us)
fn bitrate(target_bps: u64, limit: Limit) -> u32 {
    target_bps.clamp(150_000, limit.bitrate().max(150_000)) as u32
}

/// Small moves are left alone: the estimate trembles all the time
fn worth_telling(old: u32, new: u32) -> bool {
    old.abs_diff(new) > old / 20
}

/// A game that takes the whole processor left this thread waiting, and the
/// viewers with old pictures. It works a fraction of a core, so it may go
/// first.
#[cfg(windows)]
fn go_first() {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    // SAFETY: the handle names the calling thread and needs no closing
    let done = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    if let Err(why) = done {
        log::debug!("screen share: thread priority: {why}");
    }
}

#[cfg(not(windows))]
fn go_first() {}

fn run(
    encoder: Encoder,
    limit: Limit,
    source: &NativeVideoSource,
    slot: &(Mutex<Slot>, Condvar),
    stop: &AtomicBool,
) {
    go_first();
    let mut encoder = Some(encoder);
    let mut size = (limit.width & !1, limit.height & !1);
    let mut rate = limit.bitrate() as u32;
    let mut failed = 0u32;
    loop {
        let picture = {
            let mut s = slot.0.lock();
            loop {
                if s.over {
                    return;
                }
                if let Some(p) = s.next.take() {
                    break p;
                }
                slot.1.wait(&mut s);
            }
        };
        if let Some(r) = source.take_rate_control_request() {
            let new = bitrate(r.target_bitrate_bps, limit);
            if worth_telling(rate, new) {
                rate = new;
                if let Some(e) = &encoder {
                    e.set_bitrate(rate);
                }
            }
        }
        // a window changed its size: the old encoder goes first, cards allow
        // only a few at once
        if size != (picture.width, picture.height) || encoder.is_none() {
            encoder = None;
            size = (picture.width, picture.height);
            match Encoder::new(size.0, size.1, limit.fps, rate) {
                Ok(e) => encoder = Some(e),
                Err(why) => {
                    log::warn!("screen share: the graphics card gives no encoder: {why}");
                    failed += 1;
                }
            }
        }
        if let Some(e) = &mut encoder {
            if source.take_keyframe_request() {
                e.key_frame();
            }
            match e.encode(&picture.nv12, picture.timestamp_us) {
                Ok(packets) => {
                    for p in &packets {
                        failed = 0;
                        source.capture_encoded_frame(&EncodedVideoFrame {
                            codec: EncodedVideoCodec::H264,
                            payload: &p.data,
                            timestamp_us: p.timestamp_us,
                            frame_type: if p.key {
                                EncodedFrameType::Key
                            } else {
                                EncodedFrameType::Delta
                            },
                            resolution: VideoResolution {
                                width: size.0,
                                height: size.1,
                            },
                            frame_metadata: None,
                        });
                    }
                }
                Err(why) => {
                    log::warn!("screen share: {why}");
                    failed += 1;
                    encoder = None;
                }
            }
        }
        slot.0.lock().spare = Some(picture.nv12);
        // the call has H.264 from us and cannot change it under way: the share
        // ends, and the next one is made by the processor
        if failed >= 5 {
            log::error!("screen share: the graphics card failed, the share ends");
            BROKEN.store(true, Ordering::Relaxed);
            stop.store(true, Ordering::Relaxed);
            return;
        }
        if encoder.is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Limit = Limit {
        width: 1920,
        height: 1080,
        fps: 60,
    };

    #[test]
    fn the_bitrate_stays_inside_the_share_s_own() {
        assert_eq!(bitrate(99_000_000, HD), 10_000_000);
        assert_eq!(bitrate(4_000_000, HD), 4_000_000);
        assert_eq!(bitrate(0, HD), 150_000);
    }

    #[test]
    fn a_weak_card_gets_fewer_pictures_and_more_again_later() {
        let mut p = Pace::new();
        // it leaves half of them lying
        for i in 0..Pace::WINDOW {
            assert!(p.take());
            p.late += i % 2;
        }
        assert_eq!(p.one_in, 2);
        let taken = (0..100).filter(|_| p.take()).count();
        assert_eq!(taken, 50);
        // calm for long enough: all of them again
        for _ in 0..Pace::WINDOW * (Pace::CALM + 1) {
            p.take();
        }
        assert_eq!(p.one_in, 1);
    }

    #[test]
    fn small_moves_are_left_alone() {
        assert!(!worth_telling(4_000_000, 4_100_000));
        assert!(worth_telling(4_000_000, 3_000_000));
        assert!(worth_telling(150_000, 4_000_000));
    }
}

//! macOS: the player session on AVFoundation, the same contract as Media
//! Foundation's (`player.rs`) seen from the [`crate::Engine`]: frames BGRA
//! at the display size, one held at a time; paused, the thread sleeps; 30 s
//! paused (or a poster done) everything goes and is opened again at the
//! same place.
//!
//! - `AVPlayer` with one `AVPlayerItem`: it streams a URL itself (HTTP
//!   ranges, progressive), decodes on VideoToolbox and plays the sound on
//!   the system's output; its clock is the clock. Volume and mute are the
//!   player's; the speakers chosen in Voice & Video by their Core Audio UID
//!   (`audioOutputDeviceUniqueID`), taken when the file is opened.
//! - The picture: an `AVPlayerItemVideoOutput` asking for 32BGRA at the
//!   display size (a new output when that size changes); the frame due now
//!   is copied out of its CVPixelBuffer.
//! - The temp folder is not used here (AVFoundation keeps its own cache).
//!
//! objc2 marks AVPlayer / AVPlayerItem main-thread-only; AVFoundation
//! itself allows them on any one thread. Everything below is made, used
//! and dropped on this player's own thread (the objects never leave it),
//! which is why `MainThreadMarker::new_unchecked` is sound here.

use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{AnyThread as _, MainThreadMarker};
use objc2_av_foundation::{
    AVPlayer, AVPlayerItem, AVPlayerItemOutput, AVPlayerItemStatus, AVPlayerItemVideoOutput,
    AVURLAsset,
};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMTime, CMTimeFlags};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use crate::drive::{self, Exit, SUSPEND_AFTER};
use crate::{Frame, Kind, Shared, State};

pub fn run(shared: &Arc<Shared>) {
    // the download / temp folder of `drive::begin` is not used: AVPlayer
    // reads the URL itself
    drive::drive(shared, |shared, _temp| {
        let poster = shared.ctl.lock().poster;
        if !shared.suspended.load(Ordering::Relaxed) {
            shared.set_state(State::Loading);
        }
        autoreleasepool(|_| match Session::open(shared, poster) {
            Ok(mut s) => s.run(),
            Err(e) => Exit::Failed(e),
        })
    });
}

fn time(secs: f64) -> CMTime {
    CMTime {
        value: (secs.max(0.0) * 600.0).round() as i64,
        timescale: 600,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

fn zero() -> CMTime {
    time(0.0)
}

/// Seconds of a CMTime; `None` when invalid or indefinite (a live stream)
fn secs(t: CMTime) -> Option<f64> {
    if !t.flags.contains(CMTimeFlags::Valid)
        || t.flags.intersects(
            CMTimeFlags::Indefinite | CMTimeFlags::PositiveInfinity | CMTimeFlags::NegativeInfinity,
        )
        || t.timescale <= 0
    {
        return None;
    }
    Some(t.value as f64 / t.timescale as f64)
}

/// A CFString key as the NSString it is (toll-free bridged)
fn key(k: &CFString) -> &NSString {
    // SAFETY: CFStringRef and NSString* are the same object
    unsafe { &*(k as *const CFString as *const NSString) }
}

/// `AVPlayerItemVideoOutput` giving 32BGRA at `size` (None: natural size)
fn video_output(size: Option<(u32, u32)>) -> Retained<AVPlayerItemVideoOutput> {
    let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
    let mut keys: Vec<&NSString> = vec![key(unsafe { kCVPixelBufferPixelFormatTypeKey })];
    let mut values: Vec<Retained<AnyObject>> =
        vec![Retained::into_super(Retained::into_super(format)).into()];
    if let Some((w, h)) = size {
        keys.push(key(unsafe { kCVPixelBufferWidthKey }));
        values.push(Retained::into_super(Retained::into_super(NSNumber::new_u32(w))).into());
        keys.push(key(unsafe { kCVPixelBufferHeightKey }));
        values.push(Retained::into_super(Retained::into_super(NSNumber::new_u32(h))).into());
    }
    let values: Vec<&AnyObject> = values.iter().map(|v| &**v).collect();
    let attrs: Retained<NSDictionary<NSString, AnyObject>> =
        NSDictionary::from_slices(&keys, &values);
    unsafe {
        AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
            AVPlayerItemVideoOutput::alloc(),
            Some(&attrs),
        )
    }
}

/// The picture in `pb` as an engine frame (rows packed, opaque)
fn copy_frame(pb: &CVPixelBuffer) -> Option<Frame> {
    unsafe {
        if CVPixelBufferLockBaseAddress(pb, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
    }
    let w = CVPixelBufferGetWidth(pb);
    let h = CVPixelBufferGetHeight(pb);
    let stride = CVPixelBufferGetBytesPerRow(pb);
    let base = CVPixelBufferGetBaseAddress(pb) as *const u8;
    let row = w * 4;
    let frame = NonNull::new(base as *mut u8)
        .filter(|_| stride >= row && w > 0 && h > 0)
        .map(|base| {
            let mut bgra = Vec::with_capacity(row * h);
            for y in 0..h {
                // SAFETY: the buffer is locked; each row has `stride` >= `row` bytes
                let line =
                    unsafe { std::slice::from_raw_parts(base.as_ptr().add(y * stride), row) };
                bgra.extend_from_slice(line);
            }
            for px in bgra.chunks_exact_mut(4) {
                px[3] = 255;
            }
            Frame {
                width: w as u32,
                height: h as u32,
                bgra,
            }
        });
    unsafe {
        CVPixelBufferUnlockBaseAddress(pb, CVPixelBufferLockFlags::ReadOnly);
    }
    frame
}

struct Session {
    shared: Arc<Shared>,
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Option<Retained<AVPlayerItemVideoOutput>>,
    out: Option<(u32, u32)>,
    natural: Option<(u32, u32)>,
    poster: bool,
    playing: bool,
    ended: bool,
    visible: bool,
    volume: (f32, bool),
}

impl Session {
    fn open(shared: &Arc<Shared>, poster: bool) -> Result<Session, String> {
        // SAFETY: see the module's note (one thread, never shared)
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let src = &shared.src;
        let url = if src.starts_with("http://") || src.starts_with("https://") {
            NSURL::URLWithString(&NSString::from_str(src))
        } else {
            Some(NSURL::fileURLWithPath(&NSString::from_str(src)))
        }
        .ok_or_else(|| "not a file address".to_owned())?;
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        let item = unsafe { AVPlayerItem::playerItemWithAsset(&asset, mtm) };
        let player = unsafe { AVPlayer::playerWithPlayerItem(Some(&item), mtm) };
        if poster {
            unsafe { player.setMuted(true) };
        } else if let Some(uid) = crate::output::device_id(&shared.ctl.lock().device) {
            // the speakers chosen in Voice & Video (listed through Core
            // Audio, as the voice engine opens them): the same device's UID
            unsafe { player.setAudioOutputDeviceUniqueID(Some(&NSString::from_str(&uid))) };
        }
        let visible = shared.ctl.lock().visible;
        Ok(Session {
            shared: shared.clone(),
            player,
            item,
            output: None,
            out: None,
            natural: None,
            poster,
            playing: false,
            ended: false,
            visible,
            volume: (-1.0, false),
        })
    }

    /// Wait until the item can play (or failed); quit ends it
    fn ready(&self) -> Result<(), Exit> {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            match unsafe { self.item.status() } {
                AVPlayerItemStatus::ReadyToPlay => return Ok(()),
                AVPlayerItemStatus::Failed => {
                    let why = unsafe { self.item.error() }
                        .map(|e| e.localizedDescription().to_string())
                        .unwrap_or_else(|| "the file could not be opened".into());
                    return Err(Exit::Failed(why));
                }
                _ => {}
            }
            if self.shared.ctl.lock().quit {
                return Err(Exit::Quit);
            }
            if Instant::now() > until {
                return Err(Exit::Failed("the file did not open in time".into()));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// An output at the display size (replacing the one before)
    fn resize(&mut self) {
        let Some(natural) = self.natural else {
            return;
        };
        let display = self.shared.ctl.lock().display;
        let out = drive::fit(natural, display);
        if self.out == Some(out) {
            return;
        }
        let output = video_output(Some(out));
        unsafe {
            if let Some(old) = self.output.take() {
                self.item.removeOutput(&old);
            }
            let as_output: &AVPlayerItemOutput = &output;
            self.item.addOutput(as_output);
        }
        self.output = Some(output);
        self.out = Some(out);
    }

    /// The picture due now, if a new one is there (`force`: whatever is
    /// shown at the current time, e.g. after a seek while paused)
    fn pull(&self, force: bool) -> bool {
        let Some(output) = &self.output else {
            return false;
        };
        let now = unsafe { self.item.currentTime() };
        if !force && !unsafe { output.hasNewPixelBufferForItemTime(now) } {
            return false;
        }
        let Some(pb) = (unsafe {
            output.copyPixelBufferForItemTime_itemTimeForDisplay(now, std::ptr::null_mut())
        }) else {
            return false;
        };
        if !self.visible {
            return true;
        }
        if let Some(f) = copy_frame(&pb) {
            *self.shared.frame.lock() = Some(f);
            self.shared.bump();
        }
        true
    }

    fn position(&self) -> f64 {
        secs(unsafe { self.item.currentTime() }).unwrap_or_else(|| self.shared.position())
    }

    fn seek(&mut self, to: f64) {
        unsafe {
            self.player
                .seekToTime_toleranceBefore_toleranceAfter(time(to), zero(), zero());
        }
        self.ended = false;
        self.shared.set_position(to);
        if !self.playing {
            // paused: the picture at the new place, once decoded
            let until = Instant::now() + Duration::from_secs(3);
            while Instant::now() < until && !self.pull(true) {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    }

    fn sync_volume(&mut self) {
        let q = &self.shared.queue;
        let v = (
            f32::from_bits(q.volume.load(Ordering::Relaxed)),
            q.muted.load(Ordering::Relaxed),
        );
        if v != self.volume && !self.poster {
            unsafe {
                self.player.setVolume(v.0);
                self.player.setMuted(v.1);
            }
            self.volume = v;
        }
    }

    fn run(&mut self) -> Exit {
        if let Err(e) = self.ready() {
            return e;
        }
        if let Some(d) = secs(unsafe { self.item.duration() }) {
            self.shared.set_duration(d);
        }
        let size = unsafe { self.item.presentationSize() };
        self.natural = (self.shared.kind == Kind::Video && size.width >= 1.0 && size.height >= 1.0)
            .then(|| (size.width.round() as u32, size.height.round() as u32));
        *self.shared.natural.lock() = self.natural;
        self.shared
            .has_video
            .store(self.natural.is_some(), Ordering::Relaxed);
        // AVPlayer reads ahead on its own; what it has is not followed here
        self.shared.set_buffered(1.0);
        log::info!(
            "media: opened (video {:?}, {:.1} s, AVFoundation)",
            self.natural,
            self.shared.duration()
        );
        self.shared.suspended.store(false, Ordering::Relaxed);
        self.resize();
        self.sync_volume();
        let start = self.shared.ctl.lock().seek.take().unwrap_or(0.0);
        self.seek(start);
        if self.poster {
            let poster_only = {
                let c = self.shared.ctl.lock();
                c.poster && !c.play
            };
            if poster_only {
                self.shared.set_state(State::Paused);
                return Exit::Suspend(start);
            }
        }
        let mut idle_since = Instant::now();
        let mut last_pos = Instant::now();
        loop {
            let (quit, play, seek, display_changed, visible, evict, speakers) = {
                let mut c = self.shared.ctl.lock();
                let d = std::mem::take(&mut c.display_changed);
                c.visible_changed = false;
                let s = std::mem::take(&mut c.device_changed).then(|| c.device.clone());
                (c.quit, c.play, c.seek.take(), d, c.visible, c.evict, s)
            };
            // other speakers chosen: AVPlayer moves its sound there live
            // (nil: the system's default)
            if let Some(name) = speakers
                && !self.poster
            {
                let uid = crate::output::device_id(&name).map(|u| NSString::from_str(&u));
                unsafe { self.player.setAudioOutputDeviceUniqueID(uid.as_deref()) };
            }
            if quit {
                unsafe { self.player.pause() };
                return Exit::Quit;
            }
            self.visible = visible;
            if let Some(to) = seek {
                self.seek(to);
            }
            if display_changed {
                self.resize();
                if !self.playing {
                    self.pull(true);
                }
            }
            let go = play && !self.ended;
            if go != self.playing {
                unsafe {
                    if go {
                        self.player.play();
                    } else {
                        self.player.pause();
                    }
                }
                self.playing = go;
                idle_since = Instant::now();
            }
            self.sync_volume();
            // the end: the clock reached the duration and the player stopped
            let d = self.shared.duration();
            if self.playing
                && d > 0.0
                && unsafe { self.player.rate() } == 0.0
                && self.position() >= d - 0.05
            {
                self.ended = true;
                self.playing = false;
                self.shared.set_position(d);
            }
            if let AVPlayerItemStatus::Failed = unsafe { self.item.status() } {
                let why = unsafe { self.item.error() }
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_else(|| "playback failed".into());
                return Exit::Failed(why);
            }
            self.shared.set_state(if self.ended {
                State::Ended
            } else if go {
                State::Playing
            } else {
                State::Paused
            });
            if self.playing {
                autoreleasepool(|_| self.pull(false));
                if last_pos.elapsed() > Duration::from_millis(40) {
                    self.shared.set_position(self.position());
                    last_pos = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(if self.output.is_some() {
                    8
                } else {
                    50
                }));
                continue;
            }
            // paused or ended: sleep until asked; long enough, let go
            if evict || idle_since.elapsed() >= SUSPEND_AFTER {
                return Exit::Suspend(self.position());
            }
            let mut c = self.shared.ctl.lock();
            if !c.quit && !c.play && c.seek.is_none() && !c.display_changed && !c.evict {
                let left = SUSPEND_AFTER.saturating_sub(idle_since.elapsed());
                self.shared
                    .cv
                    .wait_for(&mut c, left.max(Duration::from_millis(10)));
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            self.player.pause();
            if let Some(o) = self.output.take() {
                self.item.removeOutput(&o);
            }
        }
    }
}

/// Decode only: the sound of the file at `path` as mono float samples at
/// 48 kHz, at most `max` of them (voice messages' waveforms, `wave.rs`).
/// AVAssetReader reads local files only: `wave.rs` fetches a URL first.
pub(crate) fn read_mono(path: &std::path::Path, max: usize) -> anyhow::Result<Vec<f32>> {
    use objc2_av_foundation::{
        AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVMediaTypeAudio,
    };
    use objc2_avf_audio::{
        AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey,
        AVLinearPCMIsNonInterleaved, AVNumberOfChannelsKey, AVSampleRateKey,
    };

    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        let media = unsafe { AVMediaTypeAudio }.ok_or_else(|| anyhow::anyhow!("no audio type"))?;
        #[allow(deprecated)] // (the async loader needs a run loop; this thread has none)
        let tracks = unsafe { asset.tracksWithMediaType(media) };
        let track = tracks
            .firstObject()
            .ok_or_else(|| anyhow::anyhow!("no sound in the file"))?;
        let k =
            |key: Option<&'static NSString>| key.ok_or_else(|| anyhow::anyhow!("no settings key"));
        let keys: [&NSString; 7] = [
            k(unsafe { AVFormatIDKey })?,
            k(unsafe { AVSampleRateKey })?,
            k(unsafe { AVNumberOfChannelsKey })?,
            k(unsafe { AVLinearPCMBitDepthKey })?,
            k(unsafe { AVLinearPCMIsFloatKey })?,
            k(unsafe { AVLinearPCMIsBigEndianKey })?,
            k(unsafe { AVLinearPCMIsNonInterleaved })?,
        ];
        // 'lpcm' (kAudioFormatLinearPCM), 48 kHz, mono, f32 little-endian, interleaved
        let values: [Retained<NSNumber>; 7] = [
            NSNumber::new_u32(0x6c70_636d),
            NSNumber::new_f64(48_000.0),
            NSNumber::new_u32(1),
            NSNumber::new_u32(32),
            NSNumber::new_bool(true),
            NSNumber::new_bool(false),
            NSNumber::new_bool(false),
        ];
        let values: Vec<&AnyObject> = values.iter().map(|v| -> &AnyObject { v }).collect();
        let settings: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&keys, &values);
        let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(&asset) }
            .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
        let output = unsafe {
            AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                &track,
                Some(&settings),
            )
        };
        unsafe {
            output.setAlwaysCopiesSampleData(false);
            if !reader.canAddOutput(&output) {
                anyhow::bail!("the sound cannot be read as PCM");
            }
            reader.addOutput(&output);
            if !reader.startReading() {
                anyhow::bail!("the file could not be read");
            }
        }
        let mut out: Vec<f32> = Vec::new();
        let mut bytes: Vec<u8> = Vec::new();
        while out.len() < max {
            let got = autoreleasepool(|_| {
                let Some(sample) = (unsafe { output.copyNextSampleBuffer() }) else {
                    return false;
                };
                if let Some(block) = unsafe { sample.data_buffer() } {
                    let n = unsafe { block.data_length() };
                    bytes.resize(n, 0);
                    if n > 0
                        && let Some(dst) = NonNull::new(bytes.as_mut_ptr().cast())
                        && unsafe { block.copy_data_bytes(0, n, dst) } == 0
                    {
                        out.extend(
                            bytes
                                .chunks_exact(4)
                                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])),
                        );
                    }
                }
                true
            });
            if !got {
                break;
            }
        }
        if unsafe { reader.status() } == AVAssetReaderStatus::Failed {
            let why = unsafe { reader.error() }
                .map(|e| e.localizedDescription().to_string())
                .unwrap_or_else(|| "the sound could not be decoded".into());
            anyhow::bail!(why);
        }
        unsafe { reader.cancelReading() };
        out.truncate(max);
        Ok(out)
    })
}

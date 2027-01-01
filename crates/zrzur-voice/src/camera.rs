//! The camera into a call (the web's camera button: `getUserMedia` video,
//! published as the camera track). On Windows through Media Foundation,
//! part of the system: no driver or library to install. The reader turns
//! the camera's own format into NV12; each frame goes to I420 and into the
//! call, 720p at most, and a small copy to your own tile.
//!
//! On a Mac through AVFoundation (`camera/avf.rs`), the same way.
//!
//! Linux: [`devices`] is empty and [`start`] says the camera is not
//! available.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use livekit::options::{TrackPublishOptions, VideoCodec, VideoEncoding};
use livekit::prelude::*;
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};

use crate::video::{VideoSource, Videos, to_bgra};

#[cfg(target_os = "macos")]
mod avf;

/// What [`start`] and [`test`] say when the person did not let Zrzur use
/// the camera (macOS asks them itself)
pub const NOT_ALLOWED: &str = "Zrzur may not use the camera.";

/// Ask for the camera where the system wants the person's word first.
/// Blocks until they answer.
fn allowed() -> bool {
    #[cfg(target_os = "macos")]
    {
        avf::allowed()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// The size a camera is sent at, at most (the web's 720p default)
pub const CAMERA_WIDTH: u32 = 1280;
pub const CAMERA_HEIGHT: u32 = 720;
pub const CAMERA_FPS: u32 = 30;

/// A camera publishing into the call
pub struct Camera {
    stop: Arc<AtomicBool>,
    /// The camera thread is over (its last tiny frames sent)
    done: Arc<AtomicBool>,
    sid: TrackSid,
}

/// (lane polish3) The size of the last frames a camera sends before it goes
const TINY: (u32, u32) = (64, 36);

impl Camera {
    /// Take the camera out of the call
    pub async fn end(self, room: &Room) {
        self.stop.store(true, Ordering::Relaxed);
        // (lane polish3) as `screen::Share::end`: WebRTC keeps the sender of
        // an unpublished track, and with it the encoders (VP8, three
        // simulcast layers up to 720p) at the camera's size. The camera
        // thread ends with a few tiny black frames, so what stays behind is
        // 64 x 36.
        for _ in 0..50 {
            if self.done.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _ = room.local_participant().unpublish_track(&self.sid).await;
    }

    /// The camera stopped by itself (unplugged, or taken by another app)
    pub fn ended(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The cameras of this computer, by name
pub fn devices() -> Vec<String> {
    #[cfg(windows)]
    {
        mf::devices().unwrap_or_default()
    }
    #[cfg(target_os = "macos")]
    {
        avf::devices()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

/// One NV12 frame into an I420 buffer, cut to even sizes
fn nv12_to_i420(data: &[u8], width: u32, height: u32, stride: u32) -> Option<I420Buffer> {
    let (w, h) = (width & !1, height & !1);
    let y_len = (stride * height) as usize;
    let uv_len = (stride * height / 2) as usize;
    if w < 2 || h < 2 || data.len() < y_len + uv_len {
        return None;
    }
    let mut out = I420Buffer::new(w, h);
    let (sy, su, sv) = out.strides();
    let (dy, du, dv) = out.data_mut();
    livekit::webrtc::native::yuv_helper::nv12_to_i420(
        &data[..y_len],
        stride,
        &data[y_len..y_len + uv_len],
        stride,
        dy,
        sy,
        du,
        su,
        dv,
        sv,
        w as i32,
        h as i32,
    );
    Some(out)
}

/// Put the camera (`device`: its name; empty: the first) in the call.
/// `preview`: where your own tile's picture goes.
pub async fn start(
    room: &Room,
    device: &str,
    preview: Option<(Arc<Videos>, String)>,
) -> anyhow::Result<Camera> {
    if !tokio::task::spawn_blocking(allowed).await? {
        anyhow::bail!(NOT_ALLOWED);
    }
    let source = Door::new(false);
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    {
        let (source, stop, done) = (source.clone(), stop.clone(), done.clone());
        let device = device.to_owned();
        std::thread::Builder::new()
            .name("camera".into())
            .spawn(move || {
                let started = Instant::now();
                // (lane callvideo) a test picture instead of a device, for
                // testing calls on a computer without a camera (debug builds only)
                if cfg!(debug_assertions) && std::env::var_os("ZRZUR_TEST_CAMERA").is_some() {
                    test_pattern(&source, &stop, preview, ready_tx);
                } else {
                    #[cfg(windows)]
                    mf::run(&device, &source, &stop, preview, ready_tx);
                    #[cfg(target_os = "macos")]
                    avf::run(&device, &source, &stop, preview, ready_tx);
                    #[cfg(not(any(windows, target_os = "macos")))]
                    {
                        let _ = (&device, &source, &stop, preview);
                        let _ = ready_tx.send(Err("Camera unavailable".into()));
                    }
                }
                // (lane polish3) a few tiny black frames before the track is
                // unpublished: the encoders WebRTC keeps behind shrink to them
                // (see `Camera::end`)
                for _ in 0..4 {
                    let frame = VideoFrame {
                        rotation: VideoRotation::VideoRotation0,
                        timestamp_us: started.elapsed().as_micros() as i64,
                        frame_metadata: None,
                        buffer: I420Buffer::new_black(TINY.0, TINY.1),
                    };
                    source.capture_frame(&frame);
                    std::thread::sleep(Duration::from_millis(40));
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
            anyhow::bail!("The camera didn't start in time.");
        }
    }
    let track = LocalVideoTrack::create_video_track(
        "camera",
        RtcVideoSource::Native(source.source.clone()),
    );
    let options = TrackPublishOptions {
        source: TrackSource::Camera,
        video_codec: VideoCodec::VP8,
        video_encoding: Some(VideoEncoding {
            max_bitrate: 1_700_000,
            max_framerate: CAMERA_FPS as f64,
        }),
        // (lane callvideo) as the web (livekit-client's default for a
        // camera): the full 720p picture plus 360p and 180p layers, so a
        // small tile receives a small layer (`Call::set_views`)
        simulcast: true,
        simulcast_layers: None,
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
            anyhow::bail!("The camera could not be encrypted")
        }
        Ok(publication) => {
            source.open.store(true, Ordering::Release);
            Ok(Camera {
                stop,
                done,
                sid: publication.sid(),
            })
        }
        Err(e) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The call doesn't allow your camera here ({e}).")
        }
    }
}

/// (lane setx) The settings' camera test (`CameraTestOptions.tsx`): the
/// camera opened outside a call, its picture only to `videos` under `key`
/// (camera source); nothing is published or recorded. Ends when dropped.
pub struct CameraTest {
    stop: Arc<AtomicBool>,
}

impl CameraTest {
    /// The camera stopped by itself (unplugged, or taken by another app)
    pub fn ended(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for CameraTest {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Open the camera (`device`: its name; empty: the first) for the test.
/// Blocks until it gives a first answer (at most 10 s): call it off the UI
/// thread.
pub fn test(device: &str, videos: Arc<Videos>, key: String) -> anyhow::Result<CameraTest> {
    if !allowed() {
        anyhow::bail!(NOT_ALLOWED);
    }
    let source = Door::new(true);
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    {
        let stop = stop.clone();
        let device = device.to_owned();
        std::thread::Builder::new()
            .name("camera-test".into())
            .spawn(move || {
                #[cfg(windows)]
                mf::run(
                    &device,
                    &source,
                    &stop,
                    Some((videos.clone(), key.clone())),
                    ready_tx,
                );
                #[cfg(target_os = "macos")]
                avf::run(
                    &device,
                    &source,
                    &stop,
                    Some((videos.clone(), key.clone())),
                    ready_tx,
                );
                #[cfg(not(any(windows, target_os = "macos")))]
                {
                    let _ = (&device, &source, &stop);
                    let _ = ready_tx.send(Err("Camera unavailable".into()));
                }
                videos.remove(&key, VideoSource::Camera);
                stop.store(true, Ordering::Relaxed);
            })?;
    }
    match ready_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => Ok(CameraTest { stop }),
        Ok(Err(why)) => anyhow::bail!(why),
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The camera didn't start in time.")
        }
    }
}

/// (lane callvideo) A moving 720p test picture at 30 fps, through the same
/// path as a camera's frames (`ZRZUR_TEST_CAMERA`)
fn test_pattern(
    source: &Door,
    stop: &AtomicBool,
    preview: Option<(Arc<Videos>, String)>,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let (w, h) = (CAMERA_WIDTH, CAMERA_HEIGHT);
    let mut sink = Sink {
        source,
        preview,
        started: Instant::now(),
        count: 0,
    };
    let _ = ready.send(Ok(()));
    let every = Duration::from_secs_f64(1.0 / CAMERA_FPS as f64);
    let mut nv12 = vec![0u8; (w * h * 3 / 2) as usize];
    let mut n = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        // diagonal stripes moving right, fine lines to show the layer's sharpness
        for y in 0..h {
            let row = &mut nv12[(y * w) as usize..((y + 1) * w) as usize];
            for (x, px) in row.iter_mut().enumerate() {
                let v = (x as u32 + y + n * 4) % 64;
                *px = if v < 2 { 235 } else { 40 + (v * 2) as u8 };
            }
        }
        for (i, c) in nv12[(w * h) as usize..].iter_mut().enumerate() {
            *c = if i % 2 == 0 { 100 } else { 160 };
        }
        sink.send(&nv12, w, h, w);
        n = n.wrapping_add(1);
        if let Some(rest) = every.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

/// The camera's way into the call. Closed until the call is known to take the
/// track encrypted (where it must be): no picture goes in before.
#[derive(Clone)]
struct Door {
    source: NativeVideoSource,
    open: Arc<AtomicBool>,
}

impl Door {
    fn new(open: bool) -> Self {
        let source = NativeVideoSource::new(
            VideoResolution {
                width: CAMERA_WIDTH,
                height: CAMERA_HEIGHT,
            },
            false,
        );
        Door {
            source,
            open: Arc::new(AtomicBool::new(open)),
        }
    }

    fn capture_frame(&self, frame: &VideoFrame<I420Buffer>) {
        if self.open.load(Ordering::Acquire) {
            self.source.capture_frame(frame);
        }
    }
}

/// Sends frames: the full one into the call, a small one to your tile
struct Sink<'a> {
    source: &'a Door,
    preview: Option<(Arc<Videos>, String)>,
    started: Instant,
    count: u32,
}

impl Sink<'_> {
    fn send(&mut self, data: &[u8], width: u32, height: u32, stride: u32) {
        let Some(full) = nv12_to_i420(data, width, height, stride) else {
            return;
        };
        let (w, h) = (full.width(), full.height());
        let mut buffer = if w > CAMERA_WIDTH || h > CAMERA_HEIGHT {
            let k = (CAMERA_WIDTH as f32 / w as f32).min(CAMERA_HEIGHT as f32 / h as f32);
            let mut full = full;
            full.scale(((w as f32 * k) as i32) & !1, ((h as f32 * k) as i32) & !1)
        } else {
            full
        };
        self.count = self.count.wrapping_add(1);
        if let Some((videos, me)) = &self.preview
            && self.count % 3 == 0
        {
            // sent in VP8, read as BT.601 (libyuv's I420 and NV12 conversions)
            let (pw, ph, px) = to_bgra(&mut buffer, 480, crate::colour::Matrix::Bt601);
            videos.put(me, VideoSource::Camera, pw, ph, px);
        }
        let frame = VideoFrame {
            rotation: VideoRotation::VideoRotation0,
            timestamp_us: self.started.elapsed().as_micros() as i64,
            frame_metadata: None,
            buffer,
        };
        self.source.capture_frame(&frame);
    }
}

#[cfg(windows)]
mod mf {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use super::Door;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{
        COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::core::PWSTR;

    use super::{CAMERA_FPS, CAMERA_HEIGHT, CAMERA_WIDTH, Sink};
    use crate::video::{VideoSource, Videos};

    /// Media Foundation for this thread, and back when done
    struct Session;

    impl Session {
        fn new() -> windows::core::Result<Session> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            }
            Ok(Session)
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            unsafe {
                let _ = MFShutdown();
                CoUninitialize();
            }
        }
    }

    /// Every camera: (name, its activation)
    fn list() -> windows::core::Result<Vec<(String, IMFActivate)>> {
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs
                .ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;
            attrs.SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )?;
            let mut raw: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFEnumDeviceSources(&attrs, &mut raw, &mut count)?;
            let mut out = Vec::new();
            if !raw.is_null() {
                for i in 0..count as usize {
                    if let Some(activate) = std::ptr::read(raw.add(i)) {
                        let mut name = PWSTR::null();
                        let mut len = 0u32;
                        let text = if activate
                            .GetAllocatedString(
                                &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
                                &mut name,
                                &mut len,
                            )
                            .is_ok()
                        {
                            let t = name.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(name.0 as *const _));
                            t
                        } else {
                            String::new()
                        };
                        out.push((text, activate));
                    }
                }
                CoTaskMemFree(Some(raw as *const _));
            }
            Ok(out)
        }
    }

    pub fn devices() -> windows::core::Result<Vec<String>> {
        let _session = Session::new()?;
        Ok(list()?.into_iter().map(|(n, _)| n).collect())
    }

    fn open(device: &str) -> Result<(IMFSourceReader, IMFMediaSource, u32, u32), String> {
        let cameras = list().map_err(|e| e.to_string())?;
        let (_, activate) = cameras
            .iter()
            .find(|(n, _)| !device.is_empty() && n == device)
            .or(cameras.first())
            .ok_or_else(|| "No camera found.".to_string())?;
        unsafe {
            let source: IMFMediaSource = activate.ActivateObject().map_err(|e| e.to_string())?;
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| e.to_string())?;
            let attrs = attrs.ok_or("no attributes")?;
            // the reader converts the camera's own format (MJPG, YUY2...) to NV12
            attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(|e| e.to_string())?;
            let reader =
                MFCreateSourceReaderFromMediaSource(&source, &attrs).map_err(|e| e.to_string())?;
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            // the native format nearest to 720p at 30 fps
            let mut best: Option<(IMFMediaType, u32, u32)> = None;
            let mut i = 0;
            while let Ok(t) = reader.GetNativeMediaType(stream, i) {
                i += 1;
                let Ok(size) = t.GetUINT64(&MF_MT_FRAME_SIZE) else {
                    continue;
                };
                let (w, h) = ((size >> 32) as u32, size as u32);
                let rate = t
                    .GetUINT64(&MF_MT_FRAME_RATE)
                    .ok()
                    .map(|r| ((r >> 32) as u32) / (r as u32).max(1))
                    .unwrap_or(0);
                if w > CAMERA_WIDTH || h > CAMERA_HEIGHT || (rate != 0 && rate < 15) {
                    continue;
                }
                if best.as_ref().is_none_or(|(_, bw, bh)| w * h > bw * bh) {
                    best = Some((t, w, h));
                }
                if i > 200 {
                    break;
                }
            }
            if let Some((native, _, _)) = &best {
                let _ = reader.SetCurrentMediaType(stream, None, native);
            }
            let want = MFCreateMediaType().map_err(|e| e.to_string())?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(|e| e.to_string())?;
            if let Some((_, w, h)) = best {
                let _ = want.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64);
            }
            let _ = want.SetUINT64(&MF_MT_FRAME_RATE, (CAMERA_FPS as u64) << 32 | 1);
            reader
                .SetCurrentMediaType(stream, None, &want)
                .map_err(|e| e.to_string())?;
            let now = reader
                .GetCurrentMediaType(stream)
                .map_err(|e| e.to_string())?;
            let size = now
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(|e| e.to_string())?;
            Ok((reader, source, (size >> 32) as u32, size as u32))
        }
    }

    pub fn run(
        device: &str,
        source: &Door,
        stop: &Arc<AtomicBool>,
        preview: Option<(Arc<Videos>, String)>,
        ready: std::sync::mpsc::Sender<Result<(), String>>,
    ) {
        let session = match Session::new() {
            Ok(s) => s,
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
        let (reader, media, width, height) = match open(device) {
            Ok(r) => r,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        let mut sink = Sink {
            source,
            preview: preview.clone(),
            started: Instant::now(),
            count: 0,
        };
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let mut fails = 0u32;
        while !stop.load(Ordering::Relaxed) {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            let read = unsafe {
                reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
            };
            if read.is_err()
                || flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0
                || flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0
            {
                fails += 1;
                // unplugged, or another app took it: the camera ends
                if fails > 30 {
                    log::info!("camera: no more frames");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
                continue;
            }
            fails = 0;
            let Some(sample) = sample else { continue };
            unsafe {
                let Ok(buffer) = sample.ConvertToContiguousBuffer() else {
                    continue;
                };
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut len = 0u32;
                if buffer.Lock(&mut ptr, None, Some(&mut len)).is_ok() && !ptr.is_null() {
                    let data = std::slice::from_raw_parts(ptr, len as usize);
                    // rows may be wider than the picture
                    let stride = if height > 0 {
                        ((len as u64 * 2 / 3) / height as u64) as u32
                    } else {
                        width
                    };
                    sink.send(data, width, height, stride.max(width));
                    let _ = buffer.Unlock();
                }
            }
        }
        stop.store(true, Ordering::Relaxed);
        if let Some((videos, me)) = &preview {
            videos.remove(me, VideoSource::Camera);
        }
        unsafe {
            let _ = media.Shutdown();
        }
        drop(reader);
        drop(session);
    }
}

#[cfg(test)]
mod tests {
    use livekit::webrtc::video_frame::VideoBuffer;

    #[test]
    fn an_nv12_frame_turns_to_i420() {
        let (w, h) = (4u32, 4u32);
        let mut data = vec![16u8; (w * h) as usize];
        data.extend(vec![128u8; (w * h / 2) as usize]);
        let out = super::nv12_to_i420(&data, w, h, w).expect("converts");
        assert_eq!((out.width(), out.height()), (4, 4));
        assert!(super::nv12_to_i420(&data[..10], w, h, w).is_none());
    }
}

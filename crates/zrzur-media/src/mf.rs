//! Media Foundation: one source reader per player, reading the file's
//! audio and video in file order on the player's own thread.
//!
//! Video is decoded on the graphics card when there is one (a Direct3D 11
//! device handed to the reader) and scaled there by the video processor to
//! the size the player is drawn at, then read back as BGRA: a 1080p film
//! shown 400 px wide moves 400 px frames, never 1080p ones. Without a card
//! (or when Direct3D fails) the same pipeline runs in software.
//!
//! Audio comes out as 32-bit float PCM at the speakers' rate and channel
//! count when Media Foundation can convert (its resampler), otherwise in
//! the file's own format; [`crate::output`] fits it to the speakers then.

use anyhow::{Context as _, Result, anyhow};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::VT_I8;
use windows::core::{GUID, HSTRING, Interface};

/// Media Foundation for this thread, and back when done
pub struct Session;

impl Session {
    pub fn new() -> Result<Session> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).context("MFStartup")?;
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

/// Where a reader reads from
pub enum Src<'a> {
    Path(&'a str),
    Stream(&'a crate::stream::Download),
}

/// What a read gave
pub enum Read {
    /// a decoded picture, not yet copied out (late ones never are)
    Video { pts: f64, sample: IMFSample },
    /// interleaved float PCM in [`Reader::audio_format`]
    Audio { pts: f64, sample: IMFSample },
    /// a gap, a format change or a tick: read again
    Nothing,
    /// every stream is over
    End,
}

pub struct Reader {
    // first: closed (its waiting reads ended) before the reader goes
    _stream: StreamGuard,
    reader: IMFSourceReader,
    // kept alive as long as the reader decodes on them
    _manager: Option<IMFDXGIDeviceManager>,
    _device: Option<ID3D11Device>,
    pub hardware: bool,
    video_stream: Option<u32>,
    audio_stream: Option<u32>,
    video_on: bool,
    video_done: bool,
    audio_done: bool,
    /// the picture's natural size
    pub natural: Option<(u32, u32)>,
    /// the size frames come out at
    pub out: (u32, u32),
    /// (rate, channels) of the PCM handed out
    pub audio_format: Option<(u32, u16)>,
    /// seconds; 0 when the file does not say
    pub duration: f64,
}

/// Our byte stream under a reader, closed when the reader goes (or its
/// opening failed)
struct StreamGuard(Option<IMFByteStream>);

impl Drop for StreamGuard {
    fn drop(&mut self) {
        if let Some(s) = self.0.take() {
            let _ = unsafe { s.Close() };
        }
    }
}

fn attrs(n: u32) -> Result<IMFAttributes> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, n)? };
    a.ok_or_else(|| anyhow!("no attributes"))
}

/// A Direct3D 11 device that decodes video, shared with Media Foundation
fn d3d() -> Result<(ID3D11Device, IMFDXGIDeviceManager)> {
    unsafe {
        let mut device = None;
        let levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .context("D3D11CreateDevice")?;
        let device: ID3D11Device = device.ok_or_else(|| anyhow!("no device"))?;
        // the decoder and the reader use it from their own threads
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            let _ = mt.SetMultithreadProtected(true);
        }
        let mut token = 0u32;
        let mut manager = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager).context("MFCreateDXGIDeviceManager")?;
        let manager = manager.ok_or_else(|| anyhow!("no manager"))?;
        manager.ResetDevice(&device, token).context("ResetDevice")?;
        Ok((device, manager))
    }
}

/// (secfix) The stream's codec is on the list of [`crate::sniff`]: the
/// subtype must be a FOURCC / wave-format GUID
/// (`xxxxxxxx-0000-0010-8000-00AA00389B71`) with a listed code.
fn check_codec(t: &IMFMediaType, video: bool) -> Result<()> {
    let sub =
        unsafe { t.GetGUID(&MF_MT_SUBTYPE) }.map_err(|_| anyhow!("the stream has no codec"))?;
    let base = sub.data2 == 0x0000
        && sub.data3 == 0x0010
        && sub.data4 == [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71];
    let ok = base
        && if video {
            crate::sniff::video_codec_allowed(sub.data1)
        } else {
            crate::sniff::audio_codec_allowed(sub.data1)
        };
    if ok {
        Ok(())
    } else {
        Err(anyhow!(
            "a {} codec this player does not decode ({sub:?})",
            if video { "video" } else { "sound" }
        ))
    }
}

fn major(t: &IMFMediaType) -> Option<GUID> {
    unsafe { t.GetGUID(&MF_MT_MAJOR_TYPE).ok() }
}

fn split(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

fn join(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// An even size inside `max` with the picture's shape (scaled down only)
pub fn fit(natural: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let (w, h) = (natural.0.max(1) as f64, natural.1.max(1) as f64);
    let (mw, mh) = (max.0.max(2) as f64, max.1.max(2) as f64);
    let s = (mw / w).min(mh / h).min(1.0);
    let even = |v: f64| ((v.round() as u32).max(2) + 1) & !1;
    (even(w * s), even(h * s))
}

impl Reader {
    /// Open a local file (or anything Media Foundation opens by URL).
    /// `video` / `audio`: which streams this reader decodes (a player uses
    /// one reader for each, so the file's interleaving never couples them); `hardware`: try the graphics card;
    /// `speakers`: the (rate, channels) wanted for the sound;
    /// `max`: the largest size frames come out at.
    pub fn open(
        path: &str,
        video: bool,
        audio: bool,
        hardware: bool,
        speakers: (u32, u16),
        max: (u32, u32),
    ) -> Result<Reader> {
        Self::open_src(&Src::Path(path), video, audio, hardware, speakers, max)
    }

    /// [`Reader::open`] on a local path or a download in progress
    pub fn open_src(
        src: &Src,
        video: bool,
        audio: bool,
        hardware: bool,
        speakers: (u32, u16),
        max: (u32, u32),
    ) -> Result<Reader> {
        let (device, manager) = if hardware && video {
            match d3d() {
                Ok((d, m)) => (Some(d), Some(m)),
                Err(e) => {
                    log::info!("media: no hardware video ({e:#}), software decoding");
                    (None, None)
                }
            }
        } else {
            (None, None)
        };
        let a = attrs(4)?;
        unsafe {
            if let Some(m) = &manager {
                a.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, m)?;
                a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            }
            // colour conversion and resizing (on the card with a device)
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        }
        // (secfix) the container is recognised from the file's own first
        // bytes and only a listed one is opened (crate::sniff); its
        // extension is the only hint Media Foundation gets, and the content
        // must match it (no fallback to whatever parser claims the bytes)
        let mut head = [0u8; crate::sniff::HEAD];
        let got = match src {
            Src::Path(path) => {
                use std::io::Read as _;
                let mut f = std::fs::File::open(path).context("open")?;
                let mut n = 0;
                while n < head.len() {
                    match f.read(&mut head[n..]).context("open")? {
                        0 => break,
                        k => n += k,
                    }
                }
                n
            }
            Src::Stream(dl) => {
                let stop = std::sync::atomic::AtomicBool::new(false);
                dl.inner.read_at(0, &mut head, &stop).context("open")?
            }
        };
        let container = crate::sniff::container(&head[..got])
            .ok_or_else(|| anyhow!("not a media file this player opens"))?;
        let hint = HSTRING::from(format!("media.{}", container.extension()));
        let mut guard = StreamGuard(None);
        let reader = unsafe {
            let bs: IMFByteStream = match src {
                Src::Path(path) => MFCreateFile(
                    MF_ACCESSMODE_READ,
                    MF_OPENMODE_FAIL_IF_NOT_EXIST,
                    MF_FILEFLAGS_NONE,
                    &HSTRING::from(*path),
                )
                .context("open")?,
                // our byte stream over the download
                Src::Stream(dl) => crate::stream::ByteStream::new(dl.inner.clone()),
            };
            guard.0 = Some(bs.clone());
            let resolver = MFCreateSourceResolver()?;
            let mut kind = MF_OBJECT_INVALID;
            let mut obj = None;
            resolver
                .CreateObjectFromByteStream(
                    &bs,
                    &hint,
                    MF_RESOLUTION_MEDIASOURCE.0 as u32,
                    None,
                    &mut kind,
                    &mut obj,
                )
                .context("open")?;
            let source: IMFMediaSource = obj.ok_or_else(|| anyhow!("no source"))?.cast()?;
            MFCreateSourceReaderFromMediaSource(&source, &a).context("open")?
        };
        let mut r = Reader {
            _stream: guard,
            reader,
            hardware: manager.is_some(),
            _manager: manager,
            _device: device,
            video_stream: None,
            audio_stream: None,
            video_on: video,
            video_done: true,
            audio_done: true,
            natural: None,
            out: (0, 0),
            audio_format: None,
            duration: 0.0,
        };
        unsafe {
            let _ = r
                .reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            for i in 0..32u32 {
                let Ok(t) = r.reader.GetNativeMediaType(i, 0) else {
                    break;
                };
                match major(&t) {
                    Some(g) if g == MFMediaType_Video && r.video_stream.is_none() => {
                        // (secfix) a listed codec within the size caps only,
                        // checked before any decoder is made
                        check_codec(&t, true)?;
                        r.video_stream = Some(i);
                        r.natural = t.GetUINT64(&MF_MT_FRAME_SIZE).ok().map(split);
                        if let Some(size) = r.natural
                            && !crate::sniff::size_allowed(size)
                        {
                            return Err(anyhow!(
                                "the picture is too large ({}x{})",
                                size.0,
                                size.1
                            ));
                        }
                    }
                    Some(g) if g == MFMediaType_Audio && r.audio_stream.is_none() => {
                        check_codec(&t, false)?;
                        r.audio_stream = Some(i)
                    }
                    _ => {}
                }
            }
            if r.video_stream.is_none() && r.audio_stream.is_none() {
                return Err(anyhow!("no audio or video in the file"));
            }
            if let Ok(v) = r
                .reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            {
                let seconds = v.Anonymous.Anonymous.Anonymous.uhVal as f64 / 1e7;
                if !crate::sniff::duration_allowed(seconds) {
                    return Err(anyhow!("the file says it lasts too long"));
                }
            }
            r.video_on = video && r.video_stream.is_some();
            if let (Some(i), true) = (r.video_stream, video) {
                r.reader.SetStreamSelection(i, true)?;
                let size = fit(r.natural.unwrap_or((640, 360)), max);
                r.set_video_size(size).context("video output")?;
                r.video_done = false;
            }
            if let (Some(i), true) = (r.audio_stream, audio) {
                r.reader.SetStreamSelection(i, true)?;
                r.audio_format = Some(r.set_audio(i, speakers).context("audio output")?);
                r.audio_done = false;
            }
            if let Ok(v) = r
                .reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            {
                r.duration = v.Anonymous.Anonymous.Anonymous.uhVal as f64 / 1e7;
            }
        }
        Ok(r)
    }

    /// Every selected stream read to its end
    pub fn done(&self) -> bool {
        self.video_done && self.audio_done
    }

    pub fn has_video(&self) -> bool {
        self.video_stream.is_some()
    }

    pub fn has_audio(&self) -> bool {
        self.audio_stream.is_some()
    }

    fn set_audio(&self, i: u32, (rate, channels): (u32, u16)) -> Result<(u32, u16)> {
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels as u32)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)?;
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4 * channels as u32)?;
            t.SetUINT32(
                &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                4 * channels as u32 * rate,
            )?;
            if self.reader.SetCurrentMediaType(i, None, &t).is_err() {
                // the file's own rate and channels, as float
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
                self.reader.SetCurrentMediaType(i, None, &t)?;
            }
            let now = self.reader.GetCurrentMediaType(i)?;
            Ok((
                now.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?,
                now.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as u16,
            ))
        }
    }

    /// Frames from now on at this size (even, at most the natural size)
    pub fn set_video_size(&mut self, size: (u32, u32)) -> Result<()> {
        let Some(i) = self.video_stream else {
            return Ok(());
        };
        if size == self.out {
            return Ok(());
        }
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, join(size.0, size.1))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, join(1, 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            self.reader.SetCurrentMediaType(i, None, &t)?;
            self.read_out_size();
        }
        Ok(())
    }

    fn read_out_size(&mut self) {
        if let Some(i) = self.video_stream
            && let Ok(t) = unsafe { self.reader.GetCurrentMediaType(i) }
            && let Ok(s) = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }
        {
            self.out = split(s);
        }
    }

    pub fn video_on(&self) -> bool {
        self.video_on && self.video_stream.is_some()
    }

    pub fn seek(&mut self, secs: f64) -> Result<()> {
        let mut v = PROPVARIANT::default();
        unsafe {
            (*v.Anonymous.Anonymous).vt = VT_I8;
            (*v.Anonymous.Anonymous).Anonymous.hVal = (secs.max(0.0) * 1e7) as i64;
            self.reader.SetCurrentPosition(&GUID::zeroed(), &v)?;
        }
        self.video_done = !self.video_on();
        self.audio_done = self.audio_format.is_none();
        Ok(())
    }

    /// The next sample of any stream, in file order (blocks while decoding)
    pub fn read(&mut self) -> Result<Read> {
        if self.video_done && self.audio_done {
            return Ok(Read::End);
        }
        let (mut idx, mut flags, mut ts) = (0u32, 0u32, 0i64);
        let mut sample: Option<IMFSample> = None;
        unsafe {
            self.reader.ReadSample(
                MF_SOURCE_READER_ANY_STREAM.0 as u32,
                0,
                Some(&mut idx),
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut sample),
            )?;
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(anyhow!("decoding failed"));
        }
        let video = Some(idx) == self.video_stream;
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 && video {
            self.read_out_size();
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if video {
                self.video_done = true;
            } else {
                self.audio_done = true;
            }
        }
        let pts = ts as f64 / 1e7;
        Ok(match sample {
            Some(sample) if video => Read::Video { pts, sample },
            Some(sample) if Some(idx) == self.audio_stream => Read::Audio { pts, sample },
            _ if self.video_done && self.audio_done => Read::End,
            _ => Read::Nothing,
        })
    }
}

/// Copy a picture out as packed BGRA (`out` reused, opaque alpha)
pub fn copy_video(sample: &IMFSample, size: (u32, u32), out: &mut Vec<u8>) -> Result<()> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let row = w * 4;
    out.resize(row * h, 0);
    unsafe {
        let buffer = sample.GetBufferByIndex(0)?;
        // (secfix) the 2D lock that also says where the buffer ends: every
        // row copied must lie inside it (a stale size never over-reads)
        if let Ok(b2) = buffer.cast::<IMF2DBuffer2>() {
            let mut p: *mut u8 = std::ptr::null_mut();
            let mut pitch = 0i32;
            let mut start: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            b2.Lock2DSize(
                MF2DBuffer_LockFlags_Read,
                &mut p,
                &mut pitch,
                &mut start,
                &mut len,
            )?;
            if !p.is_null() && !start.is_null() {
                let (first, end) = (p as isize - start as isize, len as isize);
                let inside = |y: usize| {
                    let at = first + y as isize * pitch as isize;
                    at >= 0 && at + row as isize <= end
                };
                if h > 0 && (pitch.unsigned_abs() as usize) >= row && inside(0) && inside(h - 1) {
                    for y in 0..h {
                        let src = p.offset(y as isize * pitch as isize);
                        std::ptr::copy_nonoverlapping(src, out.as_mut_ptr().add(y * row), row);
                    }
                } else {
                    log::warn!("media: a picture larger than its buffer; skipped");
                }
            }
            let _ = b2.Unlock2D();
        } else {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let mut p: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            buffer.Lock(&mut p, None, Some(&mut len))?;
            if !p.is_null() {
                let n = (len as usize).min(out.len());
                std::ptr::copy_nonoverlapping(p, out.as_mut_ptr(), n);
            }
            let _ = buffer.Unlock();
        }
    }
    // RGB32 leaves the fourth byte undefined (often 0: see-through)
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Ok(())
}

/// Append a sample's float PCM to `out`
pub fn copy_audio(sample: &IMFSample, out: &mut Vec<f32>) -> Result<()> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut len = 0u32;
        buffer.Lock(&mut p, None, Some(&mut len))?;
        if !p.is_null() {
            let n = len as usize / 4;
            let floats = std::slice::from_raw_parts(p as *const f32, n);
            out.extend_from_slice(floats);
        }
        let _ = buffer.Unlock();
    }
    Ok(())
}

/// Sample duration in seconds (0 when unknown)
pub fn sample_duration(sample: &IMFSample) -> f64 {
    unsafe {
        sample
            .GetSampleDuration()
            .map(|d| d as f64 / 1e7)
            .unwrap_or(0.0)
    }
}

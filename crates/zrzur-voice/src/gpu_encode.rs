//! H.264 made by the graphics card (Media Foundation's hardware encoders:
//! NVENC, AMD's and Intel's), so a screen share does not take the processor
//! away from the game. webrtc-sys builds no hardware encoder on Windows; the
//! pictures made here go into the call already compressed.
//!
//! One thread owns an [`Encoder`]. Anything that fails is an error the caller
//! answers with the software encoder.

use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface, PWSTR};

/// One compressed picture (Annex B; a key frame carries its SPS and PPS)
pub struct Packet {
    pub data: Vec<u8>,
    pub key: bool,
    pub timestamp_us: i64,
}

/// Media Foundation for this thread, and back when done
struct Session;

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: pairs the start in `Encoder::new`, on the same thread
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub struct Encoder {
    activate: IMFActivate,
    transform: IMFTransform,
    events: IMFMediaEventGenerator,
    codec: ICodecAPI,
    pub name: String,
    width: u32,
    height: u32,
    fps: u32,
    /// Pictures the card is ready to take
    wanted: u32,
    /// The encoder brings its own output samples
    own_samples: bool,
    output_size: u32,
    /// SPS and PPS, for encoders that leave them out of a key frame
    header: Vec<u8>,
    // last: Media Foundation goes after everything made with it
    _session: Session,
}

fn text(e: windows::core::Error) -> String {
    e.to_string()
}

fn pair(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

impl Encoder {
    /// The first hardware encoder that takes this size. Sizes must be even.
    pub fn new(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Encoder, String> {
        if width < 2 || height < 2 || width % 2 != 0 || height % 2 != 0 || fps == 0 {
            return Err("unsupported size".into());
        }
        // SAFETY: plain Media Foundation calls; every pointer handed out lives
        // through the call, the list is freed as documented
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(text(e));
            }
            let session = Session;
            // once more, for good: the driver's own threads outlive an encoder
            // for a moment, and must not find Media Foundation taken away
            // (a window that changes its size closes one and opens the next)
            static KEPT: std::sync::Once = std::sync::Once::new();
            KEPT.call_once(|| {
                let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
                // the same for COM: with the last thread that uses it gone, it
                // unloads the driver's part under threads that still run in it
                let _ = CoIncrementMTAUsage();
            });
            let input = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: MFVideoFormat_NV12,
            };
            let output = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: MFVideoFormat_H264,
            };
            let mut raw: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&input),
                Some(&output),
                &mut raw,
                &mut count,
            )
            .map_err(text)?;
            let mut found = Vec::new();
            if !raw.is_null() {
                for i in 0..count as usize {
                    found.extend(std::ptr::read(raw.add(i)));
                }
                CoTaskMemFree(Some(raw as *const _));
            }
            let mut why = "no hardware encoder".to_string();
            for activate in found {
                match open(&activate, width, height, fps, bitrate) {
                    Ok((transform, events, codec, own_samples, output_size, header)) => {
                        return Ok(Encoder {
                            name: name(&activate),
                            activate,
                            transform,
                            events,
                            codec,
                            width,
                            height,
                            fps,
                            wanted: 0,
                            own_samples,
                            output_size,
                            header,
                            _session: session,
                        });
                    }
                    Err(e) => {
                        why = format!("{}: {e}", name(&activate));
                        let _ = activate.ShutdownObject();
                    }
                }
            }
            Err(why)
        }
    }

    /// The next picture is a whole one (someone joined, or lost packets)
    pub fn key_frame(&self) {
        let _ = set(&self.codec, &CODECAPI_AVEncVideoForceKeyFrame, 1);
    }

    /// The connection takes more or less now
    pub fn set_bitrate(&self, bitrate: u32) -> bool {
        let _ = set(
            &self.codec,
            &CODECAPI_AVEncCommonBufferSize,
            buffer(bitrate),
        );
        set(&self.codec, &CODECAPI_AVEncCommonMeanBitRate, bitrate).is_ok()
    }

    /// One NV12 picture in (tightly packed), and what is ready out
    pub fn encode(&mut self, nv12: &[u8], timestamp_us: i64) -> Result<Vec<Packet>, String> {
        let size = self.width as usize * self.height as usize * 3 / 2;
        if nv12.len() != size {
            return Err("wrong picture size".into());
        }
        let mut out = Vec::new();
        // a card that takes nothing for this long hangs: the caller goes on in software
        let limit = Instant::now() + Duration::from_millis(500);
        while self.wanted == 0 {
            self.pump(&mut out)?;
            if self.wanted == 0 {
                if Instant::now() > limit {
                    return Err("the graphics card stopped answering".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        // SAFETY: the buffer is locked for exactly the bytes copied into it
        unsafe {
            let buffer = MFCreateMemoryBuffer(size as u32).map_err(text)?;
            let mut at = std::ptr::null_mut();
            buffer.Lock(&mut at, None, None).map_err(text)?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), at, size);
            buffer.Unlock().map_err(text)?;
            buffer.SetCurrentLength(size as u32).map_err(text)?;
            let sample = MFCreateSample().map_err(text)?;
            sample.AddBuffer(&buffer).map_err(text)?;
            sample.SetSampleTime(timestamp_us * 10).map_err(text)?;
            sample
                .SetSampleDuration(10_000_000 / i64::from(self.fps))
                .map_err(text)?;
            self.transform.ProcessInput(0, &sample, 0).map_err(text)?;
        }
        self.wanted -= 1;
        // the card needs a few milliseconds: wait for this picture up to half
        // a frame, a later one comes with the next call
        let before = out.len();
        let limit = Instant::now() + Duration::from_millis(u64::from(500 / self.fps).max(2));
        loop {
            self.pump(&mut out)?;
            if out.len() > before || Instant::now() > limit {
                return Ok(out);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn pump(&mut self, out: &mut Vec<Packet>) -> Result<(), String> {
        loop {
            // SAFETY: no pointers; an empty queue is an error of its own
            let event = match unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(e) => return Err(text(e)),
            };
            let kind = unsafe { event.GetType() }.map_err(text)? as i32;
            if kind == METransformNeedInput.0 {
                self.wanted += 1;
            } else if kind == METransformHaveOutput.0 {
                out.extend(self.take()?);
            } else if kind == MEError.0 {
                return Err("the graphics card reported an error".into());
            }
        }
    }

    fn take(&mut self) -> Result<Option<Packet>, String> {
        // SAFETY: the sample and the events the call may leave in the struct
        // are taken out again and released
        unsafe {
            let sample = if self.own_samples {
                None
            } else {
                let sample = MFCreateSample().map_err(text)?;
                sample
                    .AddBuffer(&MFCreateMemoryBuffer(self.output_size.max(1 << 20)).map_err(text)?)
                    .map_err(text)?;
                Some(sample)
            };
            let mut data = [MFT_OUTPUT_DATA_BUFFER {
                pSample: ManuallyDrop::new(sample),
                ..Default::default()
            }];
            let mut status = 0u32;
            let result = self.transform.ProcessOutput(0, &mut data, &mut status);
            let sample = ManuallyDrop::take(&mut data[0].pSample);
            drop(ManuallyDrop::take(&mut data[0].pEvents));
            match result {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let kind = self.transform.GetOutputAvailableType(0, 0).map_err(text)?;
                    self.transform.SetOutputType(0, &kind, 0).map_err(text)?;
                    self.header = header(&kind);
                    return Ok(None);
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) => return Err(text(e)),
            }
            let Some(sample) = sample else {
                return Ok(None);
            };
            let buffer = sample.ConvertToContiguousBuffer().map_err(text)?;
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut at, None, Some(&mut len)).map_err(text)?;
            let mut bytes = std::slice::from_raw_parts(at, len as usize).to_vec();
            buffer.Unlock().map_err(text)?;
            let (idr, sps) = kinds(&bytes);
            if idr && !sps && !self.header.is_empty() {
                let mut whole = self.header.clone();
                whole.append(&mut bytes);
                bytes = whole;
            }
            let timestamp_us = sample.GetSampleTime().map_err(text)? / 10;
            Ok(Some(Packet {
                data: bytes,
                key: idr,
                timestamp_us,
            }))
        }
    }
}

impl Encoder {
    /// The pictures still on the card are finished (or half a second is over)
    fn drain(&mut self) -> Result<(), String> {
        // SAFETY: no pointers
        unsafe { self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0) }.map_err(text)?;
        let limit = Instant::now() + Duration::from_millis(500);
        while Instant::now() < limit {
            // SAFETY: no pointers; an empty queue is an error of its own
            let event = match unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(e) => return Err(text(e)),
            };
            let kind = unsafe { event.GetType() }.map_err(text)? as i32;
            if kind == METransformDrainComplete.0 || kind == MEError.0 {
                break;
            } else if kind == METransformHaveOutput.0 {
                self.take()?;
            }
        }
        Ok(())
    }
}

/// How long a closed encoder stays in memory. NVIDIA's (nvEncMFTH264x.dll)
/// leaves work with Media Foundation's threads that nobody waits for, and
/// that still takes a lock of the encoder: freed at once, the whole program
/// goes down with it (examples/encoder_stress.rs, on a busy computer).
const REST: Duration = Duration::from_secs(1);

/// What is left of a closed encoder
struct Rest {
    _activate: IMFActivate,
    _transform: IMFTransform,
    _events: IMFMediaEventGenerator,
    _codec: ICodecAPI,
}

// SAFETY: only released on the other thread; made in the multithreaded
// apartment, which `KEPT` holds open for good
unsafe impl Send for Rest {}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: the transform is ours and used by this thread only
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            if let Err(why) = self.drain() {
                log::debug!("screen share: the last pictures: {why}");
            }
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
            let _ = self.activate.ShutdownObject();
        }
        let rest = Rest {
            _activate: self.activate.clone(),
            _transform: self.transform.clone(),
            _events: self.events.clone(),
            _codec: self.codec.clone(),
        };
        // no thread to be had: better a little memory lost than a crash
        let rest = ManuallyDrop::new(rest);
        let _ = std::thread::Builder::new()
            .name("share-gpu-rest".into())
            .spawn(move || {
                let mut rest = rest;
                std::thread::sleep(REST);
                // SAFETY: once, and nobody uses it afterwards
                unsafe { ManuallyDrop::drop(&mut rest) };
            });
    }
}

/// Does a compressed picture hold an IDR slice, and an SPS?
pub fn kinds(data: &[u8]) -> (bool, bool) {
    let (mut idr, mut sps) = (false, false);
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            match data[i + 3] & 0x1f {
                5 => idr = true,
                7 => sps = true,
                _ => {}
            }
            // nothing after the first slice changes the answer
            if matches!(data[i + 3] & 0x1f, 1 | 5) {
                break;
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    (idr, sps)
}

/// How much may gather before it goes out, in bits: a thirtieth of a second.
/// With more, a lower bitrate took hold only after four seconds (measured on
/// an RTX 3060: 5.8, 5.1, 4.4, 3.9 Mbit/s after 3 were asked for; with this
/// 4.6, then 3.2), and a slow connection would have stuttered as long.
fn buffer(bitrate: u32) -> u32 {
    bitrate / 30
}

fn set(codec: &ICodecAPI, what: &GUID, value: u32) -> windows::core::Result<()> {
    let value = VARIANT::from(value);
    // SAFETY: the value lives through the call
    unsafe { codec.SetValue(what, &value) }
}

fn name(activate: &IMFActivate) -> String {
    let (mut name, mut len) = (PWSTR::null(), 0u32);
    // SAFETY: the string is ours to free once read
    unsafe {
        if activate
            .GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut name, &mut len)
            .is_err()
        {
            return "encoder".into();
        }
        let text = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as *const _));
        text
    }
}

fn header(kind: &IMFMediaType) -> Vec<u8> {
    // SAFETY: the buffer has the size the type says
    unsafe {
        let Ok(size) = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else {
            return Vec::new();
        };
        let mut out = vec![0u8; size as usize];
        match kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut out, None) {
            Ok(()) => out,
            Err(_) => Vec::new(),
        }
    }
}

type Opened = (
    IMFTransform,
    IMFMediaEventGenerator,
    ICodecAPI,
    bool,
    u32,
    Vec<u8>,
);

/// SAFETY: Media Foundation runs on this thread
unsafe fn open(
    activate: &IMFActivate,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
) -> windows::core::Result<Opened> {
    unsafe {
        let transform: IMFTransform = activate.ActivateObject()?;
        // hardware transforms work by events and say so first
        transform
            .GetAttributes()?
            .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        let codec: ICodecAPI = transform.cast()?;
        let video = |subtype: &GUID| -> windows::core::Result<IMFMediaType> {
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
            kind.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
            kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            // BT.709, limited range: what viewers read H.264 with
            kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            Ok(kind)
        };
        // before the types, as some encoders read them only then; one that
        // does not know a setting works without it
        let _ = set(
            &codec,
            &CODECAPI_AVEncCommonRateControlMode,
            eAVEncCommonRateControlMode_CBR.0 as u32,
        );
        let _ = set(&codec, &CODECAPI_AVEncCommonMeanBitRate, bitrate);
        let _ = set(&codec, &CODECAPI_AVEncCommonBufferSize, buffer(bitrate));
        let _ = set(&codec, &CODECAPI_AVEncMPVDefaultBPictureCount, 0);
        // whole pictures on request only: a regular one makes the picture pump
        let _ = set(&codec, &CODECAPI_AVEncMPVGOPSize, fps * 60);
        let low = VARIANT::from(true);
        let _ = codec.SetValue(&CODECAPI_AVLowLatencyMode, &low);
        let output = video(&MFVideoFormat_H264)?;
        output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        // every browser and phone decodes this one
        output.SetUINT32(
            &MF_MT_MPEG2_PROFILE,
            eAVEncH264VProfile_ConstrainedBase.0 as u32,
        )?;
        transform.SetOutputType(0, &output, 0)?;
        transform.SetInputType(0, &video(&MFVideoFormat_NV12)?, 0)?;
        let info = transform.GetOutputStreamInfo(0)?;
        let own = info.dwFlags
            & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                as u32
            != 0;
        let header = transform
            .GetOutputCurrentType(0)
            .map(|k| header(&k))
            .unwrap_or_default();
        let events: IMFMediaEventGenerator = transform.cast()?;
        transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)?;
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        Ok((transform, events, codec, own, info.cbSize, header))
    }
}

#[cfg(test)]
mod tests {
    use super::kinds;

    #[test]
    fn a_key_frame_is_told_from_the_others() {
        let sps = [0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3, 4];
        assert_eq!(kinds(&sps), (true, true));
        assert_eq!(kinds(&[0, 0, 0, 1, 0x65, 3, 4]), (true, false));
        // an access unit delimiter first, as NVIDIA writes it
        assert_eq!(
            kinds(&[0, 0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x41, 9]),
            (false, false)
        );
        assert_eq!(kinds(&[]), (false, false));
        assert_eq!(kinds(&[0, 0, 1]), (false, false));
    }
}

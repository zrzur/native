//! Voice messages as the web records them: Opus in Ogg
//! (`voice.ts` `FORMATS`: `audio/ogg;codecs=opus`, 48 kbit/s), saved as
//! `voice-message-<ms>.ogg` so every client shows a voice note.
//!
//! The Opus encoder is libopus inside the WebRTC library the voice crate
//! already links (`webrtc-sys`, static `webrtc.lib`): only its C entry
//! points are declared here, nothing new is linked. The Ogg pages
//! (RFC 3533) and the Opus headers (RFC 7845) are written by hand.

use std::os::raw::{c_int, c_uchar};

#[repr(C)]
struct OpusEncoder {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn opus_encoder_create(
        fs: i32,
        channels: c_int,
        application: c_int,
        error: *mut c_int,
    ) -> *mut OpusEncoder;
    fn opus_encode(
        st: *mut OpusEncoder,
        pcm: *const i16,
        frame_size: c_int,
        data: *mut c_uchar,
        max: i32,
    ) -> i32;
    fn opus_encoder_ctl(st: *mut OpusEncoder, request: c_int, ...) -> c_int;
    fn opus_encoder_destroy(st: *mut OpusEncoder);
}

const OPUS_APPLICATION_VOIP: c_int = 2048;
const OPUS_SET_BITRATE_REQUEST: c_int = 4002;
const OPUS_GET_LOOKAHEAD_REQUEST: c_int = 4027;
/// 48 kHz, as the voice crate's microphone frames
const RATE: u32 = 48_000;
/// 20 ms
const FRAME: usize = 960;
/// `audioBitsPerSecond: 48_000`
const BITRATE: i32 = 48_000;

/// Mono 48 kHz samples to an Ogg Opus file.
pub fn encode(samples: &[i16]) -> Result<Vec<u8>, String> {
    let mut error: c_int = 0;
    let enc = unsafe { opus_encoder_create(RATE as i32, 1, OPUS_APPLICATION_VOIP, &mut error) };
    if enc.is_null() || error != 0 {
        return Err(format!("opus encoder: {error}"));
    }
    let mut lookahead: i32 = 312;
    unsafe {
        opus_encoder_ctl(enc, OPUS_SET_BITRATE_REQUEST, BITRATE);
        opus_encoder_ctl(enc, OPUS_GET_LOOKAHEAD_REQUEST, &mut lookahead as *mut i32);
    }
    let pre_skip = lookahead.clamp(0, 65535) as u16;
    let serial: u32 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() ^ d.as_secs() as u32)
        .unwrap_or(0x5a5a_5a5a);
    let mut ogg = OggWriter::new(serial);

    // OpusHead (RFC 7845 5.1)
    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1); // version
    head.push(1); // channels
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&RATE.to_le_bytes()); // input rate
    head.extend_from_slice(&0i16.to_le_bytes()); // gain
    head.push(0); // mapping family
    ogg.page(&[&head], 0, 0x02);
    // OpusTags (5.2)
    let vendor = b"Zrzur";
    let mut tags = Vec::new();
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&0u32.to_le_bytes());
    ogg.page(&[&tags], 0, 0);

    // audio: 50 packets (1 s) a page
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut granule: u64 = pre_skip as u64;
    let total = samples.len();
    let mut buf = [0u8; 4000];
    let mut frame = [0i16; FRAME];
    let mut at = 0;
    let mut result = Ok(());
    // (lane media) the encoder holds back `pre_skip` samples: silent frames
    // follow the sound until it is all out, else its last ~6.5 ms were lost
    // and the file was shorter than its own end position says
    let end = if total == 0 {
        0
    } else {
        total + pre_skip as usize
    };
    while at < end {
        let n = total.saturating_sub(at).min(FRAME);
        if n > 0 {
            frame[..n].copy_from_slice(&samples[at..at + n]);
        }
        frame[n..].fill(0);
        let len = unsafe {
            opus_encode(
                enc,
                frame.as_ptr(),
                FRAME as c_int,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        if len < 0 {
            result = Err(format!("opus encode: {len}"));
            break;
        }
        packets.push(buf[..len as usize].to_vec());
        at += FRAME;
        // the last page ends at the real end (RFC 7845 4.4)
        granule = pre_skip as u64 + at.min(total) as u64;
        let last = at >= end;
        if packets.len() == 50 || last {
            let refs: Vec<&[u8]> = packets.iter().map(|p| p.as_slice()).collect();
            ogg.page(&refs, granule, if last { 0x04 } else { 0 });
            packets.clear();
        }
    }
    unsafe { opus_encoder_destroy(enc) };
    result?;
    if total == 0 {
        ogg.page(&[], granule, 0x04);
    }
    Ok(ogg.out)
}

struct OggWriter {
    out: Vec<u8>,
    serial: u32,
    sequence: u32,
}

impl OggWriter {
    fn new(serial: u32) -> Self {
        Self {
            out: Vec::new(),
            serial,
            sequence: 0,
        }
    }

    /// One page holding whole `packets` (each under 255 × 255 bytes, fewer
    /// than 255 lacing values in all: Opus voice packets are ~120 bytes).
    fn page(&mut self, packets: &[&[u8]], granule: u64, flags: u8) {
        let mut lacing = Vec::new();
        for p in packets {
            let mut left = p.len();
            while left >= 255 {
                lacing.push(255u8);
                left -= 255;
            }
            lacing.push(left as u8);
        }
        let start = self.out.len();
        self.out.extend_from_slice(b"OggS");
        self.out.push(0); // version
        self.out.push(flags);
        self.out.extend_from_slice(&granule.to_le_bytes());
        self.out.extend_from_slice(&self.serial.to_le_bytes());
        self.out.extend_from_slice(&self.sequence.to_le_bytes());
        self.out.extend_from_slice(&0u32.to_le_bytes()); // CRC, filled below
        self.out.push(lacing.len() as u8);
        self.out.extend_from_slice(&lacing);
        for p in packets {
            self.out.extend_from_slice(p);
        }
        let crc = crc32(&self.out[start..]);
        self.out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
        self.sequence += 1;
    }
}

/// Ogg's CRC-32 (polynomial 0x04c11db7, no reflection, start 0)
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04c1_1db7
            } else {
                crc << 1
            };
        }
    }
    crc
}

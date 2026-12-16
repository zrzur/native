//! (lane media) Opus voice notes without the system's decoders.
//!
//! Voice messages are Opus: in Ogg (`voice-message-<ms>.ogg`, what the
//! native recorder and Firefox write) or in WebM (Chrome's MediaRecorder).
//! Windows' Media Foundation has no Ogg reader and no WebM reader unless the
//! Store's "Web Media Extensions" are installed, so every voice note failed
//! there with MF_E_UNSUPPORTED_BYTESTREAM_TYPE (0xC00D36C4): 0:00 and
//! "Try again". Here the two containers are read by hand (RFC 3533 / 7845,
//! the Matroska elements an audio track needs) and the packets are decoded
//! by libopus, which the app already links inside the WebRTC library of
//! the voice crate (feature `libopus`; nothing new is shipped).
//!
//! All input is untrusted: every read is bounds-checked, nothing panics, and
//! a file decodes to at most [`MAX_SECONDS`] of sound.

use anyhow::{Result, anyhow, bail};

/// Opus always decodes at 48 kHz
pub const RATE: u32 = 48_000;
/// Longest sound decoded (20 minutes; voice notes stop at 5)
pub const MAX_SECONDS: usize = 20 * 60;

/// What the containers give the decoder
#[derive(Debug, Default)]
pub struct Packets {
    pub channels: u8,
    /// samples (at 48 kHz) to drop at the start
    pub pre_skip: u64,
    /// output gain in dB (Q7.8 in OpusHead)
    pub gain_db: f32,
    pub packets: Vec<Vec<u8>>,
    /// Ogg: the last granule position (end of the sound incl. pre-skip)
    pub end_granule: Option<u64>,
}

/// Is this an Ogg or Matroska/WebM file (by its first bytes)?
pub fn is_candidate(head: &[u8]) -> bool {
    head.starts_with(b"OggS") || head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
}

fn parse_head(head: &[u8], p: &mut Packets) -> Result<()> {
    if head.len() < 19 || !head.starts_with(b"OpusHead") {
        bail!("no OpusHead");
    }
    let channels = head[9];
    let family = head[18];
    if channels == 0 || channels > 2 || family > 1 {
        bail!("opus: {channels} channels, mapping {family} not supported");
    }
    p.channels = channels;
    p.pre_skip = u16::from_le_bytes([head[10], head[11]]) as u64;
    p.gain_db = i16::from_le_bytes([head[16], head[17]]) as f32 / 256.0;
    Ok(())
}

// ------------------------------------------------------------------ Ogg

/// The packets of the first Opus stream in an Ogg file.
pub fn ogg_packets(data: &[u8]) -> Result<Packets> {
    let mut p = Packets::default();
    let mut serial: Option<u32> = None;
    let mut partial: Vec<u8> = Vec::new();
    let mut seen_head = false;
    let mut seen_tags = false;
    let mut pos = 0usize;
    while pos + 27 <= data.len() {
        if &data[pos..pos + 4] != b"OggS" {
            // lost sync: look for the next page
            match data[pos + 1..].windows(4).position(|w| w == b"OggS") {
                Some(i) => {
                    pos += 1 + i;
                    continue;
                }
                None => break,
            }
        }
        let flags = data[pos + 5];
        let granule = u64::from_le_bytes(data[pos + 6..pos + 14].try_into().unwrap_or([0; 8]));
        let page_serial = u32::from_le_bytes(data[pos + 14..pos + 18].try_into().unwrap_or([0; 4]));
        let segs = data[pos + 26] as usize;
        let table = data
            .get(pos + 27..pos + 27 + segs)
            .ok_or_else(|| anyhow!("ogg: page cut short"))?;
        let body_len: usize = table.iter().map(|&b| b as usize).sum();
        let body_at = pos + 27 + segs;
        let body = data
            .get(body_at..body_at + body_len)
            .ok_or_else(|| anyhow!("ogg: page cut short"))?;
        pos = body_at + body_len;

        // the first stream whose first packet is OpusHead
        if serial.is_none() {
            if flags & 0x02 != 0 && body.starts_with(b"OpusHead") {
                serial = Some(page_serial);
            } else {
                continue;
            }
        }
        if Some(page_serial) != serial {
            continue;
        }
        if flags & 0x01 == 0 {
            // not a continued packet: anything half-built is dropped
            partial.clear();
        }
        let mut at = 0usize;
        for &lace in table {
            let l = lace as usize;
            partial.extend_from_slice(&body[at..at + l]);
            at += l;
            if lace < 255 {
                let packet = std::mem::take(&mut partial);
                if !seen_head {
                    parse_head(&packet, &mut p)?;
                    seen_head = true;
                } else if !seen_tags {
                    seen_tags = true;
                } else if !packet.is_empty() {
                    p.packets.push(packet);
                }
            }
            if partial.len() > 1 << 20 {
                bail!("ogg: packet too large");
            }
        }
        if seen_tags && granule != u64::MAX {
            p.end_granule = Some(granule);
        }
        if flags & 0x04 != 0 {
            break;
        }
    }
    if !seen_head {
        bail!("ogg: no Opus stream");
    }
    Ok(p)
}

// ------------------------------------------------------------- Matroska

const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const CLUSTER: u32 = 0x1F43_B675;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const AUDIO: u32 = 0xE1;
const CHANNELS: u32 = 0x9F;

/// An element ID (marker bits kept) and its length in bytes
fn read_id(d: &[u8], at: usize) -> Option<(u32, usize)> {
    let b = *d.get(at)?;
    let len = b.leading_zeros() as usize + 1;
    if len > 4 {
        return None;
    }
    let mut v = 0u32;
    for i in 0..len {
        v = (v << 8) | *d.get(at + i)? as u32;
    }
    Some((v, len))
}

/// A size (marker removed; `None` inside = unknown size) and its length
fn read_size(d: &[u8], at: usize) -> Option<(Option<u64>, usize)> {
    let b = *d.get(at)?;
    let len = b.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let mut v = (b as u64) & (0xFF >> len);
    let mut all_ones = v == (0xFF >> len) as u64;
    for i in 1..len {
        let x = *d.get(at + i)?;
        all_ones &= x == 0xFF;
        v = (v << 8) | x as u64;
    }
    Some((if all_ones { None } else { Some(v) }, len))
}

fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0u64, |v, &x| (v << 8) | x as u64)
}

/// The packets of the first Opus track of a WebM/Matroska file. Chrome's
/// recorder writes the segment and its clusters with unknown sizes and no
/// duration, so the file is read as one flat run of elements: a master
/// element is entered (its children follow it), anything else is skipped.
pub fn webm_packets(data: &[u8]) -> Result<Packets> {
    let mut p = Packets::default();
    let mut opus_track: Option<u64> = None;
    // the track being read inside TrackEntry: (number, codec, private, channels)
    let mut entry: (Option<u64>, Vec<u8>, Vec<u8>, u8) = (None, Vec::new(), Vec::new(), 0);
    let mut entry_end = usize::MAX;
    let mut pos = 0usize;
    let finish_entry = |entry: &mut (Option<u64>, Vec<u8>, Vec<u8>, u8),
                        opus_track: &mut Option<u64>,
                        p: &mut Packets|
     -> Result<()> {
        if opus_track.is_none() && entry.1 == b"A_OPUS" {
            if let Some(n) = entry.0 {
                parse_head(&entry.2, p)?;
                if entry.3 != 0 && entry.3 != p.channels {
                    log::debug!("webm: Channels {} vs OpusHead {}", entry.3, p.channels);
                }
                *opus_track = Some(n);
            }
        }
        *entry = (None, Vec::new(), Vec::new(), 0);
        Ok(())
    };
    while pos < data.len() {
        if pos >= entry_end {
            finish_entry(&mut entry, &mut opus_track, &mut p)?;
            entry_end = usize::MAX;
        }
        let Some((id, il)) = read_id(data, pos) else { break };
        let Some((size, sl)) = read_size(data, pos + il) else { break };
        let body = pos + il + sl;
        match id {
            0x1A45_DFA3 => {
                // EBML header: skip it
                let Some(s) = size else { bail!("webm: bad header") };
                pos = body.saturating_add(s as usize);
            }
            SEGMENT | TRACKS | CLUSTER | BLOCK_GROUP | AUDIO => pos = body,
            TRACK_ENTRY => {
                if entry_end != usize::MAX {
                    finish_entry(&mut entry, &mut opus_track, &mut p)?;
                }
                entry_end = size.map(|s| body.saturating_add(s as usize)).unwrap_or(usize::MAX);
                pos = body;
            }
            _ => {
                let Some(s) = size else {
                    bail!("webm: unknown size of element {id:#x}");
                };
                let end = body.saturating_add(s as usize);
                let Some(bytes) = data.get(body..end) else {
                    // a recording cut at the end: keep what came before
                    break;
                };
                match id {
                    TRACK_NUMBER => entry.0 = Some(uint(bytes)),
                    CODEC_ID => entry.1 = bytes.to_vec(),
                    CODEC_PRIVATE => entry.2 = bytes.to_vec(),
                    CHANNELS => entry.3 = uint(bytes) as u8,
                    SIMPLE_BLOCK | BLOCK => {
                        if opus_track.is_none() && entry_end != usize::MAX {
                            finish_entry(&mut entry, &mut opus_track, &mut p)?;
                            entry_end = usize::MAX;
                        }
                        if let Some(track) = opus_track {
                            block(bytes, track, &mut p.packets);
                        }
                    }
                    _ => {}
                }
                pos = end;
            }
        }
    }
    if entry_end != usize::MAX {
        finish_entry(&mut entry, &mut opus_track, &mut p)?;
    }
    if opus_track.is_none() {
        bail!("webm: no Opus track");
    }
    Ok(p)
}

/// One (Simple)Block's frames for `track` (no lacing, Xiph, fixed or EBML)
fn block(b: &[u8], track: u64, out: &mut Vec<Vec<u8>>) {
    let Some((Some(n), nl)) = read_size(b, 0) else { return };
    if n != track || b.len() < nl + 3 {
        return;
    }
    let flags = b[nl + 2];
    let mut at = nl + 3;
    let lacing = (flags >> 1) & 3;
    if lacing == 0 {
        out.push(b[at..].to_vec());
        return;
    }
    let Some(&count) = b.get(at) else { return };
    let count = count as usize + 1;
    at += 1;
    let mut sizes = Vec::with_capacity(count);
    match lacing {
        1 => {
            // Xiph
            for _ in 0..count - 1 {
                let mut s = 0usize;
                loop {
                    let Some(&x) = b.get(at) else { return };
                    at += 1;
                    s += x as usize;
                    if x < 255 {
                        break;
                    }
                }
                sizes.push(s);
            }
        }
        3 => {
            // EBML: first size, then signed differences
            let Some((Some(first), l)) = read_size(b, at) else { return };
            at += l;
            let mut s = first as i64;
            sizes.push(s.max(0) as usize);
            for _ in 1..count - 1 {
                let Some((Some(raw), l)) = read_size(b, at) else { return };
                at += l;
                let bias = (1i64 << (7 * l - 1)) - 1;
                s += raw as i64 - bias;
                sizes.push(s.max(0) as usize);
            }
        }
        _ => {
            // fixed
            let each = (b.len() - at) / count;
            sizes = vec![each; count - 1];
        }
    }
    let used: usize = sizes.iter().sum();
    if at + used > b.len() {
        return;
    }
    sizes.push(b.len() - at - used);
    for s in sizes {
        out.push(b[at..at + s].to_vec());
        at += s;
    }
}

/// The packets of an Ogg or WebM Opus file.
pub fn packets(data: &[u8]) -> Result<Packets> {
    if data.starts_with(b"OggS") {
        ogg_packets(data)
    } else if data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        webm_packets(data)
    } else {
        bail!("not Ogg or WebM")
    }
}

// ------------------------------------------------------------- decoding

/// Interleaved f32 at 48 kHz and its channel count.
pub struct Pcm {
    pub samples: Vec<f32>,
    pub channels: u16,
}

impl Pcm {
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / self.channels.max(1) as f64 / RATE as f64
    }
    /// One channel (the average), for the waveform
    pub fn mono(&self) -> Vec<f32> {
        let c = self.channels.max(1) as usize;
        if c == 1 {
            return self.samples.clone();
        }
        self.samples.chunks(c).map(|f| f.iter().sum::<f32>() / c as f32).collect()
    }
}

/// Whether this build can decode Opus here
pub const fn available() -> bool {
    cfg!(feature = "libopus")
}

/// Decode an Ogg or WebM Opus file held in memory.
pub fn decode(data: &[u8]) -> Result<Pcm> {
    let p = packets(data)?;
    decode_packets(&p)
}

/// Decode an Ogg or WebM Opus file.
pub fn decode_file(path: &std::path::Path) -> Result<Pcm> {
    let meta = std::fs::metadata(path)?;
    // 20 minutes at Opus' highest rate is well under this
    if meta.len() > 64 << 20 {
        bail!("opus: file too large");
    }
    decode(&std::fs::read(path)?)
}

#[cfg(feature = "libopus")]
mod ffi {
    use std::os::raw::{c_int, c_uchar};
    #[repr(C)]
    pub struct OpusDecoder {
        _private: [u8; 0],
    }
    // libopus inside the WebRTC library the voice crate links (webrtc-sys)
    unsafe extern "C" {
        pub fn opus_decoder_create(fs: i32, channels: c_int, error: *mut c_int) -> *mut OpusDecoder;
        pub fn opus_decode_float(
            st: *mut OpusDecoder,
            data: *const c_uchar,
            len: i32,
            pcm: *mut f32,
            frame_size: c_int,
            decode_fec: c_int,
        ) -> c_int;
        pub fn opus_decoder_destroy(st: *mut OpusDecoder);
    }
}

#[cfg(feature = "libopus")]
fn decode_packets(p: &Packets) -> Result<Pcm> {
    use std::os::raw::c_int;
    let ch = p.channels.max(1) as usize;
    let mut err: c_int = 0;
    let dec = unsafe { ffi::opus_decoder_create(RATE as i32, ch as c_int, &mut err) };
    if dec.is_null() || err != 0 {
        bail!("opus decoder: {err}");
    }
    struct Guard(*mut ffi::OpusDecoder);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { ffi::opus_decoder_destroy(self.0) };
        }
    }
    let guard = Guard(dec);
    // 120 ms, the longest Opus packet
    const MAX_FRAME: usize = 5760;
    let mut buf = vec![0f32; MAX_FRAME * ch];
    let limit = MAX_SECONDS * RATE as usize * ch;
    let mut out: Vec<f32> = Vec::new();
    let mut bad = 0usize;
    for packet in &p.packets {
        if packet.len() > i32::MAX as usize {
            continue;
        }
        let n = unsafe {
            ffi::opus_decode_float(
                guard.0,
                packet.as_ptr(),
                packet.len() as i32,
                buf.as_mut_ptr(),
                MAX_FRAME as c_int,
                0,
            )
        };
        if n < 0 {
            bad += 1;
            continue;
        }
        out.extend_from_slice(&buf[..n as usize * ch]);
        if out.len() >= limit {
            out.truncate(limit);
            break;
        }
    }
    drop(guard);
    if out.is_empty() {
        bail!("opus: nothing decoded ({bad} bad packets)");
    }
    // the encoder's delay at the start, the padding at the end (Ogg)
    let skip = (p.pre_skip as usize * ch).min(out.len());
    out.drain(..skip);
    if let Some(end) = p.end_granule
        && end >= p.pre_skip
    {
        let total = ((end - p.pre_skip) as usize).saturating_mul(ch);
        if total > 0 && total < out.len() {
            out.truncate(total);
        }
    }
    if p.gain_db != 0.0 {
        let g = 10f32.powf(p.gain_db / 20.0);
        out.iter_mut().for_each(|s| *s *= g);
    }
    Ok(Pcm { samples: out, channels: ch as u16 })
}

#[cfg(not(feature = "libopus"))]
fn decode_packets(_p: &Packets) -> Result<Pcm> {
    bail!("no Opus decoder in this build")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(channels: u8, pre_skip: u16) -> Vec<u8> {
        let mut h = b"OpusHead".to_vec();
        h.push(1);
        h.push(channels);
        h.extend_from_slice(&pre_skip.to_le_bytes());
        h.extend_from_slice(&48_000u32.to_le_bytes());
        h.extend_from_slice(&0i16.to_le_bytes());
        h.push(0);
        h
    }

    fn page(out: &mut Vec<u8>, packets: &[&[u8]], granule: u64, flags: u8, seq: u32) {
        let mut lacing = Vec::new();
        for p in packets {
            let mut l = p.len();
            while l >= 255 {
                lacing.push(255u8);
                l -= 255;
            }
            lacing.push(l as u8);
        }
        out.extend_from_slice(b"OggS");
        out.push(0);
        out.push(flags);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&7u32.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.push(lacing.len() as u8);
        out.extend_from_slice(&lacing);
        for p in packets {
            out.extend_from_slice(p);
        }
    }

    #[test]
    fn ogg_as_the_recorder_writes_it() {
        let mut f = Vec::new();
        page(&mut f, &[&head(1, 312)], 0, 2, 0);
        page(&mut f, &[b"OpusTags\x05\0\0\0Zrzur\0\0\0\0"], 0, 0, 1);
        let big = vec![9u8; 300];
        page(&mut f, &[&[1, 2, 3], &big, &[4]], 312 + 2880, 0, 2);
        page(&mut f, &[&[5, 6]], 312 + 3000, 4, 3);
        let p = packets(&f).unwrap();
        assert_eq!(p.channels, 1);
        assert_eq!(p.pre_skip, 312);
        assert_eq!(p.packets.len(), 4);
        assert_eq!(p.packets[1].len(), 300);
        assert_eq!(p.end_granule, Some(3312));
    }

    #[test]
    fn ogg_garbage_is_an_error_not_a_panic() {
        assert!(packets(b"OggS\0\x02").is_err());
        let mut f = Vec::new();
        page(&mut f, &[&head(1, 0)], 0, 2, 0);
        f.truncate(f.len() - 3);
        assert!(packets(&f).is_err());
        assert!(packets(&[0x1A, 0x45, 0xDF, 0xA3, 0xFF]).is_err());
    }

    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        // 8-byte size
        v.push(0x01);
        v.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn webm_as_chrome_records_it() {
        // EBML header, then a Segment and a Cluster of unknown size
        let mut f = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
        f.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        f.extend(el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &[0x0F, 0x42, 0x40])));
        let mut entry = el(&[0xD7], &[1]);
        entry.extend(el(&[0x86], b"A_OPUS"));
        entry.extend(el(&[0x63, 0xA2], &head(2, 120)));
        entry.extend(el(&[0xE1], &el(&[0x9F], &[2])));
        f.extend(el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &entry)));
        f.extend_from_slice(&[0x1F, 0x43, 0xB6, 0x75, 0xFF]);
        f.extend(el(&[0xE7], &[0]));
        f.extend(el(&[0xA3], &[0x81, 0, 0, 0x80, 7, 7, 7]));
        f.extend(el(&[0xA3], &[0x82, 0, 0, 0x80, 1])); // another track
        f.extend(el(&[0xA0], &el(&[0xA1], &[0x81, 0, 20, 0, 8, 8])));
        let p = packets(&f).unwrap();
        assert_eq!(p.channels, 2);
        assert_eq!(p.pre_skip, 120);
        assert_eq!(p.packets, vec![vec![7, 7, 7], vec![8, 8]]);
    }

    /// A 10 s 440 Hz tone, encoded by libopus exactly as the recorder does
    /// (`voice_ogg.rs`: mono, 20 ms packets, 50 a page, last granule = the
    /// real end), in Ogg and in a Chrome-like WebM, decodes back to 10.00 s.
    /// Needs libopus at link time: see the lane media notes in WIRING-TODO.
    #[cfg(feature = "libopus")]
    #[test]
    fn ten_seconds_round_trip() {
        use std::os::raw::c_int;
        unsafe extern "C" {
            fn opus_encoder_create(fs: i32, ch: c_int, app: c_int, err: *mut c_int) -> *mut u8;
            fn opus_encode(st: *mut u8, pcm: *const i16, n: c_int, out: *mut u8, max: i32) -> i32;
            fn opus_encoder_destroy(st: *mut u8);
        }
        let total = 48_000 * 10;
        let tone: Vec<i16> = (0..total)
            .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 8000.0) as i16)
            .collect();
        let mut err = 0;
        let enc = unsafe { opus_encoder_create(48_000, 1, 2048, &mut err) };
        assert!(!enc.is_null() && err == 0);
        let mut packets = Vec::new();
        let mut buf = [0u8; 4000];
        // the tone, then one silent frame that flushes the encoder's
        // look-ahead (the pre-skip), as the recorder does since lane media
        let silence = [0i16; 960];
        for f in tone.chunks(960).chain(std::iter::once(&silence[..])) {
            let n = unsafe { opus_encode(enc, f.as_ptr(), 960, buf.as_mut_ptr(), 4000) };
            assert!(n > 0);
            packets.push(buf[..n as usize].to_vec());
        }
        unsafe { opus_encoder_destroy(enc) };
        // Ogg
        let mut f = Vec::new();
        page(&mut f, &[&head(1, 312)], 0, 2, 0);
        page(&mut f, &[b"OpusTags\x05\0\0\0Zrzur\0\0\0\0"], 0, 0, 1);
        for (i, chunk) in packets.chunks(50).enumerate() {
            let refs: Vec<&[u8]> = chunk.iter().map(|p| p.as_slice()).collect();
            let at = ((i * 50 + chunk.len()) * 960).min(total) as u64;
            // (the flush frame's page ends at the real end, as RFC 7845 4.4)
            let last = (i + 1) * 50 >= packets.len();
            page(&mut f, &refs, 312 + at, if last { 4 } else { 0 }, 2 + i as u32);
        }
        if let Ok(out) = std::env::var("ZRZUR_OPUS_OUT") {
            std::fs::write(&out, &f).unwrap();
        }
        let pcm = decode(&f).unwrap();
        assert_eq!(pcm.channels, 1);
        assert!((pcm.seconds() - 10.0).abs() < 0.001, "{}", pcm.seconds());
        let peak = pcm.samples.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.15 && peak < 0.4, "{peak}");
        // WebM
        let mut w = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
        w.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        let mut entry = el(&[0xD7], &[1]);
        entry.extend(el(&[0x86], b"A_OPUS"));
        entry.extend(el(&[0x63, 0xA2], &head(1, 312)));
        w.extend(el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &entry)));
        w.extend_from_slice(&[0x1F, 0x43, 0xB6, 0x75, 0xFF]);
        for p in &packets {
            let mut b = vec![0x81, 0, 0, 0x80];
            b.extend_from_slice(p);
            w.extend(el(&[0xA3], &b));
        }
        let pcm = decode(&w).unwrap();
        // (WebM has no end position: the flush frame's 20 ms stay)
        assert!((pcm.seconds() - 10.0).abs() < 0.03, "{}", pcm.seconds());
        println!("round trip: ogg {} bytes, webm {} bytes, 10.00 s each", f.len(), w.len());
    }

    /// `ZRZUR_OPUS_FILE=<path> cargo test -p zrzur-media --features libopus opus_of_file -- --nocapture`
    #[test]
    fn opus_of_file() {
        let Ok(path) = std::env::var("ZRZUR_OPUS_FILE") else { return };
        let data = std::fs::read(&path).unwrap();
        let p = packets(&data).unwrap();
        println!("{} packets, {} ch, pre-skip {}, end {:?}", p.packets.len(), p.channels, p.pre_skip, p.end_granule);
    }
}

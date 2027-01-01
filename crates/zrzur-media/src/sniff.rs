//! (secfix) What media the player hands to the system's decoders.
//!
//! Attachments come from other people and posters are decoded without a
//! click, inside the app's own process. So the decoders only ever see:
//! - a container recognised from the file's first bytes (never from the
//!   server's content type or the file name): MP4/MOV, Matroska/WebM, MP3,
//!   Ogg, WAV, FLAC;
//! - streams whose codec is on the list below (video H.264, HEVC, VP8, VP9,
//!   AV1; audio AAC, Opus, MP3, FLAC, PCM) — checked on the container's
//!   description before any decoder is made;
//! - a picture no larger than [`MAX_SIDE`] / [`MAX_PIXELS`] and a length no
//!   longer than [`MAX_SECONDS`].
//!
//! Everything else is refused: the player shows its error, like a file it
//! cannot play.

/// Bytes of the file's start needed to recognise its container.
pub const HEAD: usize = 64;
/// Longest side of a picture accepted (8K).
pub const MAX_SIDE: u32 = 8192;
/// Most pixels in a picture accepted (7680 × 4320).
pub const MAX_PIXELS: u64 = 7680 * 4320;
/// Longest media accepted (a day).
pub const MAX_SECONDS: f64 = 24.0 * 3600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    /// ISO base media: MP4, M4A, MOV
    Mp4,
    /// Matroska and WebM
    Matroska,
    Mp3,
    Ogg,
    Wav,
    Flac,
}

impl Container {
    /// The extension handed to the system's reader as the only hint.
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Matroska => "mkv",
            Container::Mp3 => "mp3",
            Container::Ogg => "ogg",
            Container::Wav => "wav",
            Container::Flac => "flac",
        }
    }
}

/// Picture brands of the ISO format (HEIF/AVIF stills), not media.
const IMAGE_BRANDS: [&[u8; 4]; 8] = [
    b"heic", b"heix", b"hevc", b"hevx", b"mif1", b"msf1", b"avif", b"avis",
];

/// The container of a file from its first bytes ([`HEAD`] is enough).
pub fn container(head: &[u8]) -> Option<Container> {
    let at = |i: usize, s: &[u8]| head.get(i..i + s.len()) == Some(s);
    if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some(Container::Matroska);
    }
    if at(4, b"ftyp") {
        let brand = head.get(8..12)?;
        if IMAGE_BRANDS.iter().any(|b| b.as_slice() == brand) {
            return None;
        }
        return Some(Container::Mp4);
    }
    // QuickTime files without `ftyp`: a movie atom first
    if [b"moov", b"mdat", b"wide", b"free", b"skip"]
        .iter()
        .any(|a| at(4, a.as_slice()))
    {
        return Some(Container::Mp4);
    }
    if at(0, b"OggS") {
        return Some(Container::Ogg);
    }
    if at(0, b"fLaC") {
        return Some(Container::Flac);
    }
    if at(0, b"RIFF") && at(8, b"WAVE") {
        return Some(Container::Wav);
    }
    if at(0, b"ID3") {
        return Some(Container::Mp3);
    }
    // an MPEG audio frame: sync, layer III
    if let [0xFF, b, ..] = head
        && b & 0xE0 == 0xE0
        && (b >> 1) & 0b11 == 0b01
    {
        return Some(Container::Mp3);
    }
    None
}

/// Video codecs decoded, as the FOURCC of the media subtype
/// (`MFVideoFormat_*` is `{fourcc}-0000-0010-8000-00AA00389B71`).
pub fn video_codec_allowed(fourcc: u32) -> bool {
    [
        b"H264", b"h264", b"AVC1", b"avc1", b"HEVC", b"hevc", b"VP80", b"VP90", b"AV01",
    ]
    .iter()
    .any(|c| u32::from_le_bytes(**c) == fourcc)
}

/// Audio codecs decoded, as the wave format tag of the media subtype
/// (`MFAudioFormat_*`): PCM, float, MP3, AAC, Opus, FLAC.
pub fn audio_codec_allowed(tag: u32) -> bool {
    matches!(tag, 0x0001 | 0x0003 | 0x0055 | 0x1610 | 0x704F | 0xF1AC)
}

/// A picture size within the caps.
pub fn size_allowed((w, h): (u32, u32)) -> bool {
    w <= MAX_SIDE && h <= MAX_SIDE && (w as u64) * (h as u64) <= MAX_PIXELS
}

/// A length within the caps (0: the file does not say).
pub fn duration_allowed(seconds: f64) -> bool {
    seconds.is_finite() && (0.0..=MAX_SECONDS).contains(&seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(prefix: &[u8]) -> Vec<u8> {
        let mut v = prefix.to_vec();
        v.resize(HEAD, 0);
        v
    }

    #[test]
    fn containers() {
        assert_eq!(
            container(&with(b"\0\0\0\x20ftypisom\0\0\x02\0")),
            Some(Container::Mp4)
        );
        assert_eq!(
            container(&with(b"\0\0\0\x14ftypqt  ")),
            Some(Container::Mp4)
        );
        assert_eq!(
            container(&with(b"\0\0\0\x08wide\0\0\0\0mdat")),
            Some(Container::Mp4)
        );
        assert_eq!(
            container(&with(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F])),
            Some(Container::Matroska)
        );
        assert_eq!(container(&with(b"OggS\0\x02")), Some(Container::Ogg));
        assert_eq!(container(&with(b"fLaC\0\0\0\x22")), Some(Container::Flac));
        assert_eq!(
            container(&with(b"RIFF\x24\0\0\0WAVEfmt ")),
            Some(Container::Wav)
        );
        assert_eq!(container(&with(b"ID3\x04\0")), Some(Container::Mp3));
        assert_eq!(
            container(&with(&[0xFF, 0xFB, 0x90, 0x64])),
            Some(Container::Mp3)
        );
        // not media, or not on the list
        assert_eq!(
            container(&with(b"\0\0\0\x1cftypheic")),
            None,
            "a HEIF picture"
        );
        assert_eq!(
            container(&with(b"\0\0\0\x1cftypavif")),
            None,
            "an AVIF picture"
        );
        assert_eq!(container(&with(b"RIFF\x24\0\0\0AVI LIST")), None, "AVI");
        assert_eq!(
            container(&with(&[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11])),
            None,
            "ASF/WMV"
        );
        assert_eq!(container(&with(b"MZ\x90\0")), None);
        assert_eq!(container(&with(b"<html>")), None);
        assert_eq!(container(&[]), None);
        assert_eq!(
            container(b"\0\0\0\x20ftyp"),
            None,
            "too short to read a brand"
        );
    }

    #[test]
    fn codecs_and_caps() {
        let cc = |s: &[u8; 4]| u32::from_le_bytes(*s);
        for ok in [b"H264", b"HEVC", b"VP80", b"VP90", b"AV01"] {
            assert!(video_codec_allowed(cc(ok)));
        }
        for no in [b"WMV3", b"MJPG", b"MP4V", b"WVC1", b"DIVX"] {
            assert!(!video_codec_allowed(cc(no)));
        }
        for ok in [0x1610, 0x704F, 0x0055, 0xF1AC, 0x0001, 0x0003] {
            assert!(audio_codec_allowed(ok));
        }
        for no in [
            0x0161, /* WMA */
            0x2000, /* AC-3 */
            0x0050, /* MPEG-1 L2 */
        ] {
            assert!(!audio_codec_allowed(no));
        }
        assert!(size_allowed((3840, 2160)) && size_allowed((7680, 4320)));
        assert!(!size_allowed((8193, 10)) && !size_allowed((8192, 8192)));
        assert!(duration_allowed(0.0) && duration_allowed(3600.0));
        assert!(!duration_allowed(-1.0) && !duration_allowed(f64::NAN) && !duration_allowed(1e9));
    }
}

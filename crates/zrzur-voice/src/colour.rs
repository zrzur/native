//! Which colour matrix a video's YUV is in, and the conversions libyuv (as
//! exposed by livekit) lacks: BT.709 both ways.
//!
//! A VP9, H.264 or AV1 stream from WebRTC carries no colour tag, and Chrome
//! reads an untagged one as BT.709; it reads VP8 (which has no tag at all)
//! as BT.601. Chrome also sends its own video in BT.709, whatever the codec.
//! Measured with `examples/chrome_colours.rs` (2026-12-18, Chrome on
//! Windows): a screen share sent in VP9 with libyuv's BT.601 conversion
//! showed red #FF0000 as #FF1A00, green as #00D700 and the accent
//! #E0195A as #EF3158 to everyone watching in a browser, while the app
//! itself read the same stream as BT.601 (correct for the app, wrong for
//! the web; and a web share shown in the app was off the other way). Both
//! sides now follow Chrome: [`Matrix::of_codec`].
//!
//! Limited range (16-235 luma, 16-240 chroma), as WebRTC encoders expect.

use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer};

/// The colour matrix of a video's YUV (limited range)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Matrix {
    /// SD, VP8's only matrix; libyuv's plain I420 conversions
    #[default]
    Bt601,
    /// HD: what browsers assume for VP9, H.264 and AV1
    Bt709,
}

impl Matrix {
    /// What a stream of this codec is read as by browsers (`video/VP9`,
    /// `VP8`, `h264`...). An unknown or empty codec: BT.601, libyuv's own.
    pub fn of_codec(mime: &str) -> Matrix {
        let codec = mime
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match codec.as_str() {
            "vp9" | "h264" | "h265" | "av1" => Matrix::Bt709,
            _ => Matrix::Bt601,
        }
    }
}

// RGB -> Y'CbCr, BT.709, limited range, in 1/65536 (each chroma row sums to 0)
const YR: i32 = 11966;
const YG: i32 = 40254;
const YB: i32 = 4064;
const UR: i32 = -6596;
const UG: i32 = -22188;
const UB: i32 = 28784;
const VR: i32 = 28784;
const VG: i32 = -26145;
const VB: i32 = -2639;

// Y'CbCr -> RGB, BT.709, limited range, in 1/65536
const CY: i32 = 76309;
const CRV: i32 = 117489;
const CGU: i32 = 13975;
const CGV: i32 = 34925;
const CBU: i32 = 138438;

#[inline(always)]
fn clamp(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// A picture in memory order B, G, R, A (`width` and `height` even) into
/// `out` (the same size) in BT.709: Y per pixel, U and V from the average of
/// each 2x2 block, as libyuv does for BT.601. Large pictures are split in
/// bands over a few threads (one 1080p frame: ~6 ms on one core).
pub fn bgra_to_i420_709(src: &[u8], stride: usize, width: u32, height: u32, out: &mut I420Buffer) {
    let (w, h) = (width as usize, height as usize);
    let (sy, su, sv) = out.strides();
    let (sy, su, sv) = (sy as usize, su as usize, sv as usize);
    let (py, pu, pv) = out.data_mut();
    let pairs = h / 2;
    let threads = if w * h >= 640 * 360 {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .clamp(1, 4)
    } else {
        1
    };
    let per = pairs.div_ceil(threads).max(1);
    let bands = src
        .chunks(stride * 2 * per)
        .zip(py.chunks_mut(sy * 2 * per))
        .zip(pu.chunks_mut(su * per))
        .zip(pv.chunks_mut(sv * per))
        .map(|(((s, y), u), v)| (s, y, u, v));
    let run = |(s, y, u, v): (&[u8], &mut [u8], &mut [u8], &mut [u8])| {
        let rows = (y.len() / sy).min(s.len().div_ceil(stride)) / 2;
        band(s, stride, w, rows, y, sy, u, su, v, sv);
    };
    if threads == 1 {
        bands.for_each(run);
    } else {
        std::thread::scope(|scope| {
            for b in bands {
                scope.spawn(move || run(b));
            }
        });
    }
}

/// `pairs` pairs of rows of [`bgra_to_i420_709`]
#[allow(clippy::too_many_arguments)]
fn band(
    src: &[u8],
    stride: usize,
    w: usize,
    pairs: usize,
    py: &mut [u8],
    sy: usize,
    pu: &mut [u8],
    su: usize,
    pv: &mut [u8],
    sv: usize,
) {
    for pair in 0..pairs {
        let row = pair * 2;
        let a = &src[row * stride..][..w * 4];
        let b = &src[(row + 1) * stride..][..w * 4];
        let (top, bottom) = py[row * sy..].split_at_mut(sy);
        for (line, dst) in [(a, &mut top[..w]), (b, &mut bottom[..w])] {
            for (px, y) in line.chunks_exact(4).zip(dst.iter_mut()) {
                let (bb, g, r) = (px[0] as i32, px[1] as i32, px[2] as i32);
                // 16..=235 by construction
                *y = (((YR * r + YG * g + YB * bb + 32768) >> 16) + 16) as u8;
            }
        }
        let urow = &mut pu[pair * su..][..w / 2];
        let vrow = &mut pv[pair * sv..][..w / 2];
        for (((u, v), p), q) in urow
            .iter_mut()
            .zip(vrow.iter_mut())
            .zip(a.chunks_exact(8))
            .zip(b.chunks_exact(8))
        {
            let bb = (p[0] as i32 + p[4] as i32 + q[0] as i32 + q[4] as i32 + 2) >> 2;
            let g = (p[1] as i32 + p[5] as i32 + q[1] as i32 + q[5] as i32 + 2) >> 2;
            let r = (p[2] as i32 + p[6] as i32 + q[2] as i32 + q[6] as i32 + 2) >> 2;
            // 16..=240 by construction
            *u = ((UR * r + UG * g + UB * bb + (128 << 16) + 32768) >> 16) as u8;
            *v = ((VR * r + VG * g + VB * bb + (128 << 16) + 32768) >> 16) as u8;
        }
    }
}

/// An I420 picture in BT.709 as B, G, R, A (alpha 255) into `out`
/// (`width * height * 4` bytes)
pub fn i420_709_to_bgra(src: &I420Buffer, out: &mut [u8]) {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let (sy, su, sv) = src.strides();
    let (sy, su, sv) = (sy as usize, su as usize, sv as usize);
    let (py, pu, pv) = src.data();
    for row in 0..h {
        let ys = &py[row * sy..][..w];
        let us = &pu[(row / 2) * su..];
        let vs = &pv[(row / 2) * sv..];
        let dst = &mut out[row * w * 4..][..w * 4];
        for (x, (y, px)) in ys.iter().zip(dst.chunks_exact_mut(4)).enumerate() {
            let c = (*y as i32 - 16) * CY + 32768;
            let d = us[x / 2] as i32 - 128;
            let e = vs[x / 2] as i32 - 128;
            px[0] = clamp((c + CBU * d) >> 16);
            px[1] = clamp((c - CGU * d - CGV * e) >> 16);
            px[2] = clamp((c + CRV * e) >> 16);
            px[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livekit::webrtc::native::yuv_helper;

    const COLOURS: [[u8; 3]; 12] = [
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [0xE0, 0x19, 0x5A],
        [128, 128, 128],
        [0, 0, 0],
        [255, 255, 255],
        [255, 255, 0],
        [0x31, 0x33, 0x38],
        [0x1E, 0x1F, 0x22],
        [0x58, 0x65, 0xF2],
        [0x23, 0xA5, 0x5A],
    ];

    fn flat(rgb: [u8; 3], w: u32, h: u32) -> Vec<u8> {
        (0..w * h)
            .flat_map(|_| [rgb[2], rgb[1], rgb[0], 255])
            .collect()
    }

    fn close(want: [u8; 3], bgra: &[u8], within: i32) -> bool {
        (0..3).all(|i| (want[i] as i32 - bgra[2 - i] as i32).abs() <= within)
    }

    #[test]
    fn codecs_get_the_matrix_browsers_use() {
        assert_eq!(Matrix::of_codec("video/VP9"), Matrix::Bt709);
        assert_eq!(Matrix::of_codec("video/H264"), Matrix::Bt709);
        assert_eq!(Matrix::of_codec("video/AV1"), Matrix::Bt709);
        assert_eq!(Matrix::of_codec("video/VP8"), Matrix::Bt601);
        assert_eq!(Matrix::of_codec("vp9"), Matrix::Bt709);
        assert_eq!(Matrix::of_codec(""), Matrix::Bt601);
    }

    #[test]
    fn bt709_round_trip_keeps_colours() {
        for rgb in COLOURS {
            let (w, h) = (8, 4);
            let mut i = I420Buffer::new(w, h);
            bgra_to_i420_709(&flat(rgb, w, h), (w * 4) as usize, w, h, &mut i);
            let mut out = vec![0u8; (w * h * 4) as usize];
            i420_709_to_bgra(&i, &mut out);
            assert!(close(rgb, &out, 2), "{rgb:?} came back as {:?}", &out[..4]);
            assert_eq!(out[3], 255);
        }
    }

    #[test]
    fn a_large_picture_split_in_bands_matches_one_band() {
        // a gradient with a stride wider than the picture
        let (w, h, stride) = (642u32, 362u32, 642 * 4 + 16);
        let src: Vec<u8> = (0..h as usize * stride)
            .map(|i| ((i * 7 + i / stride * 3) % 251) as u8)
            .collect();
        let mut split = I420Buffer::new(w, h);
        bgra_to_i420_709(&src, stride, w, h, &mut split);
        let mut one = I420Buffer::new(w, h);
        let (sy, su, sv) = one.strides();
        let (sy, su, sv) = (sy as usize, su as usize, sv as usize);
        let (py, pu, pv) = one.data_mut();
        band(
            &src,
            stride,
            w as usize,
            h as usize / 2,
            py,
            sy,
            pu,
            su,
            pv,
            sv,
        );
        assert_eq!(split.data(), one.data());
    }

    #[test]
    fn bt709_values_are_the_standard_ones() {
        // BT.709 limited range: red 63 102 240, green 173 42 26, blue 32 240 118
        let want = [
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
            ([255, 255, 255], [235, 128, 128]),
            ([0, 0, 0], [16, 128, 128]),
        ];
        for (rgb, yuv) in want {
            let mut i = I420Buffer::new(2, 2);
            bgra_to_i420_709(&flat(rgb, 2, 2), 8, 2, 2, &mut i);
            let (y, u, v) = i.data();
            assert_eq!([y[0], u[0], v[0]], yuv, "{rgb:?}");
        }
    }

    #[test]
    fn libyuv_bt601_round_trip_keeps_colours() {
        for rgb in COLOURS {
            let (w, h) = (8u32, 4u32);
            let mut i = I420Buffer::new(w, h);
            let (sy, su, sv) = i.strides();
            let (y, u, v) = i.data_mut();
            yuv_helper::argb_to_i420(
                &flat(rgb, w, h),
                w * 4,
                y,
                sy,
                u,
                su,
                v,
                sv,
                w as i32,
                h as i32,
            );
            let (sy, su, sv) = i.strides();
            let (y, u, v) = i.data();
            let mut out = vec![0u8; (w * h * 4) as usize];
            yuv_helper::i420_to_argb(y, sy, u, su, v, sv, &mut out, w * 4, w as i32, h as i32);
            assert!(close(rgb, &out, 4), "{rgb:?} came back as {:?}", &out[..4]);
        }
    }

    #[test]
    fn reading_bt709_as_bt601_is_visibly_wrong() {
        // the bug this module fixes: a matrix mismatch moves red by 26 in green
        let (w, h) = (2, 2);
        let mut i = I420Buffer::new(w, h);
        bgra_to_i420_709(&flat([255, 0, 0], w, h), 8, w, h, &mut i);
        let (sy, su, sv) = i.strides();
        let (y, u, v) = i.data();
        let mut out = vec![0u8; 16];
        yuv_helper::i420_to_argb(y, sy, u, su, v, sv, &mut out, 8, 2, 2);
        assert!(!close([255, 0, 0], &out, 10));
    }
}

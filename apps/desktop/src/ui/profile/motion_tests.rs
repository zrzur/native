//! Designs move exactly as on the web (Maher, 2026-12-20: decorations,
//! nameplates, effects and frames "slow, not like the web").
//!
//! The reference is the web client itself:
//! - `components/ui/components/utils/animationLength.ts` (one play's length,
//!   ported below line for line as `web_length_ms`),
//! - `features/profiles/effects/effectIds.ts` (`effectPlayMs`),
//! - browsers' own rule: a frame of 10 ms or less is shown for 100 ms.
//!
//! What is checked here is what the app draws: the pictures go through the
//! same decoder as `img()` (`gpui::decode_image_bytes`) and the same clock
//! (`gpui::advance_frames`, `looks::frame_at`).

use std::time::Duration;

use super::looks::{effect_play_ms, frame_at, loop_length};

// ------------------------------------------------------------ test pictures

/// A GIF of `delays` (hundredths of a second each), 8 x 8, a colour a frame.
fn gif(delays: &[u16]) -> Vec<u8> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        enc.set_repeat(Repeat::Infinite).unwrap();
        for (i, d) in delays.iter().enumerate() {
            let shade = (i * 40 % 256) as u8;
            let buf = RgbaImage::from_pixel(8, 8, Rgba([shade, 255 - shade, 128, 255]));
            enc.encode_frame(Frame::from_parts(
                buf,
                0,
                0,
                Delay::from_numer_denom_ms(*d as u32 * 10, 1),
            ))
            .unwrap();
        }
    }
    out
}

/// An APNG of `delays` (numerator, denominator of a second each), 8 x 8.
fn apng(delays: &[(u16, u16)]) -> Vec<u8> {
    apng_sized(8, 8, delays)
}

/// An APNG of `w` x `h` of `delays`.
fn apng_sized(w: u32, h: u32, delays: &[(u16, u16)]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(delays.len() as u32, 0).unwrap();
        let mut writer = enc.write_header().unwrap();
        for (i, (num, den)) in delays.iter().enumerate() {
            let shade = (i * 40 % 256) as u8;
            let data: Vec<u8> = (0..w * h)
                .flat_map(|_| [shade, 255 - shade, 128, 255])
                .collect();
            writer.set_frame_delay(*num, *den).unwrap();
            writer.write_image_data(&data).unwrap();
        }
        writer.finish().unwrap();
    }
    out
}

/// A still PNG, 8 x 8.
fn still_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 8, 8);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&[200u8; 256]).unwrap();
        w.finish().unwrap();
    }
    out
}

// ------------------------------------------------ the web's rules, ported

/// `animationLengthMs` of the web client (animationLength.ts), for GIF and
/// APNG: the length of one play as the web computes it.
fn web_length_ms(bytes: &[u8]) -> Option<u64> {
    if bytes.starts_with(b"GIF8") {
        let mut at = 13usize;
        let packed = bytes[10];
        if packed & 0x80 != 0 {
            at += 3 * (1 << ((packed & 0x07) + 1));
        }
        let (mut total, mut frames, mut delay) = (0u64, 0, 0u64);
        while at < bytes.len() {
            match bytes[at] {
                0x3b => break,
                0x21 => {
                    if bytes[at + 1] == 0xf9 && bytes[at + 2] == 4 {
                        delay = bytes[at + 4] as u64 | (bytes[at + 5] as u64) << 8;
                    }
                    at += 2;
                    while at < bytes.len() && bytes[at] != 0 {
                        at += bytes[at] as usize + 1;
                    }
                    at += 1;
                }
                0x2c => {
                    let local = bytes[at + 9];
                    at += 10;
                    if local & 0x80 != 0 {
                        at += 3 * (1 << ((local & 0x07) + 1));
                    }
                    at += 1;
                    while at < bytes.len() && bytes[at] != 0 {
                        at += bytes[at] as usize + 1;
                    }
                    at += 1;
                    total += if delay <= 1 { 10 } else { delay } * 10;
                    frames += 1;
                    delay = 0;
                }
                _ => return None,
            }
        }
        return (frames > 1).then_some(total);
    }
    if bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]) {
        let (mut at, mut total, mut frames, mut animated) = (8usize, 0f64, 0, false);
        while at + 8 <= bytes.len() {
            let size = u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                as usize;
            let kind = &bytes[at + 4..at + 8];
            let data = at + 8;
            if kind == b"acTL" {
                animated = true;
            }
            if kind == b"fcTL" && data + 24 <= bytes.len() {
                let num = u16::from_be_bytes([bytes[data + 20], bytes[data + 21]]) as f64;
                let den = u16::from_be_bytes([bytes[data + 22], bytes[data + 23]]) as f64;
                total += num * 1000. / if den == 0. { 100. } else { den };
                frames += 1;
            }
            if kind == b"IEND" {
                break;
            }
            at = data + size + 4;
        }
        return (animated && frames > 1).then_some(total.round() as u64);
    }
    None
}

/// A length in whole ms, rounded as the web rounds an APNG's
fn ms(d: Duration) -> u64 {
    (d.as_secs_f64() * 1000.).round() as u64
}

fn delays_ms(data: &gpui::RenderImage) -> Vec<u64> {
    (0..data.frame_count())
        .map(|i| Duration::from(data.delay(i)).as_millis() as u64)
        .collect()
}

// ------------------------------------------------------------------ tests

#[test]
fn a_gif_plays_each_frame_as_long_as_a_browser_shows_it() {
    // 0 and 1 hundredths are shown for 100 ms by browsers; the rest as written
    let file = gif(&[0, 1, 2, 5, 20]);
    let data = gpui::decode_image_bytes(&file, None).unwrap();
    assert_eq!(delays_ms(&data), vec![100, 100, 20, 50, 200]);
    assert_eq!(ms(loop_length(&data)), web_length_ms(&file).unwrap());
}

#[test]
fn an_apng_moves_and_lasts_as_on_the_web() {
    // the server takes APNG for decorations, nameplates, frames and effects;
    // the app showed every PNG as a still
    let file = apng(&[(1, 10), (5, 100), (33, 1000), (1, 4)]);
    let data = gpui::decode_image_bytes(&file, None).unwrap();
    assert_eq!(
        data.frame_count(),
        4,
        "an APNG must play, not stand on its first frame"
    );
    assert_eq!(delays_ms(&data), vec![100, 50, 33, 250]);
    assert_eq!(ms(loop_length(&data)), web_length_ms(&file).unwrap());
}

#[test]
fn a_still_png_stays_still() {
    let data = gpui::decode_image_bytes(&still_png(), None).unwrap();
    assert_eq!(data.frame_count(), 1);
    assert_eq!(web_length_ms(&still_png()), None);
}

#[test]
fn a_design_decoded_smaller_keeps_its_timing() {
    // `#zrzur-fit`: the frames are scaled, never their times
    let file = apng(&[(1, 10), (1, 5), (3, 10)]);
    let whole = gpui::decode_image_bytes(&file, None).unwrap();
    let small = gpui::decode_image_bytes(&file, Some((4, 4))).unwrap();
    assert_eq!(delays_ms(&whole), delays_ms(&small));
}

#[test]
fn the_clock_keeps_real_time_at_any_drawing_rate() {
    // 12 frames of 70 ms (a typical decoration): wherever the window draws at
    // 30, 60, 144 times a second or unevenly, the frame shown is the frame
    // of the time that went by, as a browser shows it
    let file = gif(&[7; 12]);
    let data = gpui::decode_image_bytes(&file, None).unwrap();
    let delay = |i: usize| Duration::from(data.delay(i));
    let n = data.frame_count();
    for draws in [
        vec![33u64; 300],
        vec![16; 600],
        vec![7; 1400],
        (0..400)
            .map(|i| [5u64, 40, 16, 90, 3][i % 5])
            .collect::<Vec<_>>(),
    ] {
        let (mut index, mut left) = (0usize, Duration::ZERO);
        let mut clock = Duration::ZERO;
        for step in draws {
            let gap = Duration::from_millis(step);
            clock += gap;
            let (i, l) = gpui::advance_frames(index, left + gap, n, delay);
            index = i;
            left = l;
            assert_eq!(index, frame_at(&data, clock), "after {clock:?}");
        }
    }
}

#[test]
fn an_effect_plays_as_long_as_on_the_web() {
    // effectIds.test.ts and frame-activity.test.ts of the web and phone
    assert_eq!(effect_play_ms(None), 4000);
    assert_eq!(effect_play_ms(Some(8000)), 8000);
    assert_eq!(effect_play_ms(Some(2500)), 2500);
    assert_eq!(effect_play_ms(Some(100)), 500);
    assert_eq!(effect_play_ms(Some(120_000)), 60_000);
    assert_eq!(effect_play_ms(Some(600_000)), 60_000);
    // an effect file's length is its loop as the web reads it
    let file = gif(&[5; 30]);
    let data = gpui::decode_image_bytes(&file, None).unwrap();
    let length = ms(loop_length(&data));
    assert_eq!(
        effect_play_ms(Some(length)),
        effect_play_ms(web_length_ms(&file))
    );
}

#[test]
fn a_long_frame_keeps_every_frame_within_the_memory_cap() {
    // a profile frame at the template's size, 150 frames at 30 a second (5 s):
    // decoded whole it is 122 MB; it was cut to 36 frames (7.5 a second) to
    // fit 48 MB. Now every frame stays, a little smaller, at the same speed.
    let delays = vec![(1u16, 30u16); 150];
    let file = apng_sized(400, 510, &delays);
    let data = gpui::decode_image_bytes(&file, Some((512, 640))).unwrap();
    assert_eq!(
        data.frame_count(),
        150,
        "every frame plays, as in a browser"
    );
    assert_eq!(ms(loop_length(&data)), web_length_ms(&file).unwrap());
    let held: usize = (0..data.frame_count())
        .map(|i| {
            let s = data.size(i);
            s.width.0 as usize * s.height.0 as usize * 4
        })
        .sum();
    assert!(held <= 48 * 1024 * 1024, "held {held} bytes");
    // no softer than half the size it is drawn at
    assert!(data.size(0).width.0 >= 200, "kept at {:?}", data.size(0));
}

#[test]
fn a_decoration_on_the_shared_clock_runs_at_its_own_speed() {
    // an `img` with no element id: frame_at over the wall clock
    let file = gif(&[10, 10, 10, 10]);
    let data = gpui::decode_image_bytes(&file, None).unwrap();
    assert_eq!(frame_at(&data, Duration::from_millis(0)), 0);
    assert_eq!(frame_at(&data, Duration::from_millis(99)), 0);
    assert_eq!(frame_at(&data, Duration::from_millis(100)), 1);
    assert_eq!(frame_at(&data, Duration::from_millis(399)), 3);
    assert_eq!(
        frame_at(&data, Duration::from_millis(400)),
        0,
        "loops after 400 ms"
    );
}

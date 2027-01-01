//! Stream previews, the sharer's side (the web's `rtc/streamPreview.ts` and
//! its use in `rtc/voiceExtras.ts`): while you share your screen in a
//! server's voice room, a small still of it every 30 seconds (the first
//! once the share has settled) goes to the server, at most 20 KB. People
//! who hover your row in the channel list before joining see it
//! (`preview.rs`). The server never decodes video.

use std::time::{Duration, Instant};

use gpui::{App, Entity};
use zrzur_core::models as v0;

use crate::state::AppState;
use crate::voice::{self, VideoKey};

/// Seconds between two stills
const INTERVAL: Duration = Duration::from_secs(30);
/// The first still, once the share has settled
const FIRST: Duration = Duration::from_secs(3);
/// Largest still sent
const MAX_BYTES: usize = 20_000;
/// Size of a still (16:9 box; the picture keeps its own shape inside)
const W: u32 = 320;
const H: u32 = 180;
/// Qualities tried in turn until the still fits the size limit
const QUALITIES: [u8; 4] = [70, 50, 35, 20];

/// `previewSize`: fits a w×h picture into the box, keeping its shape
pub fn preview_size(w: u32, h: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (W, H);
    }
    let scale = (W as f64 / w as f64).min(H as f64 / h as f64).min(1.);
    (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
}

/// Watch the call of `channel` (started with the join): while you share,
/// send stills. Ends when the call does.
pub fn watch(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    // only a server's voice room (`channel.isVoiceRoom`)
    let room = matches!(
        state.read(cx).store.channels.get(channel),
        Some(v0::Channel::TextChannel { voice: Some(_), .. })
    );
    if !room {
        return;
    }
    let (state, channel) = (state.clone(), channel.to_owned());
    cx.spawn(async move |cx| {
        let mut next: Option<Instant> = None;
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            // still in this call? sharing? the picture of the share
            let now = cx.update(|cx| {
                let v = voice::get(cx)?;
                let vs = v.read(cx);
                if vs.channel.as_deref() != Some(channel.as_str()) {
                    return Some(None);
                }
                if !vs.sharing() {
                    return Some(Some(None));
                }
                let me = vs.me.clone().unwrap_or_default();
                let key: VideoKey = (me, zrzur_voice::VideoSource::Screen);
                Some(Some(Some(vs.images.get(&key).cloned())))
            });
            let sharing = match now {
                None | Some(None) => break,
                Some(Some(s)) => s,
            };
            let Some(picture) = sharing else {
                next = None;
                continue;
            };
            let due = *next.get_or_insert_with(|| Instant::now() + FIRST);
            if Instant::now() < due {
                continue;
            }
            next = Some(Instant::now() + INTERVAL);
            let Some(picture) = picture else { continue };
            let Some(bgra) = picture.as_bytes(0).map(|b| b.to_vec()) else {
                continue;
            };
            let size = picture.size(0);
            let (w, h) = (size.width.0 as u32, size.height.0 as u32);
            let api = cx.update(|cx| state.read(cx).api.clone());
            let Some(api) = api else { continue };
            let channel = channel.clone();
            // a missed still is not worth telling anyone about
            let _ = crate::runtime::run(async move {
                let Some(image) = encode(&bgra, w, h) else {
                    return;
                };
                let _ = api.put_stream_preview(&channel, &image).await;
            })
            .await;
        }
    })
    .detach();
}

/// Scale the BGRA frame into the box and encode the smallest JPEG that is
/// good enough and fits; base64 without the `data:` prefix
fn encode(bgra: &[u8], w: u32, h: u32) -> Option<String> {
    if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
        return None;
    }
    let (tw, th) = preview_size(w, h);
    // box filter: each target pixel averages the source pixels it covers
    let mut rgb = vec![0u8; (tw * th * 3) as usize];
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1).min(h));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1).min(w));
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            // at most a 6×6 sample of the area keeps it cheap
            let sy = ((y1 - y0) / 6).max(1);
            let sx = ((x1 - x0) / 6).max(1);
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let i = ((y * w + x) * 4) as usize;
                    b += bgra[i] as u32;
                    g += bgra[i + 1] as u32;
                    r += bgra[i + 2] as u32;
                    n += 1;
                    x += sx;
                }
                y += sy;
            }
            let o = ((ty * tw + tx) * 3) as usize;
            rgb[o] = (r / n.max(1)) as u8;
            rgb[o + 1] = (g / n.max(1)) as u8;
            rgb[o + 2] = (b / n.max(1)) as u8;
        }
    }
    for q in QUALITIES {
        let mut out = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
        if image::ImageEncoder::write_image(encoder, &rgb, tw, th, image::ExtendedColorType::Rgb8)
            .is_err()
        {
            return None;
        }
        if out.len() <= MAX_BYTES {
            return Some(base64(&out));
        }
    }
    None
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_fit_the_box() {
        assert_eq!(preview_size(1920, 1080), (320, 180));
        assert_eq!(preview_size(1080, 1920), (101, 180));
        assert_eq!(preview_size(200, 100), (200, 100));
    }

    #[test]
    fn base64_encodes() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b"hi"), "aGk=");
    }
}

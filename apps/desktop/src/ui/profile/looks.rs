//! A creator's profile frame and profile effect, drawn round and over a
//! profile (`features/profiles/frames/ProfileFrame.tsx`, `frames/communityFrame.ts`,
//! `frames/frameRoom.ts`, `effects/ProfileEffect.tsx`, `effects/effectIds.ts`,
//! `NameplateMotion.tsx`).
//!
//! The web lays a frame over the card with a nine-slice `border-image`; here a
//! canvas paints the same eight pieces of the picture (`paint_image` with a
//! visible box and the whole picture's box), so the corners keep their shape,
//! the sides stretch with the card's height and the whole scales with its
//! width. A moving frame (GIF, WebP, APNG) runs frame by frame; anyone who sees
//! no motion gets the media server's still and the moving file is never asked
//! for. An effect is one play of a creator's file over the card, `cover`, for
//! the file's own length (500 ms .. 60 s, 4 s when it says nothing), then gone.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Corners, IntoElement, ParentElement, Pixels, RenderImage, Resource,
    Styled, Window, canvas, deferred, div, point, px, size,
};
use zrzur_core::models as v0;

use crate::state::AppState;

/// The community frame template, CSS px (`FRAME_TEMPLATE`): the file is
/// twice this; the card sits at 30,70 .. 370,470.
const T_WIDTH: f32 = 400.;
const T_HEIGHT: f32 = 510.;
const CARD_LEFT: f32 = 30.;
const CARD_TOP: f32 = 70.;
const CARD_BOTTOM: f32 = 470.;
const CARD_WIDTH: f32 = 340.;
/// The slices: the band plus what reaches into the card
const SLICE_TOP: f32 = 110.;
const SLICE_SIDE: f32 = 40.;
const SLICE_BOTTOM: f32 = 50.;

/// `EFFECT_DURATION_MS`, `EFFECT_LONGEST_MS`
const EFFECT_DURATION_MS: u64 = 4000;
const EFFECT_LONGEST_MS: u64 = 60_000;

/// `isCommunityRef` + a safe file id (`/^[\w-]+$/`)
pub(crate) fn community(reference: Option<&str>, file: Option<&str>) -> Option<String> {
    reference.filter(|r| r.starts_with("c:"))?;
    file.filter(|f| {
        !f.is_empty()
            && f.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
    .map(str::to_owned)
}

pub(crate) fn media_base(s: &AppState) -> Option<String> {
    s.config
        .as_ref()?
        .files_url()
        .map(|b| b.trim_end_matches('/').to_owned())
}

/// `useDesignMotion`: moving designs only without reduced motion
pub fn motion(cx: &App) -> bool {
    !crate::ui::kit::motion::reduced(cx) && !crate::ui::voice_mode::on()
}

/// The room a frame takes round a box `width` px wide (`frameRoomOf`):
/// (sides, top, bottom); none without a community frame.
pub fn frame_room(style: Option<&v0::UserStyle>, width: f32) -> (f32, f32, f32) {
    if !style
        .and_then(|st| st.profile_frame.as_deref())
        .is_some_and(|f| f.starts_with("c:"))
        && dev_file("ZRZUR_DEV_FRAME").is_none()
    {
        return (0., 0., 0.);
    }
    let s = width / CARD_WIDTH;
    (CARD_LEFT * s, CARD_TOP * s, (T_HEIGHT - CARD_BOTTOM) * s)
}

/// Address of a worn frame's picture: the moving original, or the still
/// (`communityFileUrl` / `communityStillUrl`)
pub fn frame_url(s: &AppState, style: Option<&v0::UserStyle>, moving: bool) -> Option<String> {
    if let Some(path) = dev_file("ZRZUR_DEV_FRAME") {
        return Some(path);
    }
    let style = style?;
    let file = community(
        style.profile_frame.as_deref(),
        style.profile_frame_file.as_deref(),
    )?;
    let base = media_base(s)?;
    Some(if moving {
        format!("{base}/decorations/{file}/original")
    } else {
        format!("{base}/decorations/{file}")
    })
}

static EFFECTS_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// "Show profile effects" (Advanced > Display, off by default): profile
/// effects, avatar decorations and nameplates of other people. Before
/// 27.0.1 the switch was saved but nothing read it.
pub fn effects_shown() -> bool {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| set_effects_shown(crate::logic::stores().lock().settings.profile_effects));
    // Zrzur Voice is plain, whatever the choice (Maher 2026-12-23)
    EFFECTS_SHOWN.load(std::sync::atomic::Ordering::Relaxed) && !crate::ui::voice_mode::on()
}

pub fn set_effects_shown(on: bool) {
    EFFECTS_SHOWN.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Address of a worn effect's file (`effectFileUrl`); none without motion
pub fn effect_url(s: &AppState, style: Option<&v0::UserStyle>, moving: bool) -> Option<String> {
    if !moving || !effects_shown() {
        return None;
    }
    if let Some(path) = dev_file("ZRZUR_DEV_EFFECT") {
        return Some(path);
    }
    let style = style?;
    let file = community(style.effect.as_deref(), style.effect_file.as_deref())?;
    Some(format!("{}/effects/{file}/original", media_base(s)?))
}

/// Development only: a local picture worn by every profile, to check the
/// drawing without a published design (`ZRZUR_DEV_FRAME`, `ZRZUR_DEV_EFFECT`)
fn dev_file(var: &str) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var(var)
        .ok()
        .filter(|p| std::path::Path::new(p).is_file())
        .map(|p| format!("file:{p}"))
}

/// Through the app's bounded picture cache (27.0.1): GPUI's own asset store
/// (`use_asset`) never lets a picture go, so every frame and effect seen on
/// the Designs page stayed decoded (all its frames) for the life of the app.
fn load(url: &str, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let cache = crate::image_cache::shared(cx);
    cache
        .update(cx, |c, cx| {
            gpui::ImageCache::load(c, &source_of(url), window, cx)
        })?
        .ok()
}

fn source_of(url: &str) -> Resource {
    if let Some(path) = url.strip_prefix("file:") {
        Resource::Path(std::path::Path::new(path).into())
    } else if let Some(path) = url.strip_prefix("embedded:") {
        // one of the app's own pictures (assets.rs)
        Resource::Embedded(path.to_owned().into())
    } else {
        Resource::Uri(url.to_owned().into())
    }
}

/// One play of an effect (web `effectPlayMs`, effectIds.ts): the file's own
/// length kept within half a second and a minute; 4 s for a still picture or
/// one whose length is unknown
pub(crate) fn effect_play_ms(length: Option<u64>) -> u64 {
    match length {
        Some(ms) => ms.clamp(500, EFFECT_LONGEST_MS),
        None => EFFECT_DURATION_MS,
    }
}

/// One loop of a moving picture
pub(crate) fn loop_length(data: &RenderImage) -> Duration {
    (0..data.frame_count())
        .map(|i| Duration::from(data.delay(i)))
        .sum()
}

/// The frame shown `elapsed` into the picture's loop
pub(crate) fn frame_at(data: &RenderImage, elapsed: Duration) -> usize {
    let count = data.frame_count();
    let total = loop_length(data);
    if count <= 1 || total.is_zero() {
        return 0;
    }
    let mut at = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
    for i in 0..count {
        let d = Duration::from(data.delay(i));
        if at < d {
            return i;
        }
        at -= d;
    }
    count - 1
}

/// Paints the template region `src` (template px) of the picture into `dst`
fn slice(
    window: &mut Window,
    data: &Arc<RenderImage>,
    frame: usize,
    dst: Bounds<Pixels>,
    src: (f32, f32, f32, f32),
) {
    let (sx, sy, sw, sh) = src;
    if sw <= 0. || sh <= 0. || dst.size.width <= px(0.) || dst.size.height <= px(0.) {
        return;
    }
    let kx = f32::from(dst.size.width) / sw;
    let ky = f32::from(dst.size.height) / sh;
    let whole = Bounds::new(
        point(dst.origin.x - px(sx * kx), dst.origin.y - px(sy * ky)),
        size(px(T_WIDTH * kx), px(T_HEIGHT * ky)),
    );
    let _ = window.paint_image(dst, whole, Corners::default(), data.clone(), frame, false);
}

/// The frame round a card, as the card's last child: it fills the card's
/// box (`position: absolute; inset: 0`) and reaches past its edges, drawn
/// after everything (so a dialog's clip does not cut it). Takes no clicks.
pub fn frame_layer(url: String, started: Rc<Cell<Option<Instant>>>) -> AnyElement {
    deferred(frame_slices(url, started))
        .with_priority(1)
        .into_any_element()
}

/// The frame's nine slices round the box it is laid in, drawn in place (not
/// deferred): for a frame inside a scrolling page (Designs' Frame guide)
pub fn frame_slices(url: String, started: Rc<Cell<Option<Instant>>>) -> gpui::Div {
    div().absolute().top_0().left_0().size_full().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let s = f32::from(bounds.size.width) / CARD_WIDTH;
                // decoded at the size it is drawn (the whole template at
                // `s`): a full-size frame was cut to a few frames by the
                // animation memory cap and played choppy
                let url =
                    crate::image_cache::fit(&url, T_WIDTH * s, T_HEIGHT * s, window.scale_factor());
                // the still stands until the moving copy is in (the frame
                // was missing for a second or two when a card opened)
                let (data, frame) = match load(&url, window, cx) {
                    Some(data) => {
                        let start = *started.get().get_or_insert_with(Instant::now);
                        started.set(Some(start));
                        let frame = frame_at(&data, start.elapsed());
                        (data, frame)
                    }
                    None => match url.replacen("/original#", "#", 1) {
                        still if still != url => match load(&still, window, cx) {
                            Some(data) => (data, 0),
                            None => return,
                        },
                        _ => return,
                    },
                };
                if data.frame_count() > 1 {
                    window.request_animation_frame();
                }
                let x0 = f32::from(bounds.origin.x) - CARD_LEFT * s;
                let y0 = f32::from(bounds.origin.y) - CARD_TOP * s;
                let x1 = f32::from(bounds.origin.x + bounds.size.width) + CARD_LEFT * s;
                let y1 =
                    f32::from(bounds.origin.y + bounds.size.height) + (T_HEIGHT - CARD_BOTTOM) * s;
                let cols = [
                    (x0, x0 + SLICE_SIDE * s, 0., SLICE_SIDE),
                    (
                        x0 + SLICE_SIDE * s,
                        x1 - SLICE_SIDE * s,
                        SLICE_SIDE,
                        T_WIDTH - 2. * SLICE_SIDE,
                    ),
                    (x1 - SLICE_SIDE * s, x1, T_WIDTH - SLICE_SIDE, SLICE_SIDE),
                ];
                let rows = [
                    (y0, y0 + SLICE_TOP * s, 0., SLICE_TOP),
                    (
                        y0 + SLICE_TOP * s,
                        y1 - SLICE_BOTTOM * s,
                        SLICE_TOP,
                        T_HEIGHT - SLICE_TOP - SLICE_BOTTOM,
                    ),
                    (
                        y1 - SLICE_BOTTOM * s,
                        y1,
                        T_HEIGHT - SLICE_BOTTOM,
                        SLICE_BOTTOM,
                    ),
                ];
                for (r, row) in rows.iter().enumerate() {
                    for (c, col) in cols.iter().enumerate() {
                        // border-image without `fill`: the middle stays empty
                        if r == 1 && c == 1 {
                            continue;
                        }
                        let dst = Bounds::new(
                            point(px(col.0), px(row.0)),
                            size(px(col.1 - col.0), px(row.1 - row.0)),
                        );
                        slice(window, &data, frame, dst, (col.2, row.2, col.3, row.3));
                    }
                }
            },
        )
        .size_full(),
    )
}

/// One play of an effect over the card (`FileEffect`): `cover`, under the
/// card's rounded corners, for one loop of the file kept within the limits
/// (`effectPlayMs`). The clock starts when the file has arrived.
pub fn effect_layer(url: String, radius: f32, started: Rc<Cell<Option<Instant>>>) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    // played out: nothing to load again
                    if started
                        .get()
                        .is_some_and(|s| s.elapsed() >= Duration::from_millis(EFFECT_LONGEST_MS))
                    {
                        return;
                    }
                    // decoded at the card's size (`cover`), not the file's
                    let url = crate::image_cache::fit(
                        &url,
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                        window.scale_factor(),
                    );
                    let Some(data) = load(&url, window, cx) else {
                        return;
                    };
                    let start = *started.get().get_or_insert_with(Instant::now);
                    started.set(Some(start));
                    let length = loop_length(&data).as_millis() as u64;
                    let play =
                        effect_play_ms((data.frame_count() > 1 && length > 0).then_some(length));
                    let elapsed = start.elapsed();
                    if elapsed >= Duration::from_millis(play) {
                        // (perf) one play, then its decoded frames go: an
                        // effect held some 400 MB after it had ended
                        started.set(
                            start
                                .checked_sub(Duration::from_millis(EFFECT_LONGEST_MS))
                                .or(Some(start)),
                        );
                        drop(data);
                        let cache = crate::image_cache::shared(cx);
                        cache.update(cx, |c, cx| c.forget(&source_of(&url), window, cx));
                        return;
                    }
                    window.request_animation_frame();
                    let frame = frame_at(&data, elapsed);
                    let native = data.size(frame);
                    let (iw, ih) = (native.width.0.max(1) as f32, native.height.0.max(1) as f32);
                    let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let k = (bw / iw).max(bh / ih);
                    let (w, h) = (iw * k, ih * k);
                    let whole = Bounds::new(
                        point(
                            bounds.origin.x + px((bw - w) / 2.),
                            bounds.origin.y + px((bh - h) / 2.),
                        ),
                        size(px(w), px(h)),
                    );
                    let _ = window.paint_image(
                        bounds,
                        whole,
                        Corners::all(px(radius)),
                        data.clone(),
                        frame,
                        false,
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_scales_with_width() {
        let style = v0::UserStyle {
            profile_frame: Some("c:x".into()),
            ..Default::default()
        };
        assert_eq!(frame_room(Some(&style), 340.), (30., 70., 40.));
        let (x, top, bottom) = frame_room(Some(&style), 460.);
        assert!(
            (x - 40.588).abs() < 0.01
                && (top - 94.705).abs() < 0.01
                && (bottom - 54.117).abs() < 0.01
        );
        let plain = v0::UserStyle {
            profile_frame: Some("gold".into()),
            ..Default::default()
        };
        assert_eq!(frame_room(Some(&plain), 340.), (0., 0., 0.));
    }

    #[test]
    fn unsafe_files_are_refused() {
        assert_eq!(
            community(Some("c:a"), Some("abc_D-1")),
            Some("abc_D-1".into())
        );
        assert_eq!(community(Some("c:a"), Some("../x")), None);
        assert_eq!(community(Some("gold"), Some("abc")), None);
    }
}

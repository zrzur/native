//! What a person wears wherever their name shows, outside their profile:
//! the avatar decoration round their picture (`features/profiles/
//! AvatarDecoration.tsx`, `decorations.css` `.z-deco`) and the nameplate
//! behind their member list row (`nameplateBackground`, `fitRow` and
//! `plateDrawn` in `userStyle.ts`, `.z-plate` in `decorations.css`,
//! `nameplateLayer` in `memberRowLook.ts`).
//!
//! Every design is a creator's picture (`c:<id>`); anything else draws
//! nothing. Lists show the still (the media server's first frame); the
//! moving original is asked for only while the pointer rests on it and
//! motion is allowed, so a long list costs a few small stills. Pictures go
//! through the app's image cache with a size hint.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Corners, Hsla, ImageCache, ImageId, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Pixels, RenderImage, Resource, SharedString, SharedUri,
    StatefulInteractiveElement, Styled, StyledImage, Window, canvas, div, img, linear_color_stop,
    linear_gradient, point, prelude::FluentBuilder as _, px, size,
};
use zrzur_core::models as v0;
use zrzur_logic::text::member_row_look as row_look;

use super::looks;
use crate::state::AppState;

// ------------------------------------------------------------------ hover

thread_local! {
    /// The places the pointer is on now (a row, a picture), by key
    /// and when it was last drawn
    static HOVERED: RefCell<HashMap<SharedString, Instant>> = RefCell::new(HashMap::new());
}

/// Whether the pointer rests on the place `key` (see [`track_hover`])
pub fn hovered(key: &str) -> bool {
    // a row that went away under the pointer never hears that it left: not
    // drawn for a while, it is no longer pointed at (it moved for ever)
    const GONE: Duration = Duration::from_secs(10);
    HOVERED.with(|h| {
        let mut h = h.borrow_mut();
        match h.get_mut(key) {
            Some(at) if at.elapsed() < GONE => {
                *at = Instant::now();
                true
            }
            Some(_) => {
                h.remove(key);
                false
            }
            None => false,
        }
    })
}

/// An `on_hover` listener that keeps [`hovered`] for `key` and draws again
/// when it changes (a design starts or stops moving)
pub fn track_hover(key: SharedString) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |on, window, _| {
        let changed = HOVERED.with(|h| {
            let mut h = h.borrow_mut();
            if *on {
                h.insert(key.clone(), Instant::now()).is_none()
            } else {
                h.remove(&key).is_some()
            }
        });
        if changed {
            window.refresh();
        }
    }
}

// ------------------------------------------------------------- decoration

/// A design's picture at `w` x `h`: `still` is the media server's still
/// (`.../decorations/<file>`), the moving file is its `/original`. Moving, the
/// still stands until the moving copy is in, so a design never blinks away.
pub fn art(still: &str, w: f32, h: f32, fit: ObjectFit, moving: bool) -> gpui::Img {
    art_as(still, w, h, fit, moving, |sized| sized)
}

/// [`art`] of a whole profile frame: its art fades out at the picture's edge,
/// as it does round a profile (`looks::frame_slices`).
pub fn frame_art(still: &str, w: f32, h: f32, moving: bool) -> gpui::Img {
    art_as(still, w, h, ObjectFit::Fill, moving, crate::image_cache::soft)
}

fn art_as(
    still: &str,
    w: f32,
    h: f32,
    fit: ObjectFit,
    moving: bool,
    edge: fn(String) -> String,
) -> gpui::Img {
    let shown = SharedString::from(edge(crate::image_cache::fit_shown(still, w, h)));
    if !moving {
        return img(shown).object_fit(fit);
    }
    // `ObjectFit` is not `Clone`: the still needs its own
    let again = |f: &ObjectFit| match f {
        ObjectFit::Fill => ObjectFit::Fill,
        ObjectFit::Cover => ObjectFit::Cover,
        _ => ObjectFit::Contain,
    };
    let still_fit = again(&fit);
    let original = SharedString::from(edge(crate::image_cache::fit_shown(
        &format!("{still}/original"),
        w,
        h,
    )));
    img(original)
        .with_loading(move || {
            img(shown.clone())
                .size_full()
                .object_fit(again(&still_fit))
                .into_any_element()
        })
        .object_fit(fit)
}

/// `AvatarDecoration`: `avatar` (`size` px square) with the person's
/// decoration round it, the art 1.5x the avatar and centred on it, drawn
/// over the picture; [`person`] keeps the status dot above it. Still until the pointer rests on
/// it (when motion is allowed); the still stays until the moving copy has
/// loaded. Without a decoration the avatar is returned as it is. `key`
/// names this place (unique on screen).
pub fn decorated(
    s: &AppState,
    style: Option<&v0::UserStyle>,
    size: f32,
    key: &str,
    avatar: AnyElement,
    cx: &App,
) -> AnyElement {
    framed(s, style, size, key, avatar, 1., None, cx)
}

/// A person's picture with its status dot and their decoration between the
/// two: the dot is never under the frame, as on the web. The ring's own
/// strength (somebody who is offline) fades the frame too.
#[allow(clippy::too_many_arguments)]
pub fn person(
    s: &AppState,
    style: Option<&v0::UserStyle>,
    size: f32,
    key: &str,
    picture: Option<String>,
    presence: Option<crate::ui::avatar::Presence>,
    ring: crate::ui::avatar::Ring,
    p: &crate::theme::Palette,
    cx: &App,
) -> AnyElement {
    let fade = ring.strength();
    let dot = presence.map(|kind| crate::ui::avatar::dot_above(kind, size, p));
    let avatar = crate::ui::avatar::avatar_on(picture, size, p, presence, ring);
    framed(s, style, size, key, avatar, fade, dot, cx)
}

#[allow(clippy::too_many_arguments)]
fn framed(
    s: &AppState,
    style: Option<&v0::UserStyle>,
    size: f32,
    key: &str,
    avatar: AnyElement,
    fade: f32,
    dot: Option<AnyElement>,
    cx: &App,
) -> AnyElement {
    if !looks::effects_shown() {
        return avatar;
    }
    let Some(file) = style
        .and_then(|st| looks::community(st.decoration.as_deref(), st.decoration_file.as_deref()))
    else {
        return avatar;
    };
    let Some(base) = looks::media_base(s) else {
        return avatar;
    };
    let key = SharedString::from(format!("deco:{key}"));
    let art = (size * 1.5).round();
    let room = (art - size) / 2.;
    let playing = looks::motion(cx) && hovered(&key);
    let picture = self::art(
        &format!("{base}/decorations/{file}"),
        art,
        art,
        ObjectFit::Contain,
        playing,
    );
    div()
        .id(gpui::ElementId::Name(key.clone()))
        .relative()
        .flex_none()
        .size(px(size))
        .on_hover(track_hover(key))
        .child(avatar)
        .child(
            picture
                .absolute()
                .top(px(-room))
                .left(px(-room))
                .size(px(art))
                .when(fade < 1., |d| d.opacity(fade)),
        )
        .children(dot)
        .into_any_element()
}

/// [`decorated`] for a person by id. `key` names the place, the id is added.
pub fn around(
    s: &AppState,
    user: &str,
    size: f32,
    key: &str,
    avatar: AnyElement,
    cx: &App,
) -> AnyElement {
    let style = s.store.user(user).and_then(|u| u.style.as_ref());
    decorated(s, style, size, &format!("{key}:{user}"), avatar, cx)
}

/// [`decorated`] for a message's picture: never on a masquerade or a
/// webhook's post, which show somebody else's picture.
pub fn around_author(
    s: &AppState,
    m: &v0::Message,
    size: f32,
    key: &str,
    avatar: AnyElement,
    cx: &App,
) -> AnyElement {
    if m.masquerade.is_some() || m.webhook.is_some() {
        return avatar;
    }
    around(s, &m.author, size, key, avatar, cx)
}

/// The still of a person's decoration, for a place drawn without the store
/// (a call's tile): see [`with_still`].
pub fn still_of(s: &AppState, user: &str) -> Option<String> {
    if !looks::effects_shown() {
        return None;
    }
    let style = s.store.user(user)?.style.as_ref()?;
    let file = looks::community(
        style.decoration.as_deref(),
        style.decoration_file.as_deref(),
    )?;
    Some(format!("{}/decorations/{file}", looks::media_base(s)?))
}

/// `avatar` with the decoration `still` ([`still_of`]) round it.
pub fn with_still(still: Option<&str>, size: f32, avatar: AnyElement) -> AnyElement {
    let Some(still) = still else {
        return avatar;
    };
    let art = (size * 1.5).round();
    let room = (art - size) / 2.;
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(avatar)
        .child(
            self::art(still, art, art, ObjectFit::Contain, false)
                .absolute()
                .top(px(-room))
                .left(px(-room))
                .size(px(art)),
        )
        .into_any_element()
}

/// `AvatarDecoration` `live`: the worn decoration's picture, 1.5x a picture
/// of `size`; the caller lays it over the picture. It moves without a hover.
/// Both copies are decoded at the size drawn: the original at its file's
/// size was thinned to a few frames by the animation memory cap and played
/// choppy; the still shows until the moving copy is in (no blink), and is
/// all that is asked for without motion.
pub fn live_decoration(
    s: &AppState,
    style: Option<&v0::UserStyle>,
    size: f32,
    moving: bool,
) -> Option<gpui::Img> {
    let file = style
        .and_then(|st| looks::community(st.decoration.as_deref(), st.decoration_file.as_deref()))?;
    let base = format!("{}/decorations/{file}", looks::media_base(s)?);
    let art = size * 1.5;
    Some(self::art(&base, art, art, ObjectFit::Contain, moving).size(px(art)))
}

// -------------------------------------------------------------- nameplate

fn plate_file(style: Option<&v0::UserStyle>) -> Option<String> {
    style.and_then(|st| looks::community(st.nameplate.as_deref(), st.nameplate_file.as_deref()))
}

/// The nameplate behind a member row: its own layer filling the row's box
/// (`position: absolute; inset: 0`, the row's rounding `radius`), the
/// drawing scaled to the row's height and held to the row's end, faded in
/// from the start (`--z-plate-fade`) towards `ground`, the colour under the
/// row. Right to left the whole plate is mirrored. `moving`: the original
/// plays (the row is hovered and motion is allowed). Takes no clicks; the
/// row's content goes after it.
pub fn nameplate(
    s: &AppState,
    style: Option<&v0::UserStyle>,
    moving: bool,
    ground: Hsla,
    radius: f32,
) -> Option<AnyElement> {
    if !looks::effects_shown() {
        return None;
    }
    let file = plate_file(style)?;
    let base = looks::media_base(s)?;
    let still = format!("{base}/decorations/{file}");
    // the row is some 224 x 44; room kept for a drawing with a margin round it
    let shown = |a: &str| crate::image_cache::fit_shown(a, 256., row_look::MEMBER_ROW_HEIGHT * 1.5);
    let still_url = shown(&still);
    // the still stays until the moving copy has loaded (no blink), as the web
    let (url, until) = if moving {
        (shown(&format!("{still}/original")), Some(still_url))
    } else {
        (still_url, None)
    };
    let rtl = crate::ui::is_rtl();
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        paint_plate(
                            bounds,
                            &url,
                            until.as_deref(),
                            &file,
                            rtl,
                            ground,
                            radius,
                            window,
                            cx,
                        )
                    },
                )
                .size_full(),
            )
            .into_any_element(),
    )
}

thread_local! {
    /// `plateDrawns`: where each nameplate's drawing sits in its image, by
    /// file (measured once, from the first picture that arrives)
    static DRAWN: RefCell<HashMap<String, Option<[f32; 4]>>> = RefCell::new(HashMap::new());
    /// Right-to-left copies of the plates drawn lately: (the picture they
    /// were made from, the copy, last drawn)
    static MIRRORED: RefCell<HashMap<String, (ImageId, Arc<RenderImage>, Instant)>> = RefCell::new(HashMap::new());
}

/// A mirrored copy not drawn for this long is let go
const MIRROR_KEPT: Duration = Duration::from_secs(5);

fn drawn_of(file: &str, data: &RenderImage) -> Option<[f32; 4]> {
    if let Some(known) = DRAWN.with(|d| d.borrow().get(file).copied()) {
        return known;
    }
    let size = data.size(0);
    let found = data.as_bytes(0).and_then(|b| {
        row_look::drawn_box(
            b,
            size.width.0.max(0) as usize,
            size.height.0.max(0) as usize,
        )
    });
    DRAWN.with(|d| d.borrow_mut().insert(file.to_owned(), found));
    found
}

/// The picture turned over left to right (every frame), kept while drawn
fn mirrored(
    url: &str,
    data: &Arc<RenderImage>,
    window: &mut Window,
    cx: &mut App,
) -> Arc<RenderImage> {
    let now = Instant::now();
    if let Some(copy) = MIRRORED.with(|m| {
        let mut m = m.borrow_mut();
        let e = m.get_mut(url).filter(|e| e.0 == data.id)?;
        e.2 = now;
        Some(e.1.clone())
    }) {
        return copy;
    }
    let frames: Vec<image::Frame> = (0..data.frame_count())
        .filter_map(|i| {
            let s = data.size(i);
            let (w, h) = (s.width.0.max(0) as usize, s.height.0.max(0) as usize);
            let bytes = data.as_bytes(i)?;
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let from = (y * w + x) * 4;
                    let to = (y * w + (w - 1 - x)) * 4;
                    out[to..to + 4].copy_from_slice(bytes.get(from..from + 4)?);
                }
            }
            let buffer = image::RgbaImage::from_raw(w as u32, h as u32, out)?;
            Some(image::Frame::from_parts(buffer, 0, 0, data.delay(i)))
        })
        .collect();
    let copy = Arc::new(RenderImage::new(frames));
    let gone: Vec<Arc<RenderImage>> = MIRRORED.with(|m| {
        let mut m = m.borrow_mut();
        let old: Vec<String> = m
            .iter()
            .filter(|(_, e)| now.duration_since(e.2) > MIRROR_KEPT)
            .map(|(k, _)| k.clone())
            .collect();
        let mut gone: Vec<Arc<RenderImage>> = old
            .into_iter()
            .filter_map(|k| m.remove(&k))
            .map(|e| e.1)
            .collect();
        gone.extend(
            m.insert(url.to_owned(), (data.id, copy.clone(), now))
                .map(|e| e.1),
        );
        gone
    });
    for image in gone {
        cx.drop_image(image, Some(&mut *window));
    }
    copy
}

#[allow(clippy::too_many_arguments)]
fn paint_plate(
    bounds: Bounds<Pixels>,
    url: &str,
    until: Option<&str>,
    file: &str,
    rtl: bool,
    ground: Hsla,
    radius: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let cache = crate::image_cache::shared(cx);
    let load = |u: &str, window: &mut Window, cx: &mut App| {
        let resource = Resource::Uri(SharedUri::from(u.to_owned()));
        cache
            .update(cx, |c, cx| c.load(&resource, window, cx))
            .and_then(Result::ok)
    };
    let (url, data) = match load(url, window, cx) {
        Some(data) => (url, data),
        None => match until.and_then(|u| Some((u, load(u, window, cx)?))) {
            Some(found) => found,
            None => return,
        },
    };
    let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if bw <= 0. || bh <= 0. {
        return;
    }
    // a moving plate runs on one clock (its frames loop)
    static CLOCK: OnceLock<Instant> = OnceLock::new();
    let frame = looks::frame_at(&data, CLOCK.get_or_init(Instant::now).elapsed());
    if data.frame_count() > 1 {
        window.request_animation_frame();
    }
    let native = data.size(frame);
    let aspect = native.width.0.max(1) as f32 / native.height.0.max(1) as f32;
    // `fitRow`; a picture with nothing drawn in it is stretched whole
    let (mut x, y, w, h) = match drawn_of(file, &data) {
        Some(drawn) => row_look::fit_row(drawn, aspect, bw, bh),
        None => (0., 0., bw, bh),
    };
    let picture = if rtl {
        x = row_look::mirror_x(x, w, bw);
        mirrored(url, &data, window, cx)
    } else {
        data
    };
    let whole = Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h)));
    let _ = window.paint_image(
        bounds,
        whole,
        Corners::all(px(radius)),
        picture,
        frame,
        false,
    );

    // the mask: the art comes in from the start, faint under the name, whole
    // from the middle. Drawn as the ground laid over it, falling away, in
    // the fade's own steps, each edge on a whole device pixel
    let scale = window.scale_factor();
    let snap = |v: f32| (v * scale).round() / scale;
    let stops = row_look::plate_fade(ground.l > 0.6);
    for (i, pair) in stops.windows(2).enumerate() {
        let (a, b) = (snap(pair[0].0 * bw), snap(pair[1].0 * bw));
        if b <= a {
            continue;
        }
        let (from, to) = (
            ground.opacity(1. - pair[0].1),
            ground.opacity(1. - pair[1].1),
        );
        let (left, angle) = if rtl { (bw - b, 270.) } else { (a, 90.) };
        let piece = Bounds::new(
            bounds.origin + point(px(left), px(0.)),
            size(px(b - a), px(bh)),
        );
        let mut quad = gpui::fill(
            piece,
            linear_gradient(
                angle,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ),
        );
        if i == 0 {
            let r = px(radius);
            let z = px(0.);
            quad = quad.corner_radii(if rtl {
                Corners {
                    top_left: z,
                    top_right: r,
                    bottom_right: r,
                    bottom_left: z,
                }
            } else {
                Corners {
                    top_left: r,
                    top_right: z,
                    bottom_right: z,
                    bottom_left: r,
                }
            });
        }
        window.paint_quad(quad);
    }
}

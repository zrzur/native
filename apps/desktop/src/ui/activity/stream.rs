//! "Stream": the activity you are in, shown to the people in the room as your
//! share: its page and its sound, nothing else of the app or the computer.

use super::*;
use crate::ui::frame::tok;
use crate::ui::kit::icon;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, RenderImage,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use std::sync::Arc;
use zrzur_voice::screen::{Content, Limit};

/// The preview in the box: so wide at most, so often
const PREVIEW: u32 = 960;
const EVERY: Duration = Duration::from_millis(66);

/// The activity you are in here, if it can be shown to the others: its name
pub fn ready() -> Option<String> {
    #[cfg(windows)]
    if !host::can_take() {
        return None;
    }
    #[cfg(not(windows))]
    return None;
    #[allow(unreachable_code)]
    ui(|u| {
        // one of a chat has no call to be streamed into
        u.session.as_ref().filter(|s| !s.chat)?;
        mine(u).map(shown::name)
    })
}

/// What the button does and says now; `None`: no button here
pub struct Now {
    pub label: String,
    pub on: bool,
    pub off: bool,
}

pub fn now(state: &Entity<AppState>, cx: &App) -> Option<Now> {
    let vs = voice::get(cx)?.read(cx);
    let name = ready()?;
    let on = vs.streaming();
    let room = vs.channel.as_deref()?;
    // the same right as for every share
    let may = zrzur_core::permissions::can(
        &state.read(cx).store,
        room,
        zrzur_core::permissions::Permission::Video,
    );
    (on || may).then(|| Now {
        label: if on {
            t("Stop streaming").into_owned()
        } else {
            zrzur_i18n::t_args("Stream {0}", &[("0", name.into())])
        },
        on,
        off: vs.share_busy || vs.phase != Phase::Connected,
    })
}

/// Stops the stream, or brings its box
pub fn toggle(state: &Entity<AppState>, cx: &mut App) {
    if voice::get(cx).is_some_and(|v| v.read(cx).streaming()) {
        return voice::stop_share(cx);
    }
    if ready().is_none() {
        return;
    }
    let state = state.clone();
    cx.defer(move |cx| {
        let Some(window) = cx
            .active_window()
            .or_else(|| crate::redraw::main_handle(cx))
        else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| {
            crate::ui::voice::screen::open_activity(&state, window, cx)
        });
    });
}

/// The small round-cornered button, lit while it streams
pub fn button(
    state: &Entity<AppState>,
    id: &'static str,
    size: f32,
    cx: &App,
) -> Option<AnyElement> {
    let n = now(state, cx)?;
    let st = state.clone();
    Some(
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(n.label.clone())
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(size * 0.27))
            .when(n.on, |d| d.border_1().border_color(tok::accent()))
            .when(n.off, |d| d.opacity(0.4))
            .when(!n.off, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(tok::nav_hover()))
                    .on_click(move |_, _, cx| toggle(&st, cx))
            })
            .child(icon(
                "monitor-arrow-up",
                20.,
                if n.on {
                    tok::accent()
                } else {
                    tok::fg_primary()
                },
            ))
            .tooltip(crate::ui::kit::tooltip::tooltip(SharedString::from(
                n.label,
            )))
            .into_any_element(),
    )
}

/// Begins, with what the person chose in the box
pub fn start(
    pressed: crate::ui::voice::screen::Pressed,
    limit: Limit,
    content: Content,
    audio: bool,
    cx: &mut App,
) {
    #[cfg(windows)]
    if let Some((mut take, process)) = host::take() {
        log::info!("activity stream: begins, by its box");
        voice::stream_activity(
            pressed,
            Box::new(move |give| take.next(give)),
            process,
            limit,
            content,
            audio,
            cx,
        );
    }
    #[cfg(not(windows))]
    let _ = (pressed, limit, content, audio, cx);
}

/// Hands on small pictures of the page (`None`: nothing new) until `to` wants
/// no more
pub fn preview(
    to: impl Fn(Option<Arc<RenderImage>>, &mut gpui::AsyncApp) -> bool + 'static,
    cx: &mut App,
) {
    #[cfg(windows)]
    {
        let Some((take, _)) = host::take() else {
            return;
        };
        cx.spawn(async move |cx| {
            let mut take = Some(take);
            while let Some(mut t) = take.take() {
                let (t, got, picture) = cx
                    .background_executor()
                    .spawn(async move {
                        let mut picture = None;
                        let got = t.next(&mut |bytes, row, w, h| {
                            picture = smaller(bytes, row, w, h, PREVIEW)
                        });
                        (t, got, picture)
                    })
                    .await;
                if got == zrzur_voice::screen::Got::Gone {
                    // its box looks again whether there is anything to stream
                    cx.update(|cx| cx.refresh_windows());
                    break;
                }
                if !to(
                    picture.map(|p| Arc::new(RenderImage::new(vec![image::Frame::new(p)]))),
                    cx,
                ) {
                    break;
                }
                take = Some(t);
                cx.background_executor().timer(EVERY).await;
            }
        })
        .detach();
    }
    #[cfg(not(windows))]
    let _ = (to, cx);
}

/// Development builds: one picture as the others would get it, to a file
#[cfg(all(debug_assertions, windows))]
pub fn save(path: String, cx: &mut App) {
    let left = std::cell::Cell::new(20);
    preview(
        move |picture, _| {
            left.set(left.get() - 1);
            let Some(p) = picture else {
                return left.get() > 0;
            };
            let size = p.size(0);
            let mut bytes = p.as_bytes(0).unwrap_or_default().to_vec();
            bytes.chunks_mut(4).for_each(|c| c.swap(0, 2));
            let done = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)
                .map(|i| i.save(&path));
            log::info!("activity: picture {size:?} {done:?}");
            false
        },
        cx,
    );
}

/// B, G, R, A as the app's pictures are, no wider than `most`: whole steps, so
/// that it costs next to nothing
fn smaller(bytes: &[u8], row: u32, w: u32, h: u32, most: u32) -> Option<image::RgbaImage> {
    let step = w.div_ceil(most).max(1);
    let (tw, th) = (w / step, h / step);
    if tw == 0 || th == 0 || bytes.len() < row as usize * (h as usize - 1) + w as usize * 4 {
        return None;
    }
    let mut out = Vec::with_capacity((tw * th * 4) as usize);
    for y in 0..th {
        let line = &bytes[(y * step * row) as usize..];
        for x in 0..tw {
            let at = (x * step * 4) as usize;
            out.extend_from_slice(&[line[at], line[at + 1], line[at + 2], 255]);
        }
    }
    image::RgbaImage::from_raw(tw, th, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_small_and_whole() {
        // 5 x 2 pixels, each row with 4 bytes too many
        let mut b = Vec::new();
        for y in 0..2u8 {
            for x in 0..5u8 {
                b.extend([x, y, 9, 0]);
            }
            b.extend([77; 4]);
        }
        let same = smaller(&b, 24, 5, 2, 5).unwrap();
        assert_eq!(
            (same.dimensions(), same.get_pixel(4, 1).0),
            ((5, 2), [4, 1, 9, 255])
        );
        let half = smaller(&b, 24, 5, 2, 3).unwrap();
        assert_eq!(
            (half.dimensions(), half.get_pixel(1, 0).0),
            ((2, 1), [2, 0, 9, 255])
        );
        assert!(smaller(&b, 24, 5, 3, 5).is_none(), "never past the end");
    }
}

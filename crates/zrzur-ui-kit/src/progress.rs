//! `components/design/LoadingProgress.tsx` `CircularProgress`: a 28px ring,
//! 2.5px, the accent at 25% with an accent top quarter, turning once every
//! 0.7s (`zSpin`, linear); at least 40×40, centred. With reduced motion it
//! stands still.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, Div, ElementId, Hsla, Image, IntoElement, ParentElement,
    Styled, div, img, px,
};

use super::{
    icon::{cached, css_hex},
    motion, tokens,
};

/// Frames per turn (the ring is drawn at each angle once, then cached).
const STEPS: usize = 30;

fn frame(size: f32, color: Hsla, step: usize) -> Arc<Image> {
    let (c, a) = css_hex(color);
    cached(format!("spinner|{size}|{c}|{a}|{step}"), || {
        let s = size; // GPUI draws an SVG picture at 2x its own size already
        let deg = step as f32 * 360. / STEPS as f32;
        // a CSS border ring: the top quarter in the full colour, its ends on
        // the diagonals as a browser draws border corners
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 28 28"><circle cx="14" cy="14" r="12.75" fill="none" stroke="{c}" stroke-opacity="{q}" stroke-width="2.5"/><path transform="rotate({deg} 14 14)" d="M 4.98 4.98 A 12.75 12.75 0 0 1 23.02 4.98" fill="none" stroke="{c}" stroke-opacity="{a}" stroke-width="2.5"/></svg>"#,
            q = a * 0.25
        )
    })
}

/// The turning ring, `size` px (28 in `CircularProgress`), in `color`.
pub fn spinner(id: impl Into<ElementId>, size: f32, color: Hsla, cx: &App) -> impl IntoElement {
    if motion::reduced(cx) {
        return div()
            .size(px(size))
            .flex_none()
            .child(img(frame(size, color, 0)).size(px(size)))
            .into_any_element();
    }
    let frames: Vec<Arc<Image>> = (0..STEPS).map(|i| frame(size, color, i)).collect();
    div()
        .size(px(size))
        .flex_none()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(700)).repeat(),
            move |d, delta| {
                let i = ((delta * STEPS as f32) as usize).min(STEPS - 1);
                d.child(img(frames[i].clone()).size(px(size)))
            },
        )
        .into_any_element()
}

/// `CircularProgress`: the ring centred in a box at least 40×40.
pub fn circular_progress(id: impl Into<ElementId>, cx: &App) -> Div {
    let t = tokens(cx);
    div()
        .min_w(px(40.))
        .min_h(px(40.))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(spinner(id, 28., t.accent, cx))
}

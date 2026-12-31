//! One emoji beside words, in buttons, chips, tags and lists: always a square
//! box with the picture in its middle.
//!
//! As plain text an emoji sits on the baseline of the interface's font, so it
//! hung lower or higher than its neighbours, by another amount in each font.
//! Here it is drawn in the system's emoji font and lifted by what that font
//! leaves above it. Flags are pictures (Windows has none in its font).

use gpui::{AnyElement, IntoElement, ParentElement, Styled, StyledImage, div, img, prelude::FluentBuilder, px};

/// The emoji's font size for a box of one pixel: the picture nearly fills it
const FILL: f32 = 0.88;

/// How far the middle of an emoji lies below the middle of its line, for one
/// pixel of font size. Segoe UI Emoji: 1.079 above and 0.251 below the
/// baseline, its round pictures from 0.88 above to 0.175 below it, so the
/// baseline is 0.414 and the picture 0.061 under the middle of the line.
const LIFT: f32 = if cfg!(target_os = "windows") { 0.061 } else { 0.0 };

/// A character, never a custom emoji's id, at `size` pixels.
pub fn unicode(emoji: &str, size: f32) -> AnyElement {
    if let Some(flag) = super::flag_emoji::key(emoji).and_then(super::flag_emoji::image) {
        return img(flag).size(px(size)).flex_none().object_fit(gpui::ObjectFit::Contain).into_any_element();
    }
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex_none()
                .whitespace_nowrap()
                .relative()
                .top(px(-LIFT * FILL * size))
                .text_size(px(size * FILL))
                .line_height(px(size))
                .when(cfg!(target_os = "windows"), |d| d.font_family("Segoe UI Emoji"))
                .child(emoji.to_owned()),
        )
        .into_any_element()
}

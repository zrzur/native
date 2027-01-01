//! One emoji beside words, in buttons, chips, tags and lists: always a square
//! box with the picture in its middle.
//!
//! As plain text an emoji sits on the baseline of the interface's font, so it
//! hung lower or higher than its neighbours, by another amount in each font.
//! Here it is drawn in the system's emoji font and lifted by what that font
//! leaves above it. Flags are pictures (Windows has none in its font).

use gpui::{
    AnyElement, IntoElement, ParentElement, Styled, StyledImage, div, img, prelude::FluentBuilder,
    px,
};

/// The emoji's font size for a box of one pixel: the picture nearly fills it
const FILL: f32 = 0.88;

/// How far the middle of an emoji lies below the middle of its line, for one
/// pixel of font size. Segoe UI Emoji: 1.079 above and 0.251 below the
/// baseline, its round pictures from 0.88 above to 0.175 below it, so the
/// baseline is 0.414 and the picture 0.061 under the middle of the line.
const LIFT: f32 = if cfg!(target_os = "windows") {
    0.061
} else {
    0.0
};

/// Pictures drawn higher or lower than the others in Segoe UI Emoji, by
/// hundredths of the font size (up is more): the game controller, the heart …
/// Measured on the outlines of every emoji of the font; sorted.
#[rustfmt::skip]
const OFF: [(u32, i8); 251] = [
    (0x2122, 32), (0x2328, -16), (0x25AC, -6), (0x25AD, -6), (0x25AE, -6), (0x25AF, -6), (0x25B0, -6), (0x25B1, -6),
    (0x260E, -9), (0x2665, -5), (0x2697, -4), (0x26A0, -5), (0x26C5, -4), (0x26C7, 5), (0x26D1, -4), (0x26F0, -3),
    (0x26F1, -4), (0x26F2, -5), (0x26F4, -4), (0x26F8, -4), (0x26FA, -6), (0x2701, 6), (0x2702, -4), (0x2703, -7),
    (0x270A, -4), (0x2714, -12), (0x2764, -7), (0x27B0, -3), (0x1F319, -5), (0x1F324, -4), (0x1F325, -4),
    (0x1F327, 5), (0x1F329, 4), (0x1F32E, -16), (0x1F332, -5), (0x1F33A, 3), (0x1F345, -7), (0x1F354, -9),
    (0x1F358, -4), (0x1F35B, -13), (0x1F363, -9), (0x1F36E, -21), (0x1F371, -12), (0x1F372, -5), (0x1F380, -5),
    (0x1F383, -3), (0x1F38A, -12), (0x1F38E, -7), (0x1F393, -4), (0x1F3A4, -3), (0x1F3A5, -8), (0x1F3A8, -4),
    (0x1F3A9, -4), (0x1F3AE, -11), (0x1F3B0, -5), (0x1F3B3, -7), (0x1F3CD, -16), (0x1F3CE, -30), (0x1F3D6, -4),
    (0x1F3E1, -4), (0x1F3F7, -7), (0x1F405, -11), (0x1F406, -11), (0x1F410, -6), (0x1F412, -7), (0x1F415, -5),
    (0x1F416, -12), (0x1F418, -6), (0x1F41D, 3), (0x1F41F, -7), (0x1F420, -9), (0x1F422, -19), (0x1F425, -4),
    (0x1F429, -4), (0x1F42D, -6), (0x1F431, -5), (0x1F434, -4), (0x1F435, -7), (0x1F436, -4), (0x1F437, -5),
    (0x1F439, -3), (0x1F43B, -5), (0x1F43C, -5), (0x1F43D, -12), (0x1F43E, -6), (0x1F440, -11), (0x1F444, -7),
    (0x1F445, -11), (0x1F448, -4), (0x1F449, -4), (0x1F44A, -5), (0x1F451, -8), (0x1F452, -15), (0x1F455, -12),
    (0x1F458, -6), (0x1F45A, -14), (0x1F45B, -6), (0x1F45D, -8), (0x1F45E, -23), (0x1F461, -28), (0x1F465, -10),
    (0x1F474, -4), (0x1F475, 4), (0x1F487, -3), (0x1F48E, -10), (0x1F48F, -4), (0x1F491, -3), (0x1F494, -7),
    (0x1F499, -7), (0x1F49A, -7), (0x1F49B, -7), (0x1F49C, -7), (0x1F49D, -9), (0x1F4A4, -11), (0x1F4A8, -5),
    (0x1F4A9, -4), (0x1F4AF, -4), (0x1F4B3, -18), (0x1F4B4, -10), (0x1F4B5, -10), (0x1F4B6, -10), (0x1F4B7, -10),
    (0x1F4BC, -5), (0x1F4C1, -4), (0x1F4C2, -7), (0x1F4D6, -11), (0x1F4DA, -4), (0x1F4DB, -6), (0x1F4DF, -12),
    (0x1F4E8, -23), (0x1F4EA, -7), (0x1F4ED, -7), (0x1F4F0, -5), (0x1F4F7, -16), (0x1F4F8, -7), (0x1F4F9, -11),
    (0x1F4FB, -3), (0x1F4FC, -14), (0x1F4FD, -11), (0x1F4FF, 4), (0x1F510, 4), (0x1F52B, -11), (0x1F573, -21),
    (0x1F5A4, -7), (0x1F5A8, 4), (0x1F5FA, -5), (0x1F5FB, -12), (0x1F638, -5), (0x1F639, -5), (0x1F63A, -5),
    (0x1F63B, -5), (0x1F63C, -5), (0x1F63D, -5), (0x1F63E, -5), (0x1F63F, -5), (0x1F640, -5), (0x1F649, -4),
    (0x1F64C, -9), (0x1F681, -5), (0x1F684, -11), (0x1F685, -9), (0x1F688, -9), (0x1F68C, -9), (0x1F68E, -5),
    (0x1F690, -14), (0x1F691, -7), (0x1F693, -9), (0x1F694, -7), (0x1F695, -11), (0x1F696, -12), (0x1F697, -11),
    (0x1F698, -12), (0x1F699, -5), (0x1F69A, -7), (0x1F69B, -4), (0x1F69C, -7), (0x1F69D, -9), (0x1F6A0, -4),
    (0x1F6A1, -4), (0x1F6A2, -3), (0x1F6A4, -19), (0x1F6A5, 4), (0x1F6A7, -7), (0x1F6B2, -12), (0x1F6CC, -12),
    (0x1F6CF, -14), (0x1F6D6, -4), (0x1F6E5, -11), (0x1F6F3, -7), (0x1F6F4, -5), (0x1F6F5, -12), (0x1F6F6, -12),
    (0x1F6F7, -14), (0x1F6F8, -5), (0x1F6FA, -7), (0x1F6FB, -16), (0x1F90D, -7), (0x1F90E, -7), (0x1F90F, -5),
    (0x1F91B, -11), (0x1F91C, -11), (0x1F91D, -7), (0x1F932, -12), (0x1F939, -4), (0x1F943, -4), (0x1F945, -14),
    (0x1F94C, -8), (0x1F961, -7), (0x1F96C, -3), (0x1F97C, -7), (0x1F97E, -12), (0x1F97F, -34), (0x1F980, -5),
    (0x1F98F, -12), (0x1F994, -10), (0x1F996, -4), (0x1F99A, -4), (0x1F99B, -18), (0x1F99D, -9), (0x1F9A1, -20),
    (0x1F9A3, -4), (0x1F9A5, -4), (0x1F9A6, -5), (0x1F9AC, -8), (0x1F9AD, -11), (0x1F9AE, -7), (0x1F9B2, -5),
    (0x1F9B6, -14), (0x1F9BD, 4), (0x1F9C7, -11), (0x1F9C8, -17), (0x1F9CE, -7), (0x1F9E1, -7), (0x1F9E5, -7),
    (0x1F9F0, -7), (0x1F9F6, -4), (0x1FA72, -16), (0x1FA73, -4), (0x1FA75, -7), (0x1FA76, -7), (0x1FA77, -7),
    (0x1FA97, -6), (0x1FAA3, -11), (0x1FAA4, -9), (0x1FAAA, -18), (0x1FAB2, -3), (0x1FAB8, 3), (0x1FAD6, -5),
    (0x1FAE6, -3), (0x1FAEF, 3), (0x1FAF6, -14),
];

/// How far this emoji's own picture is to be lifted, for one pixel of font size
fn lift(emoji: &str) -> f32 {
    if !cfg!(target_os = "windows") {
        return LIFT;
    }
    let first = emoji.chars().next().map_or(0, u32::from);
    let own = OFF
        .binary_search_by_key(&first, |(c, _)| *c)
        .map_or(0, |i| OFF[i].1);
    LIFT - f32::from(own) / 100.
}

/// A character, never a custom emoji's id, at `size` pixels.
pub fn unicode(emoji: &str, size: f32) -> AnyElement {
    if let Some(flag) = super::flag_emoji::key(emoji).and_then(super::flag_emoji::image) {
        return img(flag)
            .size(px(size))
            .flex_none()
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element();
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
                .top(px(-lift(emoji) * FILL * size))
                .text_size(px(size * FILL))
                .line_height(px(size))
                .when(cfg!(target_os = "windows"), |d| {
                    d.font_family("Segoe UI Emoji")
                })
                .child(emoji.to_owned()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_pictures_are_lifted_more() {
        assert!(OFF.windows(2).all(|w| w[0].0 < w[1].0));
        if cfg!(target_os = "windows") {
            assert!(lift("🎮") > lift("🔴"));
            assert_eq!(lift("🔴"), LIFT);
            // the heart with its variation sign
            assert!(lift("❤\u{fe0f}") > LIFT);
        }
    }
}

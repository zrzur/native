//! (lane pagesx) Small design parts of `components/ui/components/design`:
//! `RollingCount.tsx` (a number that rolls to its new value) and
//! `BrandName.tsx` (the product name as text). `FlockDots.tsx` is
//! `kit::presence::flock_dots`.

use gpui::{FontWeight, Hsla, IntoElement, ParentElement, Styled, div, px};
use zrzur_i18n::t;

/// `RollingCount` (in the kit: badges roll with it).
pub use zrzur_ui_kit::rolling::rolling_count;

/// `BrandName`: «زرزور» in Arabic, "Zrzur" in every other language; 22/700,
/// line 30, `--z-header-primary`.
pub fn brand_name(color: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .line_height(px(30.))
        .text_color(color)
        .whitespace_nowrap()
        .child(t("Zrzur").into_owned())
}

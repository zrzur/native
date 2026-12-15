//! (lane setx) One door for text direction, app-wide.
//!
//! GPUI wraps a paragraph in reading order but shapes every line with a
//! left-to-right base. In Arabic that put the full stop at the left end,
//! a Latin brand ("Zrzur Voice") at the wrong end of its sentence, and
//! dates ("14 ديسمبر 2026") in the wrong order. The web gets this from
//! `dir="rtl"` on the page and `dir="auto"` on user text.
//!
//! - [`says`]: a sentence of the interface (a translation). In Arabic it
//!   reads right to left: one script only, it keeps the cheap string (with
//!   RIGHT-TO-LEFT MARKs at both ends, so truncation still works); mixed
//!   with Latin words, it is laid out by [`BidiText`] with a right-to-left
//!   base. In the other languages it is drawn as it is, unless it is
//!   Arabic text (then it reads right to left as well).
//! - [`auto`]: text people wrote (names, descriptions, topics): its own
//!   first strong letter picks the direction, like `dir="auto"`.
//! - [`line`]: the string form of [`says`] for one-line places that take a
//!   string (dates, titles in a `truncate()`): RLMs only.

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId,
    Pixels, ShapedLine, SharedString, TextAlign, Window, point, px, size,
};
use zrzur_bidi::{BaseDirection, Direction, first_strong_direction};

use super::bidi_text::BidiText;
use super::is_rtl;

const RLM: char = '\u{200F}';
const LRM: char = '\u{200E}';

/// A stable id from the text, so the laid-out lines are kept between frames.
fn id_of(s: &str) -> ElementId {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    ElementId::NamedInteger("dir-text".into(), h.finish())
}

/// Letters of both directions in one text.
fn mixed(s: &str) -> bool {
    has_rtl(s) && zrzur_bidi::has_letter_of(s, Direction::Ltr)
}

fn has_rtl(s: &str) -> bool {
    zrzur_bidi::has_letter_of(s, Direction::Rtl)
}

/// RLMs around a text that reads right to left; anything else unchanged.
pub fn line(s: impl AsRef<str>) -> SharedString {
    let s = s.as_ref();
    if s.is_empty() || s.starts_with(RLM) {
        return SharedString::from(s.to_owned());
    }
    let rtl = match first_strong_direction(s) {
        Some(d) => d.is_rtl() || (is_rtl() && has_rtl(s)),
        // numbers and times alone: joined into ranges ("14:00–15:00"),
        // marks around each piece would swap them
        None => false,
    };
    if rtl { format!("{RLM}{s}{RLM}").into() } else { SharedString::from(s.to_owned()) }
}

/// One line people wrote (a name, a topic, a status), still a string, so
/// `truncate()` works: the direction of its first strong letter, like
/// `dir="auto"`. Mixed Arabic and Latin is put in visual order.
pub fn auto_line(s: impl AsRef<str>) -> SharedString {
    let s = s.as_ref();
    if s.starts_with(RLM) || s.starts_with(LRM) {
        return SharedString::from(s.to_owned());
    }
    if mixed(s) {
        let fallback = if is_rtl() { Direction::Rtl } else { Direction::Ltr };
        return visual(s, BaseDirection::Auto { fallback });
    }
    if first_strong_direction(s).is_some_and(|d| d.is_rtl()) {
        format!("{RLM}{s}{RLM}").into()
    } else {
        SharedString::from(s.to_owned())
    }
}

/// A one-line interface sentence, still a string (it truncates): in
/// Arabic, a sentence mixing Latin words is put in visual order.
pub fn says_line(s: impl AsRef<str>) -> SharedString {
    let s = s.as_ref();
    if is_rtl() && mixed(s) && !s.starts_with(RLM) && !s.starts_with(LRM) {
        return visual(s, BaseDirection::Fixed(Direction::Rtl));
    }
    line(s)
}

/// The first line of `s` as a string in visual order, left to right: each
/// run between marks of its own direction, so GPUI's left-to-right
/// shaping keeps the order and the edge punctuation of every run. A
/// truncated right-to-left line loses its logical end on the left.
fn visual(s: &str, base: BaseDirection) -> SharedString {
    let options = zrzur_bidi::LayoutOptions { base, max_width: f32::INFINITY, atoms: &[] };
    let layout = zrzur_bidi::layout_paragraph(s, &options, |slice, _| slice.chars().count() as f32);
    let Some(first) = layout.lines.first() else { return SharedString::default() };
    let mut out = String::with_capacity(s.len() + 16);
    // a leading mark: the text is settled (see `says`)
    out.push(if first.direction.is_rtl() { RLM } else { LRM });
    for run in first.runs.iter().filter(|r| !r.is_trailing_whitespace) {
        let mark = if run.is_rtl { RLM } else { LRM };
        out.push(mark);
        out.push_str(&s[run.range.clone()]);
        out.push(mark);
    }
    out.into()
}

/// A sentence of the interface, in the interface's direction.
pub fn says(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    // already settled by `line` / `auto_line` / `says_line`
    if s.starts_with(RLM) || s.starts_with(LRM) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    if is_rtl() && mixed(s) {
        return BidiText::new(id_of(s), s.to_owned()).base(BaseDirection::Fixed(Direction::Rtl)).into_any_element();
    }
    line(s).into_any_element()
}

/// Text people wrote: the direction of its own first strong letter.
pub fn auto(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    if !mixed(s) && !s.contains('\n') {
        return line(s).into_any_element();
    }
    let fallback = if is_rtl() { Direction::Rtl } else { Direction::Ltr };
    BidiText::new(id_of(s), s.to_owned()).base(BaseDirection::Auto { fallback }).into_any_element()
}

/// (lane setx, round 8) One line with Arabic in it that ends in an ellipsis
/// when it does not fit, the way the web's `text-overflow: ellipsis` does
/// in a right-to-left line: the logical end is cut and the ellipsis sits on
/// the left. GPUI's own truncation cuts the end of the string but puts the
/// ellipsis on the right of a right-to-left run. Here the longest prefix
/// that fits (with the ellipsis) is found by shaping, then drawn in visual
/// order ([`visual`]) at the start side of the box.
pub struct OneLine {
    text: SharedString,
    base: BaseDirection,
}

const ELLIPSIS: char = '\u{2026}';

/// Shape `vis` (a [`visual`] string) in the current text style.
fn shape_visual(vis: &SharedString, window: &mut Window) -> (ShapedLine, Pixels) {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = window.pixel_snap(style.line_height.to_pixels(font_size.into(), window.rem_size()));
    let mut run = style.to_run(vis.len());
    // Arabic has no italic: the synthesized face paints wrong glyphs (bidi_text.rs)
    run.font.style = gpui::FontStyle::Normal;
    let shaped = window.text_system().shape_line(vis.clone(), font_size, &[run], None);
    (shaped, line_height)
}

impl OneLine {
    /// The text that fits `width`, in visual order, and whether it reads right to left.
    fn fit(&self, width: Pixels, window: &mut Window) -> (ShapedLine, Pixels, bool) {
        let rtl = match self.base {
            BaseDirection::Fixed(d) => d.is_rtl(),
            BaseDirection::Auto { fallback } => first_strong_direction(&self.text).unwrap_or(fallback).is_rtl(),
        };
        let (shaped, lh) = shape_visual(&visual(&self.text, self.base), window);
        if shaped.width <= width {
            return (shaped, lh, rtl);
        }
        let ends: Vec<usize> = self.text.char_indices().map(|(i, _)| i).skip(1).collect();
        let (mut lo, mut hi) = (0usize, ends.len());
        let mut best = None;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let cut = format!("{}{ELLIPSIS}", self.text[..ends[mid]].trim_end());
            let (line, _) = shape_visual(&visual(&cut, self.base), window);
            if line.width <= width {
                best = Some(line);
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let line = best.unwrap_or_else(|| shape_visual(&SharedString::from(ELLIPSIS.to_string()), window).0);
        (line, lh, rtl)
    }
}

impl Element for OneLine {
    type RequestLayoutState = ();
    type PrepaintState = Option<(ShapedLine, Pixels, bool)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let full = visual(&self.text, self.base);
        let layout_id = window.request_measured_layout(gpui::Style::default(), move |known, available, window, _cx| {
            let (shaped, lh) = shape_visual(&full, window);
            let width = match (known.width, available.width) {
                (Some(w), _) => w,
                (None, AvailableSpace::Definite(w)) => shaped.width.min(w),
                (None, AvailableSpace::MinContent) => px(0.),
                (None, AvailableSpace::MaxContent) => shaped.width,
            };
            size(width.ceil(), lh)
        });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        Some(self.fit(bounds.size.width, window))
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((line, lh, rtl)) = state.take() else { return };
        let x = if rtl { bounds.origin.x + bounds.size.width - line.width } else { bounds.origin.x };
        let _ = line.paint(point(x, bounds.origin.y), lh, TextAlign::Left, None, window, cx);
    }
}

fn bare(s: &str) -> SharedString {
    s.trim_matches(|c| c == RLM || c == LRM).to_owned().into()
}

/// [`says_line`] that ends in an ellipsis on the correct side when it
/// overflows. Text without Arabic stays a plain string: the parent's
/// `truncate()` handles it.
pub fn says_one(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    let base = if is_rtl() { BaseDirection::Fixed(Direction::Rtl) } else { BaseDirection::Auto { fallback: Direction::Ltr } };
    OneLine { text: bare(s), base }.into_any_element()
}

/// [`auto_line`] that ends in an ellipsis on the correct side when it overflows.
pub fn auto_one(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    let fallback = if is_rtl() { Direction::Rtl } else { Direction::Ltr };
    OneLine { text: bare(s), base: BaseDirection::Auto { fallback } }.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_needs_both() {
        assert!(mixed("الدردشة في Zrzur Voice"));
        assert!(!mixed("مرحبا 2026."));
        assert!(!mixed("Hello."));
    }

    #[test]
    fn visual_order_of_a_mixed_line() {
        let v = visual("زرزور Native", BaseDirection::Auto { fallback: Direction::Ltr });
        let plain: String = v.chars().filter(|c| *c != RLM && *c != LRM).collect();
        assert!(plain.starts_with("Native"), "{plain:?}");
    }
}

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
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, ShapedLine, SharedString, TextAlign, Window,
    point, px, size,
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

/// Arabic (or another right-to-left script) in `s`: a box holding [`says_one`]
/// or [`auto_one`] then lays it out as a flex row.
pub fn has_arabic(s: &str) -> bool {
    has_rtl(s)
}

pub fn has_rtl(s: &str) -> bool {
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
    if rtl {
        format!("{RLM}{s}{RLM}").into()
    } else {
        SharedString::from(s.to_owned())
    }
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
        let fallback = if is_rtl() {
            Direction::Rtl
        } else {
            Direction::Ltr
        };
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
    // (lane sweep) the other way round too: in a left-to-right interface
    // GPUI turned an Arabic name in a Latin line round ("زرزور Native")
    if !is_rtl() && mixed(s) && !s.contains('\n') && !s.starts_with(RLM) && !s.starts_with(LRM) {
        return visual(s, BaseDirection::Fixed(Direction::Ltr));
    }
    line(s)
}

/// A picture or screen size, width first in every language: between Arabic
/// words the bidi rules turned "1920×1080" into "1080×1920".
pub fn w_by_h(w: impl std::fmt::Display, h: impl std::fmt::Display) -> String {
    format!("\u{2066}{w}×{h}\u{2069}")
}

/// The first line of `s` as a string in visual order, left to right: each
/// run between marks of its own direction, so GPUI's left-to-right
/// shaping keeps the order and the edge punctuation of every run. A
/// truncated right-to-left line loses its logical end on the left.
fn visual(s: &str, base: BaseDirection) -> SharedString {
    let (rtl, runs) = visual_runs(s, base);
    join_runs(rtl, &runs, None)
}

/// Text already arranged by [`line`], [`auto_line`] or [`says_line`] (a
/// direction mark at its start and at its end), or marked left to right by
/// its caller.
fn settled(s: &str) -> bool {
    s.starts_with(LRM) || (s.starts_with(RLM) && (s.ends_with(RLM) || s.ends_with(LRM)))
}

/// A sentence that only got marks around it (`home_kit::says`): without
/// them, so [`says`] lays out one that mixes Latin words or wraps. As it was,
/// "… يستخدم تطبيقك PKCE." showed its last word first.
pub fn unmarked(s: &str) -> &str {
    s.strip_prefix(RLM)
        .and_then(|r| r.strip_suffix(RLM))
        .filter(|r| !r.contains(RLM) && !r.contains(LRM))
        .unwrap_or(s)
}

/// A sentence of the interface, in the interface's direction.
pub fn says(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    // already settled by `line` / `auto_line` / `says_line` (a mark at both
    // ends). (fixE) A translation that only starts with an RLM (ar
    // "\u{200F}BattleTag الخاص بك…", so a browser reads it right to left)
    // is not settled: drawn as it was, its full stop sat on the right.
    if settled(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    let s = s
        .strip_prefix(RLM)
        .filter(|r| !r.contains(RLM) && !r.contains(LRM))
        .unwrap_or(s);
    // GPUI also misorders a wrapped Arabic sentence with numbers (lines
    // swapped, round 8, plus.rs consent): long or numbered ones get BidiText
    let laid_out = mixed(s)
        || (has_rtl(s) && (s.chars().any(|c| c.is_ascii_digit()) || s.chars().count() > 60));
    if is_rtl() && laid_out {
        return BidiText::new(id_of(s), s.to_owned())
            .base(BaseDirection::Fixed(Direction::Rtl))
            .into_any_element();
    }
    // (lane sweep) a left-to-right interface with an Arabic name in it
    // ("Roles in Native زرزور"): laid out with a left-to-right base, else
    // GPUI turns the name round
    if !is_rtl() && mixed(s) {
        return BidiText::new(id_of(s), s.to_owned())
            .base(BaseDirection::Fixed(Direction::Ltr))
            .into_any_element();
    }
    // (qa27) a short Arabic sentence that wraps: GPUI breaks the shaped
    // right-to-left line from its visual left, so the sentence's end came
    // first ("ريشًا، وافتح الميزات للجميع" above "أهدِ هذا السيرفر"). Where it
    // may wrap it is laid out by `BidiText`; in a one-line box the marked
    // string stays (it truncates).
    if has_rtl(s) && first_strong_direction(s).is_some_and(|d| d.is_rtl()) {
        return Wraps {
            text: SharedString::from(s.to_owned()),
        }
        .into_any_element();
    }
    line(s).into_any_element()
}

/// (qa27) [`says`] of a right-to-left sentence, decided where the parents'
/// text style is known: in a box that keeps one line (`whitespace_nowrap`,
/// `truncate`, `line_clamp`) the marked string of [`line`]; anywhere else
/// [`BidiText`] with a right-to-left base, sized like the plain string
/// ([`BidiText::plain_min_content`]) and centred in a `text_center` box.
struct Wraps {
    text: SharedString,
}

impl Element for Wraps {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let style = window.text_style();
        let one_line = style.white_space == gpui::WhiteSpace::Nowrap
            || style.text_overflow.is_some()
            || style.line_clamp.is_some();
        let mut child = if one_line {
            line(&self.text).into_any_element()
        } else {
            BidiText::new(id_of(&self.text), self.text.clone())
                .base(BaseDirection::Fixed(Direction::Rtl))
                .plain_min_content()
                .into_any_element()
        };
        let layout_id = child.request_layout(window, cx);
        (layout_id, child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

/// (lane sweep) A short interface sentence that may wrap (a dialog title):
/// in Arabic always laid out by `BidiText`, so a wrapped line keeps its
/// first word on the first line ("أتريد تسجيل الخروج …؟").
pub fn says_wrap(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if is_rtl() && has_rtl(s) && !s.starts_with(RLM) && !s.starts_with(LRM) {
        return BidiText::new(id_of(s), s.to_owned())
            .base(BaseDirection::Fixed(Direction::Rtl))
            .into_any_element();
    }
    says(s)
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
    let fallback = if is_rtl() {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    // (fixE) every line starts on the interface's side, each read in its
    // own order (Maher 2026-12-18): Arabic lines on the left in English
    BidiText::new(id_of(s), s.to_owned())
        .base(BaseDirection::Auto { fallback })
        .align(Some(fallback))
        .into_any_element()
}

/// [`auto`] for a text of several lines: also one in Arabic alone starts on the
/// interface's side and may be cut after any line.
pub fn auto_wrap(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return auto(s);
    }
    let fallback = if is_rtl() {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    BidiText::new(id_of(s), s.to_owned())
        .base(BaseDirection::Auto { fallback })
        .align(Some(fallback))
        .into_any_element()
}

/// [`auto`] in a card that starts on one side (`rtl`): ordered in its own
/// direction, every line on the card's side (put it in a box aligned to
/// that side: a plain string takes the box's `text_right`).
pub fn auto_at(s: impl AsRef<str>, rtl: bool) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) || (!mixed(s) && !s.contains('\n')) {
        return auto(s);
    }
    let fallback = if is_rtl() {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    let side = if rtl { Direction::Rtl } else { Direction::Ltr };
    BidiText::new(id_of(s), s.to_owned())
        .base(BaseDirection::Auto { fallback })
        .align(Some(side))
        .into_any_element()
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
    /// Drawn at the start of the app's direction (a name in a row), not at
    /// the side its own letters read from
    at_start: bool,
}

const ELLIPSIS: char = '\u{2026}';

/// Shape `vis` (a [`visual`] string) in the current text style.
fn shape_visual(vis: &SharedString, window: &mut Window) -> (ShapedLine, Pixels) {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = window.pixel_snap(
        style
            .line_height
            .to_pixels(font_size.into(), window.rem_size()),
    );
    let mut run = style.to_run(vis.len());
    // Arabic has no italic: the synthesized face paints wrong glyphs (bidi_text.rs)
    run.font.style = gpui::FontStyle::Normal;
    let shaped = window
        .text_system()
        .shape_line(vis.clone(), font_size, &[run], None);
    (shaped, line_height)
}

impl OneLine {
    /// The text that fits `width`, in visual order, and whether it reads
    /// right to left. (fixE) The logical end is cut, like a string's end in
    /// any other language: "القرآن الكريم | Holy Quran" keeps
    /// "القرآن الكريم | Holy…", not the visual left edge's "…an" (glyphs
    /// taken off the left of a right-to-left line kept the tail of its
    /// Latin words and cut the start of the name). The ellipsis is a
    /// neutral at the end, so it sits where the line ends (left in Arabic).
    fn fit(&self, width: Pixels, window: &mut Window) -> (ShapedLine, Pixels, bool) {
        let (rtl, runs) = visual_runs(&self.text, self.base);
        let (shaped, lh) = shape_visual(&join_runs(rtl, &runs, None), window);
        if shaped.width <= width {
            return (shaped, lh, rtl);
        }
        let (rtl, cut) = cut_logical(&self.text, self.base, |vis| {
            shape_visual(vis, window).0.width <= width
        });
        (shape_visual(&cut, window).0, lh, rtl)
    }
}

/// The longest start of `text` (whole graphemes, trailing spaces dropped)
/// that `fits` with an ellipsis after it, in visual order, and whether the
/// line reads right to left (the direction of the whole text).
fn cut_logical(
    text: &str,
    base: BaseDirection,
    mut fits: impl FnMut(&SharedString) -> bool,
) -> (bool, SharedString) {
    use unicode_segmentation::UnicodeSegmentation;
    let (rtl, _) = visual_runs(text, base);
    let fixed = BaseDirection::Fixed(if rtl { Direction::Rtl } else { Direction::Ltr });
    let ends: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(i, g)| i + g.len())
        .collect();
    let build = |k: usize| -> SharedString {
        let kept = if k == 0 {
            ""
        } else {
            text[..ends[k - 1]].trim_end()
        };
        let (_, runs) = visual_runs(&format!("{kept}{ELLIPSIS}"), fixed);
        join_runs(rtl, &runs, None)
    };
    // the most graphemes kept that fit (none: the ellipsis alone)
    let (mut lo, mut hi) = (0usize, ends.len().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&build(mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (rtl, build(lo))
}

/// The first line's runs in visual order, left to right (text of each in
/// logical order), and whether the line reads right to left.
fn visual_runs(s: &str, base: BaseDirection) -> (bool, Vec<(String, bool)>) {
    let options = zrzur_bidi::LayoutOptions {
        base,
        max_width: f32::INFINITY,
        atoms: &[],
    };
    let layout = zrzur_bidi::layout_paragraph(s, &options, |slice, _| slice.chars().count() as f32);
    let Some(first) = layout.lines.first() else {
        return (false, Vec::new());
    };
    let runs = first
        .runs
        .iter()
        .filter(|r| !r.is_trailing_whitespace)
        .map(|r| (s[r.range.clone()].to_owned(), r.is_rtl))
        .collect();
    (first.direction.is_rtl(), runs)
}

/// Runs joined for GPUI's left-to-right shaping, each between marks of its
/// own direction; `ellipsis`: an ellipsis on the left (`Some(true)`) or the
/// right (`Some(false)`).
fn join_runs(rtl: bool, runs: &[(String, bool)], ellipsis: Option<bool>) -> SharedString {
    let mut out = String::new();
    out.push(if rtl { RLM } else { LRM });
    if ellipsis == Some(true) {
        out.extend([LRM, ELLIPSIS, LRM]);
    }
    let mut before = None;
    for (text, run_rtl) in runs {
        // the runs are in order already: isolate marks cut off from their
        // partner would only confuse the shaper
        let text: String = text
            .chars()
            .filter(|c| !('\u{2066}'..='\u{2069}').contains(c))
            .collect();
        if text.is_empty() {
            continue;
        }
        // two runs of one direction side by side (an isolated "#name" next to
        // Arabic words) stay two: shaped as one they changed places
        if before == Some(*run_rtl) {
            out.push(if *run_rtl { LRM } else { RLM });
        }
        before = Some(*run_rtl);
        let mark = if *run_rtl { RLM } else { LRM };
        out.push(mark);
        out.push_str(&text);
        out.push(mark);
    }
    if ellipsis == Some(false) {
        out.extend([LRM, ELLIPSIS, LRM]);
    }
    out.into()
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
        // (lane sweep) measured here, where the parents' text style (size,
        // weight) is in force; in the layout callback it is not, and a bold
        // 18 px title was measured at the base size and cut ("الدور...")
        let (shaped, lh) = shape_visual(&full, window);
        let layout_id = window.request_measured_layout(
            gpui::Style::default(),
            move |known, available, _window, _cx| {
                let (shaped, lh) = (&shaped, lh);
                let width = match (known.width, available.width) {
                    (Some(w), _) => w,
                    (None, AvailableSpace::Definite(w)) => shaped.width.min(w),
                    (None, AvailableSpace::MinContent) => px(0.),
                    (None, AvailableSpace::MaxContent) => shaped.width,
                };
                size(width.ceil(), lh)
            },
        );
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
        let Some((line, lh, rtl)) = state.take() else {
            return;
        };
        let right = if self.at_start { is_rtl() } else { rtl };
        let x = if right {
            bounds.origin.x + bounds.size.width - line.width
        } else {
            bounds.origin.x
        };
        let _ = line.paint(
            point(x, bounds.origin.y),
            lh,
            TextAlign::Left,
            None,
            window,
            cx,
        );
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
    let base = if is_rtl() {
        BaseDirection::Fixed(Direction::Rtl)
    } else {
        BaseDirection::Auto {
            fallback: Direction::Ltr,
        }
    };
    OneLine {
        text: bare(s),
        base,
        at_start: false,
    }
    .into_any_element()
}

/// [`auto_line`] that ends in an ellipsis on the correct side when it overflows.
pub fn auto_one(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    let fallback = if is_rtl() {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    OneLine {
        text: bare(s),
        base: BaseDirection::Auto { fallback },
        at_start: false,
    }
    .into_any_element()
}

/// [`auto_one`] for a name in a row: read in its own direction, drawn at
/// the start of the app's (an Arabic name in a German list sat at the far
/// right, away from its picture)
pub fn name_one(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    let fallback = if is_rtl() {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    OneLine {
        text: bare(s),
        base: BaseDirection::Auto { fallback },
        at_start: true,
    }
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_come_off_a_whole_sentence_only() {
        assert_eq!(unmarked("\u{200F}تطبيقك PKCE.\u{200F}"), "تطبيقك PKCE.");
        assert_eq!(
            unmarked("\u{200F}BattleTag الخاص بك"),
            "\u{200F}BattleTag الخاص بك"
        );
        // runs already in visual order keep their marks
        let runs = "\u{200F}أ\u{200F}\u{200E}b\u{200E}\u{200F}ج\u{200F}";
        assert_eq!(unmarked(runs), runs);
        assert_eq!(unmarked("Hello."), "Hello.");
    }

    #[test]
    fn mixed_needs_both() {
        assert!(mixed("الدردشة في Zrzur Voice"));
        assert!(!mixed("مرحبا 2026."));
        assert!(!mixed("Hello."));
    }

    #[test]
    fn a_long_arabic_name_loses_its_logical_end() {
        let name = "القرآن الكريم | Holy Quran";
        let plain = |v: &SharedString| {
            v.chars()
                .filter(|c| *c != RLM && *c != LRM)
                .collect::<String>()
        };
        // room for 20 characters: the start of the name stays
        let (rtl, cut) = cut_logical(
            name,
            BaseDirection::Auto {
                fallback: Direction::Ltr,
            },
            |v| plain(v).chars().count() <= 20,
        );
        assert!(rtl);
        let shown = plain(&cut);
        assert!(
            shown.contains("القرآن الكريم")
                && shown.contains("Hol")
                && !shown.contains("an…")
                && !shown.contains("…an"),
            "{shown:?}"
        );
        assert!(
            shown.starts_with(ELLIPSIS),
            "the ellipsis ends the line on the left: {shown:?}"
        );
        // a Latin name keeps its start too, the ellipsis on the right
        let (rtl, cut) = cut_logical(
            "Zrzur Developers",
            BaseDirection::Auto {
                fallback: Direction::Ltr,
            },
            |v| plain(v).chars().count() <= 8,
        );
        assert!(!rtl);
        assert_eq!(plain(&cut), "Zrzur D…");
    }

    #[test]
    fn visual_order_of_a_mixed_line() {
        let v = visual(
            "زرزور Native",
            BaseDirection::Auto {
                fallback: Direction::Ltr,
            },
        );
        let plain: String = v.chars().filter(|c| *c != RLM && *c != LRM).collect();
        assert!(plain.starts_with("Native"), "{plain:?}");
    }

    #[test]
    fn a_size_keeps_its_width_first() {
        let v = visual(
            &format!("الشاشة 1 · {}", w_by_h(1920, 1080)),
            BaseDirection::Fixed(Direction::Rtl),
        );
        assert!(v.contains("1920×1080"), "{v:?}");
        assert!(v.find("1920").unwrap() < v.find("الشاشة").unwrap(), "{v:?}");
    }

    #[test]
    fn an_isolated_name_stays_behind_its_word() {
        let v = visual(
            "العضو Quran 3 في \u{2068}#غرفة الاستماع\u{2069}",
            BaseDirection::Fixed(Direction::Rtl),
        );
        let at = |w: &str| v.find(w).unwrap_or_else(|| panic!("{w} in {v:?}"));
        // left to right: the room, "in", the name, "the member"
        assert!(
            at("غرفة") < at("في") && at("في") < at("Quran") && at("Quran") < at("العضو"),
            "{v:?}"
        );
        assert!(
            v[at("الاستماع")..at("في")].contains(LRM),
            "the room and \"in\" are two runs: {v:?}"
        );
        assert!(!v.contains('\u{2068}') && !v.contains('\u{2069}'), "{v:?}");
    }
}

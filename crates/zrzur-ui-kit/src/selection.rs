//! Selecting message text with the mouse, and copying it: the browser's
//! text selection, which the web gets for free.
//!
//! The window-wide part comes from `gpui_base`: `Root` draws the
//! `TextSelectionLayer` that follows the press and the drag, orders the
//! selectable paragraphs (`document_order`), works out which of them a drag
//! covers, clears the selection on the next press, scrolls the list while a
//! drag holds at its edge, and copies on Ctrl+C (`Root`'s `Copy`; a text
//! field with nothing selected passes it on). Each paragraph drawn by
//! [`super::bidi_text::BidiText`] with `.selectable(order)` takes part here:
//! it reports where it is, turns the two ends of the drag into a logical
//! range of its own text (so a selection in mixed Arabic and Latin text is
//! what a browser selects: the characters between the two ends, which may
//! paint as several pieces on one line), paints it under the glyphs, and
//! hands the selected words to the copy. A double click selects a word, a
//! triple click the paragraph.
//!
//! Nothing runs while nothing is selected beyond reporting the paragraph's
//! box each frame and one mouse listener.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, GlobalElementId, Hitbox, MouseButton, MouseDownEvent,
    Pixels, SharedString, Subscription, Window, fill, point, px, size,
};
use gpui_base::{
    TextSelection, TextSelectionCoverage, TextSelectionHandle, TextSelectionRegistration,
};
use unicode_segmentation::UnicodeSegmentation as _;
use zrzur_bidi::{ParagraphLayout, PositionedCluster};

use super::bidi_text::Piece;

/// What a selectable paragraph laid out: its text, lines and shaped
/// pieces. All shared, cheap to clone.
#[derive(Clone)]
pub struct Geometry {
    pub text: SharedString,
    pub layout: Rc<ParagraphLayout>,
    pub pieces: Rc<Vec<Piece>>,
    pub line_height: f32,
    /// The width the lines are aligned in.
    pub available: f32,
    /// The side the lines start on (`BidiText::align`).
    pub align: Option<zrzur_bidi::Direction>,
    /// (qa27) Lines centred (`text-align: center`, no `align`).
    pub centre: bool,
}

/// What the copy and the clear see of a paragraph.
#[derive(Default)]
struct Shared {
    text: SharedString,
    /// The range of the window selection, as last painted.
    range: Option<Range<usize>>,
    /// A word or paragraph picked by a double or triple click.
    local: Option<Range<usize>>,
}

/// A paragraph's part in the window selection, kept in its element state.
pub struct Participant {
    handle: TextSelectionHandle,
    shared: Rc<RefCell<Shared>>,
    _refresh: Subscription,
}

impl Participant {
    fn new(window: &Window, cx: &mut App) -> Self {
        let handle = TextSelectionHandle::new("", cx);
        let shared: Rc<RefCell<Shared>> = Rc::default();
        let copy = shared.clone();
        handle.copy_with(
            move |_| {
                let s = copy.borrow();
                match s.local.clone().or_else(|| s.range.clone()) {
                    Some(r)
                        if r.end <= s.text.len()
                            && s.text.is_char_boundary(r.start)
                            && s.text.is_char_boundary(r.end) =>
                    {
                        s.text[r].to_owned()
                    }
                    _ => String::new(),
                }
            },
            cx,
        );
        let clear = shared.clone();
        handle.clear_with(
            move |_| {
                let mut s = clear.borrow_mut();
                s.local = None;
                s.range = None;
            },
            cx,
        );
        let refresh = handle.refresh_window_on_change(window, cx);
        Self {
            handle,
            shared,
            _refresh: refresh,
        }
    }
}

/// Reading order of a selectable paragraph from its element id
/// (`markdown.rs`: `"{message id}:{block}.{child}…"`): messages by the time
/// in their ULID, then their blocks in order; embeds after the text.
pub fn order_for_id(id: &str) -> u64 {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let (key, rest) = id.split_once(':').unwrap_or((id, ""));
    let digit = |c: u8| {
        ALPHABET
            .iter()
            .position(|a| *a == c.to_ascii_uppercase())
            .map(|v| v as u64)
    };
    let base = if key.len() == 26 && key.bytes().all(|c| digit(c).is_some()) {
        let ms = key
            .bytes()
            .take(10)
            .fold(0u64, |acc, c| acc * 32 + digit(c).unwrap_or(0))
            & ((1 << 48) - 1);
        // two messages in one millisecond: the next ULID character
        (ms << 16) | (digit(key.as_bytes()[10]).unwrap_or(0) << 11)
    } else {
        // not a message: its own small document
        0
    };
    let mut numbers = rest
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u64>().unwrap_or(0));
    let first = numbers.next().unwrap_or(0).min(31);
    let second = numbers.next().unwrap_or(0).min(31);
    let embed = if rest.bytes().any(|c| c.is_ascii_alphabetic()) {
        1024
    } else {
        0
    };
    base | (embed + first * 32 + second).min(2047)
}

/// Prepaint: report the paragraph to the window selection.
pub fn register(
    id: &GlobalElementId,
    order: u64,
    hitbox: &Hitbox,
    bounds: Bounds<Pixels>,
    geo: &Geometry,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = window.with_element_state::<Participant, _>(id, |state, window| {
        let state = state.unwrap_or_else(|| Participant::new(window, cx));
        state.shared.borrow_mut().text = geo.text.clone();
        (state.handle.clone(), state)
    });
    let lh = geo.line_height;
    // the boxes with glyphs: a press beside a short line selects nothing
    let text_bounds = geo
        .layout
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.width > 0.0)
        .map(|(i, l)| {
            let x = super::bidi_text::line_x_in(l, geo.available, geo.align, geo.centre);
            Bounds::new(
                bounds.origin + point(px(x), px(lh * i as f32)),
                size(px(l.width.max(1.0)), px(lh)),
            )
        })
        .collect();
    let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
        .with_document_order(order)
        .with_text_bounds(text_bounds)
        .with_rendered_element(&handle, window, cx);
    handle.register(registration, window, cx);
}

/// Paint: the selection under the glyphs, the text cursor, and the double
/// and triple click.
pub fn paint(
    id: &GlobalElementId,
    hitbox: &Hitbox,
    bounds: Bounds<Pixels>,
    geo: &Geometry,
    window: &mut Window,
    cx: &mut App,
) {
    let (handle, shared) = window.with_element_state::<Participant, _>(id, |state, window| {
        // `register` made it in prepaint
        let state = state.unwrap_or_else(|| Participant::new(window, cx));
        ((state.handle.clone(), state.shared.clone()), state)
    });

    if hitbox.is_hovered(window) {
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
    }

    // the window selection, else a word picked by a double click
    let range = match handle.snapshot(cx) {
        Some(snap) => {
            let me = handle.entity_id();
            let len = geo.text.len();
            let at = |p: gpui::Point<Pixels>| offset_at(geo, f32::from(p.x), f32::from(p.y));
            let mine = if snap.anchor().entity_id() == Some(me) {
                snap.anchor()
            } else {
                snap.cursor()
            };
            let r = match snap.coverage() {
                TextSelectionCoverage::Bounded => {
                    let (a, b) = (
                        at(snap.anchor().content_point()),
                        at(snap.cursor().content_point()),
                    );
                    a.min(b)..a.max(b)
                }
                TextSelectionCoverage::FromStart => 0..at(mine.content_point()),
                TextSelectionCoverage::ToEnd => at(mine.content_point())..len,
                TextSelectionCoverage::Full => 0..len,
            };
            shared.borrow_mut().range = Some(r.clone());
            Some(r)
        }
        None => {
            shared.borrow_mut().range = None;
            shared.borrow().local.clone()
        }
    };
    if let Some(range) = range.filter(|r| !r.is_empty()) {
        let color = super::colors(cx).accent.opacity(0.35);
        for (ix, line) in geo.layout.lines.iter().enumerate() {
            let end = line.range.end.max(line.trailing_whitespace.end);
            if line.range.start >= range.end || end <= range.start {
                continue;
            }
            let positions = positions(geo, ix);
            let x0 = super::bidi_text::line_x_in(line, geo.available, geo.align, geo.centre);
            for span in line.selection_spans(range.clone(), &positions) {
                let origin =
                    bounds.origin + point(px(x0 + span.start), px(geo.line_height * ix as f32));
                window.paint_quad(fill(
                    Bounds::new(origin, size(px(span.end - span.start), px(geo.line_height))),
                    color,
                ));
            }
        }
    }

    // two clicks: the word; three: the paragraph
    let geo = geo.clone();
    let hitbox = hitbox.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble
            || event.button != MouseButton::Left
            || event.click_count < 2
            || !hitbox.is_hovered(window)
        {
            return;
        }
        let p = event.position - bounds.origin;
        let offset = offset_at(&geo, f32::from(p.x), f32::from(p.y));
        let range = if event.click_count == 2 {
            word_at(&geo.text, offset)
        } else {
            0..geo.text.len()
        };
        if range.is_empty() {
            return;
        }
        shared.borrow_mut().local = Some(range);
        handle.set_local_selection(true, cx);
        window.refresh();
    });
}

/// The text selected in the window, in reading order (`None` when nothing is).
pub fn selected_text(window: &mut Window, cx: &mut App) -> Option<String> {
    let text = TextSelection::selected_text(window, cx);
    (!text.trim().is_empty()).then_some(text)
}

/// Whether a drag selected something: a link under it then does not open.
pub fn has_selection(window: &mut Window, cx: &mut App) -> bool {
    TextSelection::has_selection(window, cx)
}

/// The clusters of line `ix` with their exact extents, from the glyph
/// positions of the shaped pieces (line coordinates, visual order).
fn positions(geo: &Geometry, ix: usize) -> Vec<PositionedCluster> {
    let line = &geo.layout.lines[ix];
    // (byte, left, right) of every glyph on the line
    let mut glyphs: Vec<(usize, f32, f32)> = Vec::new();
    for piece in geo.pieces.iter().filter(|p| p.line == ix) {
        let shift = if piece.rtl {
            super::bidi_text::RLM_LEN
        } else {
            0
        };
        let mut xs: Vec<(usize, f32)> = piece
            .shaped
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter())
            .map(|g| (g.index, f32::from(g.position.x)))
            .collect();
        xs.sort_by(|a, b| a.1.total_cmp(&b.1));
        for k in 0..xs.len() {
            let (index, x) = xs[k];
            let next = xs.get(k + 1).map_or(piece.width, |g| g.1).max(x);
            if index < shift || index - shift >= piece.range.len() {
                continue;
            }
            glyphs.push((
                piece.range.start + index - shift,
                piece.x + x,
                piece.x + next,
            ));
        }
    }
    glyphs.sort_by_key(|g| g.0);
    let mut out: Vec<PositionedCluster> = line
        .clusters
        .iter()
        .map(|c| {
            let from = glyphs.partition_point(|g| g.0 < c.range.start);
            let upto = glyphs.partition_point(|g| g.0 < c.range.end);
            let (left, right) = glyphs[from..upto]
                .iter()
                .fold((f32::NAN, f32::NAN), |(l, r), g| (l.min(g.1), r.max(g.2)));
            PositionedCluster {
                range: c.range.clone(),
                is_rtl: c.is_rtl,
                left,
                right,
            }
        })
        .collect();
    // clusters without a glyph (the hanging space at a wrap): zero wide,
    // where the one before ended
    let mut last = 0.0f32;
    for p in &mut out {
        if p.left.is_nan() {
            p.left = last;
            p.right = last;
        }
        last = p.right;
    }
    out
}

/// The text offset at a point given relative to the paragraph: before the
/// first line is its start, after the last its end.
fn offset_at(geo: &Geometry, x: f32, y: f32) -> usize {
    let lines = &geo.layout.lines;
    if y < 0.0 || lines.is_empty() {
        return 0;
    }
    let ix = (y / geo.line_height).floor() as usize;
    if ix >= lines.len() {
        return geo.text.len();
    }
    let line = &lines[ix];
    let positions = positions(geo, ix);
    line.hit_test(
        x - super::bidi_text::line_x_in(line, geo.available, geo.align, geo.centre),
        &positions,
    )
    .offset
    .min(geo.text.len())
}

/// The word at `offset` (a double click): letters and digits with their
/// marks, else the one character there.
fn word_at(text: &str, offset: usize) -> Range<usize> {
    let mut found = None;
    for (start, word) in text.split_word_bound_indices() {
        let end = start + word.len();
        if (start..end).contains(&offset) || (offset == text.len() && end == offset) {
            found = Some((start, word));
            break;
        }
    }
    match found {
        Some((start, word)) if !word.trim().is_empty() => start..start + word.len(),
        _ => offset..offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_mixed_text() {
        let text = "مرحبا Rust world";
        let rust = text.find("Rust").unwrap();
        assert_eq!(word_at(text, rust + 1), rust..rust + 4);
        assert_eq!(word_at(text, 2), 0.."مرحبا".len());
        let space = "مرحبا".len();
        assert_eq!(word_at(text, space), space..space);
    }

    #[test]
    fn order_follows_messages_then_blocks() {
        let a = order_for_id("01JABCDEFG0000000000000000:0");
        let b = order_for_id("01JABCDEFG0000000000000000:1.2");
        let c = order_for_id("01JABCDEFH0000000000000000:0");
        let e = order_for_id("01JABCDEFG0000000000000000:desc:0");
        assert!(a < b && b < c);
        assert!(b < e && e < c);
    }
}

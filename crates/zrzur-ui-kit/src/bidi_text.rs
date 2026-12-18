//! `BidiText`: a paragraph of styled text laid out in its own reading order.
//!
//! GPUI shapes and wraps every line with a left-to-right base direction, so
//! in a right-to-left paragraph a Latin word lands at the wrong end of its
//! line and wrapped lines start on the left. Here `zrzur-bidi` breaks the
//! paragraph into lines and orders each line into visual runs (UAX #9 and
//! #14); every run is then shaped on its own, split further at style and
//! link boundaries, so GPUI never reorders anything across pieces. Lines of
//! a right-to-left paragraph are aligned right.
//!
//! A right-to-left piece is shaped between two RIGHT-TO-LEFT MARKs (strong,
//! zero width): the platform shaper then resolves the neutrals at its edges
//! (`!`, spaces, brackets) to right to left as well, instead of to the
//! left-to-right base it always uses.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, CursorStyle, DispatchPhase, Element, ElementId, FontStyle, GlobalElementId, HighlightStyle,
    Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, ShapedLine, SharedString, TextAlign, TextRun, Window, point, px, size,
};
use zrzur_bidi::{BaseDirection, Direction, LayoutOptions, Line, ParagraphLayout, layout_paragraph};

/// RIGHT-TO-LEFT MARK: 3 bytes in UTF-8.
const RLM: &str = "\u{200F}";
/// Bytes a right-to-left piece's shaped text starts with (selection.rs).
pub const RLM_LEN: usize = RLM.len();

type LinkHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// (lane regress) A picture inside the paragraph (a custom emoji), standing
/// for the text in `range`: one neutral character for the bidi algorithm
/// (the web's `<img>`), never split across lines, `width` wide, centred in
/// a line at least `height` tall. `element` is drawn `width` x `height`.
pub struct InlineObject {
    pub range: Range<usize>,
    pub width: f32,
    pub height: f32,
    pub element: AnyElement,
}

/// A paragraph of text with highlights and clickable links, laid out with
/// a real paragraph direction.
pub struct BidiText {
    id: ElementId,
    text: SharedString,
    base: BaseDirection,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
    on_link: Option<LinkHandler>,
    /// Takes part in the window's text selection, at this reading order
    /// (`selection.rs`).
    selectable: Option<u64>,
    /// Filled by the measure closure in `request_layout`.
    measured: Rc<RefCell<Option<Prepared>>>,
    /// Inline pictures, sorted, not overlapping.
    objects: Vec<InlineObject>,
    /// Objects placed by `prepaint`, painted by `paint`.
    placed: Vec<usize>,
    /// The side every line starts on, whatever its own direction
    /// ([`BidiText::align`]); `None`: the paragraph's direction decides.
    align: Option<Direction>,
}

/// `x` of `line`'s content origin in a box `available` wide: on the side
/// `align` names (the block's `text-align`), else on the start side of the
/// line's own direction.
pub fn line_x(line: &Line, available: f32, align: Option<Direction>) -> f32 {
    match align {
        Some(Direction::Ltr) => 0.0,
        Some(Direction::Rtl) => (available - line.width).max(0.0),
        None => line.aligned_x(available),
    }
}

impl BidiText {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            base: BaseDirection::default(),
            highlights: Vec::new(),
            links: Vec::new(),
            on_link: None,
            selectable: None,
            measured: Rc::default(),
            objects: Vec::new(),
            placed: Vec::new(),
            align: None,
        }
    }

    /// Lines start on this side whatever their own direction reads: an
    /// English paragraph in a card of the Arabic interface lines up on the
    /// right (`text-align: right`) and is still ordered left to right.
    pub fn align(mut self, side: Option<Direction>) -> Self {
        self.align = side;
        self
    }

    /// Inline pictures (custom emoji) in the text, see [`InlineObject`].
    pub fn objects(mut self, mut objects: Vec<InlineObject>) -> Self {
        objects.sort_by_key(|o| o.range.start);
        objects.dedup_by(|b, a| b.range.start < a.range.end);
        self.objects = objects;
        self
    }

    /// Base direction: `Fixed(Rtl)`, `Fixed(Ltr)` or `Auto`.
    pub fn base(mut self, base: BaseDirection) -> Self {
        self.base = base;
        self
    }

    /// Style spans, sorted and not overlapping (as `StyledText` takes them).
    pub fn highlights(mut self, highlights: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        self.highlights = highlights;
        self
    }

    /// Clickable ranges and their URLs.
    pub fn links(mut self, links: Vec<(Range<usize>, String)>) -> Self {
        self.links = links;
        self
    }

    /// Lets the mouse select and copy this text (`selection.rs`); `order`
    /// places it among the other selectable paragraphs.
    pub fn selectable(mut self, order: u64) -> Self {
        self.selectable = Some(order);
        self
    }

    /// Called with the URL of a clicked link.
    pub fn on_link_click(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(f));
        self
    }
}

/// Everything the layout depends on besides the width.
#[derive(Clone, PartialEq)]
struct Key {
    text: SharedString,
    spans: Vec<(Range<usize>, TextRun)>,
    base: BaseDirection,
    font_size: Pixels,
    line_height: Pixels,
    /// Inline objects' ranges and widths.
    objects: Vec<(Range<usize>, f32)>,
}

/// One shaped piece of a visual run: one style, one link at most.
#[derive(Clone)]
pub struct Piece {
    pub line: usize,
    /// Left edge relative to the line's content origin.
    pub x: f32,
    pub width: f32,
    pub range: Range<usize>,
    /// Shaped between two RLMs (see `shaping_text`).
    pub rtl: bool,
    pub shaped: ShapedLine,
    /// Index into the key's objects: this piece is an inline picture (its
    /// `shaped` is one invisible space, for the selection's positions).
    pub object: Option<usize>,
}

/// A layout for one width, shaped and ready to paint.
#[derive(Clone)]
struct Prepared {
    key: Key,
    max_width: f32,
    layout: Rc<ParagraphLayout>,
    pieces: Rc<Vec<Piece>>,
}

impl Prepared {
    /// What the text selection reads (`selection.rs`), lines aligned in `available`.
    fn geometry(&self, available: f32, align: Option<Direction>) -> super::selection::Geometry {
        super::selection::Geometry {
            align,
            text: self.key.text.clone(),
            layout: self.layout.clone(),
            pieces: self.pieces.clone(),
            line_height: f32::from(self.key.line_height),
            available,
        }
    }

    fn content_width(&self) -> f32 {
        self.layout.width()
    }

    /// Does this layout hold for `key` at `width`? A layout made wider than
    /// `width` still holds when every line fits: greedy breaking at `width`
    /// would break at the same places.
    fn fits(&self, key: &Key, width: f32) -> bool {
        &self.key == key
            && ((self.max_width - width).abs() < 0.5 || (self.max_width >= width && self.content_width() <= width + 0.5))
    }
}

#[derive(Default)]
struct State {
    prepared: Option<Prepared>,
    hovered_link: Rc<Cell<Option<usize>>>,
    pressed_link: Rc<Cell<Option<usize>>>,
}

pub struct PrepaintState {
    hitbox: Hitbox,
    prepared: Prepared,
}

impl Element for BidiText {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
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
        let key = self.key(window);
        let slot = self.measured.clone();
        let line_height = f32::from(key.line_height);
        let layout_id = window.request_keyed_measured_layout(gpui::Style::default(), key.clone(), move |known, available, window, _cx| {
            let width = match (known.width, available.width) {
                (Some(w), _) | (None, AvailableSpace::Definite(w)) => f32::from(w),
                (None, AvailableSpace::MinContent) => 0.0,
                (None, AvailableSpace::MaxContent) => f32::INFINITY,
            };
            let reuse = slot.borrow().as_ref().is_some_and(|p| p.fits(&key, width));
            if !reuse {
                *slot.borrow_mut() = Some(prepare(&key, width, window));
            }
            let slot = slot.borrow();
            let prepared = slot.as_ref().expect("prepared above");
            size(px(prepared.content_width().ceil()), px(line_height * prepared.layout.lines.len() as f32))
        });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PrepaintState {
        let key = self.key(window);
        let width = f32::from(bounds.size.width);
        let fresh = self.measured.borrow_mut().take();
        let id = id.expect("BidiText has an id");
        let prepared = window.with_element_state::<State, _>(id, |state, window| {
            let mut state = state.unwrap_or_default();
            // This frame's measurement, else last frame's, else lay out now.
            let prepared = [fresh, state.prepared.take()]
                .into_iter()
                .flatten()
                .find(|p| p.fits(&key, width))
                .unwrap_or_else(|| prepare(&key, width, window));
            state.prepared = Some(prepared.clone());
            (prepared, state)
        });
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        if let Some(order) = self.selectable {
            super::selection::register(id, order, &hitbox, bounds, &prepared.geometry(width, self.align), window, cx);
        }
        // inline pictures: each laid out on its own at its atom's place
        self.placed.clear();
        let line_height = f32::from(prepared.key.line_height);
        for piece in prepared.pieces.iter() {
            let Some(ix) = piece.object else { continue };
            let Some(object) = self.objects.get_mut(ix) else { continue };
            let line = &prepared.layout.lines[piece.line];
            let origin = point(
                bounds.origin.x + px(line_x(line, width, self.align) + piece.x),
                bounds.origin.y + px(line_height * piece.line as f32 + (line_height - object.height) / 2.),
            );
            let space = size(AvailableSpace::Definite(px(object.width)), AvailableSpace::Definite(px(object.height)));
            object.element.prepaint_as_root(origin, space, window, cx);
            self.placed.push(ix);
        }
        PrepaintState { hitbox, prepared }
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let prepared = &state.prepared;
        let line_height = prepared.key.line_height;
        let available = f32::from(bounds.size.width);
        let align = self.align;
        let origin_of = |piece: &Piece| {
            let line = &prepared.layout.lines[piece.line];
            point(bounds.origin.x + px(line_x(line, available, align) + piece.x), bounds.origin.y + line_height * piece.line as f32)
        };
        for piece in prepared.pieces.iter() {
            let _ = piece.shaped.paint_background(origin_of(piece), line_height, TextAlign::Left, None, window, cx);
        }
        if self.selectable.is_some()
            && let Some(id) = id
        {
            super::selection::paint(id, &state.hitbox, bounds, &prepared.geometry(available, align), window, cx);
        }
        for piece in prepared.pieces.iter().filter(|p| p.object.is_none()) {
            let _ = piece.shaped.paint(origin_of(piece), line_height, TextAlign::Left, None, window, cx);
        }
        for ix in std::mem::take(&mut self.placed) {
            if let Some(object) = self.objects.get_mut(ix) {
                object.element.paint(window, cx);
            }
        }

        if self.links.is_empty() {
            return;
        }
        let Some(on_link) = self.on_link.clone() else { return };

        // Link hit-testing: piece under the mouse, then the link holding it.
        let links: Rc<Vec<(Range<usize>, String)>> = Rc::new(std::mem::take(&mut self.links));
        let hit = {
            let prepared = prepared.clone();
            let links = links.clone();
            move |position: gpui::Point<Pixels>| -> Option<usize> {
                let x = f32::from(position.x - bounds.origin.x);
                let y = f32::from(position.y - bounds.origin.y);
                let line = (y / f32::from(prepared.key.line_height)).floor();
                if line < 0.0 || x < 0.0 {
                    return None;
                }
                let line = line as usize;
                let aligned = line_x(prepared.layout.lines.get(line)?, available, align);
                let piece = prepared.pieces.iter().find(|p| p.line == line && x >= aligned + p.x && x < aligned + p.x + p.width)?;
                link_at(&links, piece.range.start)
            }
        };

        let hitbox = state.hitbox.clone();
        let (hovered, pressed) = window.with_element_state::<State, _>(id.expect("BidiText has an id"), |s, _| {
            let s = s.unwrap_or_default();
            ((s.hovered_link.clone(), s.pressed_link.clone()), s)
        });

        if hitbox.is_hovered(window) && hit(window.mouse_position()).is_some() {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
        }

        let current_view = window.current_view();
        window.on_mouse_event({
            let hit = hit.clone();
            let hitbox = hitbox.clone();
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let now = if hitbox.is_hovered(window) { hit(event.position) } else { None };
                if hovered.get() != now {
                    hovered.set(now);
                    cx.notify(current_view);
                }
            }
        });
        window.on_mouse_event({
            let hit = hit.clone();
            let hitbox = hitbox.clone();
            let pressed = pressed.clone();
            move |event: &MouseDownEvent, phase, window, _cx| {
                if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                    pressed.set(hit(event.position));
                }
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let down = pressed.take();
            if hitbox.is_hovered(window)
                && let Some(ix) = hit(event.position)
                && down == Some(ix)
                && !super::selection::has_selection(window, cx)
            {
                on_link(&links[ix].1, window, cx);
            }
        });
    }
}

impl BidiText {
    fn key(&self, window: &Window) -> Key {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.pixel_snap(style.line_height.to_pixels(font_size.into(), window.rem_size()));
        // a line holds its tallest inline picture
        let tallest = self.objects.iter().map(|o| o.height).fold(0., f32::max);
        let line_height = if f32::from(line_height) < tallest { window.pixel_snap(px(tallest.ceil())) } else { line_height };
        let objects = self.objects.iter().map(|o| (o.range.clone(), o.width)).collect();
        let link_ranges: Vec<Range<usize>> = self.links.iter().map(|(r, _)| r.clone()).collect();
        let highlight_ranges: Vec<Range<usize>> = self.highlights.iter().map(|(r, _)| r.clone()).collect();
        let points = split_points(&self.text, &highlight_ranges, &link_ranges);
        let spans = points
            .windows(2)
            .map(|w| {
                let range = w[0]..w[1];
                let run = match self.highlights.iter().find(|(r, _)| r.start <= range.start && range.end <= r.end) {
                    Some((_, h)) => style.clone().highlight(*h).to_run(range.len()),
                    None => style.to_run(range.len()),
                };
                (range, run)
            })
            .collect();
        Key { text: self.text.clone(), spans, base: self.base, font_size, line_height, objects }
    }
}

/// Break the paragraph at `width` and shape every piece.
fn prepare(key: &Key, width: f32, window: &mut Window) -> Prepared {
    let text_system = window.text_system().clone();
    let text = key.text.as_ref();
    let shape = |range: Range<usize>, run: &TextRun, rtl: bool| -> ShapedLine {
        let (s, extra) = shaping_text(&text[range.clone()], rtl);
        let mut run = run.clone();
        run.len = range.len() + extra;
        // GPUI on Windows maps a fallback font's synthesized italic to the
        // family's real italic face, which lacks Arabic glyphs, and paints
        // the wrong glyphs. Right-to-left scripts have no italic anyway.
        if rtl {
            run.font.style = FontStyle::Normal;
        }
        text_system.shape_line(SharedString::from(s), key.font_size, &[run], None)
    };
    let text_width = |range: Range<usize>| -> f32 {
        spans_in(&key.spans, range).map(|(r, run)| f32::from(shape(r, run, false).width())).sum()
    };
    // inline pictures count their own width (atoms are never cut)
    let width_of = |range: Range<usize>| -> f32 { measure_with_objects(&key.objects, range, &text_width) };
    let atoms: Vec<Range<usize>> = key.objects.iter().map(|(r, _)| r.clone()).collect();

    let layout = layout_paragraph(
        text,
        &LayoutOptions { base: key.base, max_width: width, atoms: &atoms },
        |_, range| width_of(range),
    );

    let mut pieces = Vec::new();
    for (line_ix, line) in layout.lines.iter().enumerate() {
        for run in line.runs.iter().filter(|r| !r.is_trailing_whitespace && !r.range.is_empty()) {
            if let Some(ix) = run.atom.and_then(|a| layout.atoms.get(a)).and_then(|a| key.objects.iter().position(|(r, _)| r == a)) {
                // one invisible space stands for the picture
                let mut space = spans_in(&key.spans, run.range.clone()).next().map(|(_, tr)| tr.clone()).unwrap_or_else(|| key.spans[0].1.clone());
                space.len = 1;
                space.background_color = None;
                space.underline = None;
                space.strikethrough = None;
                let shaped = text_system.shape_line(SharedString::from(" "), key.font_size, &[space], None);
                pieces.push(Piece { line: line_ix, x: run.x, width: key.objects[ix].1, range: run.range.clone(), rtl: false, shaped, object: Some(ix) });
                continue;
            }
            let shaped: Vec<(Range<usize>, ShapedLine)> =
                spans_in(&key.spans, run.range.clone()).map(|(r, tr)| (r.clone(), shape(r, tr, run.is_rtl))).collect();
            let widths: Vec<f32> = shaped.iter().map(|(_, s)| f32::from(s.width())).collect();
            let xs = place_pieces(run.x, run.width, run.is_rtl, &widths);
            for ((range, shaped), (x, width)) in shaped.into_iter().zip(xs.into_iter().zip(widths)) {
                pieces.push(Piece { line: line_ix, x, width, range, rtl: run.is_rtl, shaped, object: None });
            }
        }
    }
    Prepared { key: key.clone(), max_width: width, layout: Rc::new(layout), pieces: Rc::new(pieces) }
}

/// Width of `range`: its text, plus each inline object wholly inside it.
fn measure_with_objects(objects: &[(Range<usize>, f32)], range: Range<usize>, text_width: impl Fn(Range<usize>) -> f32) -> f32 {
    let mut width = 0.;
    let mut at = range.start;
    for (r, w) in objects.iter().filter(|(r, _)| r.start >= range.start && r.end <= range.end) {
        if at < r.start {
            width += text_width(at..r.start);
        }
        width += w;
        at = r.end;
    }
    if at < range.end {
        width += text_width(at..range.end);
    }
    width
}

/// The style spans intersecting `range`, cut to it.
fn spans_in(spans: &[(Range<usize>, TextRun)], range: Range<usize>) -> impl Iterator<Item = (Range<usize>, &TextRun)> {
    spans.iter().filter_map(move |(r, run)| {
        let start = r.start.max(range.start);
        let end = r.end.min(range.end);
        (start < end).then_some((start..end, run))
    })
}

/// Text handed to the shaper for one piece, and the bytes it adds. A
/// right-to-left piece is put between two RLMs so that the neutrals at its
/// edges resolve to right to left under the shaper's left-to-right base.
fn shaping_text(slice: &str, rtl: bool) -> (String, usize) {
    if rtl { (format!("{RLM}{slice}{RLM}"), 2 * RLM.len()) } else { (slice.to_owned(), 0) }
}

/// Every offset where the style or link changes, with 0 and `text.len()`,
/// sorted, unique, on char boundaries.
fn split_points(text: &str, highlights: &[Range<usize>], links: &[Range<usize>]) -> Vec<usize> {
    let mut points: Vec<usize> = vec![0, text.len()];
    for r in highlights.iter().chain(links) {
        points.push(r.start.min(text.len()));
        points.push(r.end.min(text.len()));
    }
    points.retain(|&p| text.is_char_boundary(p));
    points.sort_unstable();
    points.dedup();
    if text.is_empty() {
        points.truncate(1);
    }
    points
}

/// Left edges of a run's pieces, given in logical order. Left to right they
/// follow on from the run's left edge; right to left they start at its
/// right edge and go leftwards.
fn place_pieces(run_x: f32, run_width: f32, rtl: bool, widths: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(widths.len());
    if rtl {
        let mut right = run_x + run_width;
        for w in widths {
            right -= w;
            out.push(right);
        }
    } else {
        let mut left = run_x;
        for w in widths {
            out.push(left);
            left += w;
        }
    }
    out
}

/// Index of the link containing byte `offset`.
fn link_at(links: &[(Range<usize>, String)], offset: usize) -> Option<usize> {
    links.iter().position(|(r, _)| r.contains(&offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_side_overrides_the_line_direction() {
        let options = LayoutOptions { base: BaseDirection::Auto { fallback: Direction::Rtl }, max_width: 100.0, atoms: &[] };
        let layout = layout_paragraph("0:44 / 3:39 Now", &options, |_, r| r.len() as f32);
        let line = &layout.lines[0];
        assert_eq!(line.direction, Direction::Ltr);
        // its own direction: on the left; in an Arabic card: on the right
        assert_eq!(line_x(line, 100.0, None), 0.0);
        assert_eq!(line_x(line, 100.0, Some(Direction::Rtl)), 100.0 - line.width);
        assert_eq!(line_x(line, 100.0, Some(Direction::Ltr)), 0.0);
    }

    #[test]
    fn split_points_cover_styles_and_links() {
        let text = "مرحبا Rust world";
        let rust = text.find("Rust").unwrap();
        let world = text.find("world").unwrap();
        let points = split_points(text, &[rust..rust + 4], &[world..text.len()]);
        assert_eq!(points, vec![0, rust, rust + 4, world, text.len()]);
    }

    #[test]
    fn split_points_skip_non_boundaries_and_empty_text() {
        // 1 is inside the two-byte 'م'.
        assert_eq!(split_points("مa", &[1..3], &[]), vec![0, 3]);
        assert_eq!(split_points("", &[], &[]), vec![0]);
    }

    #[test]
    fn pieces_go_left_to_right_or_right_to_left() {
        assert_eq!(place_pieces(10.0, 30.0, false, &[10.0, 20.0]), vec![10.0, 20.0]);
        // Logical first piece sits at the right edge of a right-to-left run.
        assert_eq!(place_pieces(10.0, 30.0, true, &[10.0, 20.0]), vec![30.0, 10.0]);
    }

    #[test]
    fn rtl_pieces_are_wrapped_in_marks() {
        let (s, extra) = shaping_text("مرحبا!", true);
        assert_eq!(s, "\u{200F}مرحبا!\u{200F}");
        assert_eq!(extra, 6);
        assert_eq!(shaping_text("Rust", false), ("Rust".to_owned(), 0));
    }

    #[test]
    fn objects_measure_their_own_width() {
        // text: 1 per byte; "ab:e:cd" with the picture at 2..5, 20 wide
        let objects = vec![(2..5, 20.0)];
        let w = |r: Range<usize>| r.len() as f32;
        assert_eq!(measure_with_objects(&objects, 0..7, w), 2.0 + 20.0 + 2.0);
        assert_eq!(measure_with_objects(&objects, 2..5, w), 20.0);
        assert_eq!(measure_with_objects(&objects, 5..7, w), 2.0);
    }

    #[test]
    fn link_lookup() {
        let links = vec![(2..5, "a".to_owned()), (7..9, "b".to_owned())];
        assert_eq!(link_at(&links, 3), Some(0));
        assert_eq!(link_at(&links, 8), Some(1));
        assert_eq!(link_at(&links, 5), None);
    }
}

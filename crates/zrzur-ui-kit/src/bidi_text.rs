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
    AnyElement, App, AvailableSpace, Bounds, CursorStyle, DispatchPhase, Element, ElementId, Font,
    FontFallbacks, FontStyle, GlobalElementId, HighlightStyle, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ShapedLine,
    SharedString, TextAlign, TextRun, Window, fill, point, px, size,
};
use zrzur_bidi::{
    BaseDirection, Direction, LayoutOptions, Line, ParagraphLayout, layout_paragraph,
};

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

/// Chips: inline code and timestamps (the web's `code`, `time`: padding
/// 1px 4px; Discord's inline code: monospace at 85 %). Each range is laid
/// out with `pad` of room at its two ends, inside its background; a
/// monospace range is shaped in `family` (with `fallbacks` for the symbols
/// the family lacks: a progress bar's `▬ ●`) at `scale` of the paragraph's
/// size, on the paragraph's baseline.
#[derive(Clone, PartialEq)]
pub struct Chips {
    /// The ranges and whether each is monospace (code) or not (a time).
    pub ranges: Vec<(Range<usize>, bool)>,
    pub family: SharedString,
    pub fallbacks: Vec<String>,
    pub scale: f32,
    pub pad: f32,
}

/// Corner radius of every text background (code, mention, time, spoiler):
/// Discord's 4 px; never a square box.
pub const CHIP_RADIUS: f32 = 4.;

/// How far a background without padding reaches past its words.
const CHIP_REACH: f32 = 1.5;

/// Height of a text background for text `font_size` high in a line
/// `line_height` high: the text's own box (1.3 em) and 1 px above and
/// below, so the backgrounds of two lines never touch.
pub fn chip_height(font_size: f32, line_height: f32) -> f32 {
    (font_size * 1.3 + 2.)
        .round()
        .min((line_height - 2.).max(font_size))
        .min(line_height)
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
    /// Code and time chips ([`Chips`]).
    chips: Option<Chips>,
    /// (qa27) The box's `text_center()`, read where the parents' text style
    /// is in force: with no [`BidiText::align`], every line is centred
    /// (`text-align: center`), as a plain string's lines are.
    centre: bool,
    /// (qa27) Min-content as GPUI's own text measures it: the unwrapped
    /// width ([`BidiText::plain_min_content`]).
    plain_min: bool,
    one_line: bool,
}

/// `x` of `line`'s content origin in a box `available` wide: on the side
/// `align` names (the block's `text-align`), else on the start side of the
/// line's own direction.
pub fn line_x(line: &Line, available: f32, align: Option<Direction>) -> f32 {
    line_x_in(line, available, align, false)
}

/// [`line_x`] in a box that may centre its lines (`centre`: `text-align:
/// center` and no side of its own).
pub fn line_x_in(line: &Line, available: f32, align: Option<Direction>, centre: bool) -> f32 {
    if centre && align.is_none() {
        return ((available - line.width) / 2.0).max(0.0);
    }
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
            chips: None,
            centre: false,
            plain_min: false,
            one_line: false,
        }
    }

    /// One line only: what does not fit ends in "…" on the end side.
    pub fn one_line(mut self) -> Self {
        self.one_line = true;
        self
    }

    /// (qa27) Min-content measured as GPUI's plain text does (the whole line,
    /// unwrapped), so an interface sentence laid out here sizes its flex
    /// boxes as the plain string did; it still wraps in a definite width.
    pub fn plain_min_content(mut self) -> Self {
        self.plain_min = true;
        self
    }

    /// Code and time chips, see [`Chips`].
    pub fn chips(mut self, mut chips: Chips) -> Self {
        chips.ranges.retain(|(r, _)| !r.is_empty());
        self.chips = (!chips.ranges.is_empty()).then_some(chips);
        self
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
    chips: Option<Chips>,
    /// The paragraph's own font: the baseline a code chip sits on.
    base_font: Font,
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
    /// Drawn this much lower (a smaller code font on the paragraph's
    /// baseline).
    pub dy: f32,
    /// Room inside its chip left and right of the glyphs (`x` and `width`
    /// are the glyphs').
    pub pad: (f32, f32),
    /// Its font size and background (painted as a rounded chip).
    pub font_size: f32,
    pub background: Option<Hsla>,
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
    fn geometry(
        &self,
        available: f32,
        align: Option<Direction>,
        centre: bool,
    ) -> super::selection::Geometry {
        super::selection::Geometry {
            align,
            centre,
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
            && ((self.max_width - width).abs() < 0.5
                || (self.max_width >= width && self.content_width() <= width + 0.5))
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
        self.centre = window.text_style().text_align == TextAlign::Center;
        let plain_min = self.plain_min;
        let one_line = self.one_line;
        let slot = self.measured.clone();
        let line_height = f32::from(key.line_height);
        let layout_id = window.request_keyed_measured_layout(
            gpui::Style::default(),
            key.clone(),
            move |known, available, window, _cx| {
                let width = match (known.width, available.width) {
                    (Some(w), _) | (None, AvailableSpace::Definite(w)) => f32::from(w),
                    (None, AvailableSpace::MinContent) if plain_min => f32::INFINITY,
                    (None, AvailableSpace::MinContent) => 0.0,
                    (None, AvailableSpace::MaxContent) => f32::INFINITY,
                };
                let reuse = slot.borrow().as_ref().is_some_and(|p| p.fits(&key, width));
                // how narrow could it be: asked between the other questions, and
                // not what is painted, so the layout at hand is kept
                if !reuse && width == 0. && slot.borrow().is_some() {
                    let narrow = prepare_lines(&key, width, one_line, window);
                    return size(
                        px(narrow.content_width().ceil()),
                        px(line_height * narrow.layout.lines.len() as f32),
                    );
                }
                if !reuse {
                    *slot.borrow_mut() = Some(prepare_lines(&key, width, one_line, window));
                }
                let slot = slot.borrow();
                let prepared = slot.as_ref().expect("prepared above");
                size(
                    px(prepared.content_width().ceil()),
                    px(line_height * prepared.layout.lines.len() as f32),
                )
            },
        );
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
        let one_line = self.one_line;
        let fresh = self.measured.borrow_mut().take();
        let id = id.expect("BidiText has an id");
        let prepared = window.with_element_state::<State, _>(id, |state, window| {
            let mut state = state.unwrap_or_default();
            // This frame's measurement, else last frame's, else lay out now.
            let prepared = [fresh, state.prepared.take()]
                .into_iter()
                .flatten()
                .find(|p| p.fits(&key, width))
                .unwrap_or_else(|| prepare_lines(&key, width, one_line, window));
            state.prepared = Some(prepared.clone());
            (prepared, state)
        });
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        if let Some(order) = self.selectable {
            super::selection::register(
                id,
                order,
                &hitbox,
                bounds,
                &prepared.geometry(width, self.align, self.centre),
                window,
                cx,
            );
        }
        // inline pictures: each laid out on its own at its atom's place
        self.placed.clear();
        let line_height = f32::from(prepared.key.line_height);
        for piece in prepared.pieces.iter() {
            let Some(ix) = piece.object else { continue };
            let Some(object) = self.objects.get_mut(ix) else {
                continue;
            };
            let line = &prepared.layout.lines[piece.line];
            let origin = point(
                bounds.origin.x + px(line_x_in(line, width, self.align, self.centre) + piece.x),
                bounds.origin.y
                    + px(line_height * piece.line as f32 + (line_height - object.height) / 2.),
            );
            let space = size(
                AvailableSpace::Definite(px(object.width)),
                AvailableSpace::Definite(px(object.height)),
            );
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
        let centre = self.centre;
        let origin_of = |piece: &Piece| {
            let line = &prepared.layout.lines[piece.line];
            point(
                bounds.origin.x + px(line_x_in(line, available, align, centre) + piece.x),
                bounds.origin.y + line_height * piece.line as f32,
            )
        };
        for (line, left, right, colour, height) in
            chip_rects(&prepared.pieces, f32::from(line_height))
        {
            let x = bounds.origin.x
                + px(line_x_in(&prepared.layout.lines[line], available, align, centre) + left);
            let y = bounds.origin.y
                + line_height * line as f32
                + px((f32::from(line_height) - height) / 2.);
            window.paint_quad(
                fill(
                    Bounds::new(point(x, y), size(px(right - left), px(height))),
                    colour,
                )
                .corner_radii(px(CHIP_RADIUS)),
            );
        }
        if self.selectable.is_some()
            && let Some(id) = id
        {
            super::selection::paint(
                id,
                &state.hitbox,
                bounds,
                &prepared.geometry(available, align, centre),
                window,
                cx,
            );
        }
        for piece in prepared.pieces.iter().filter(|p| p.object.is_none()) {
            let origin = origin_of(piece) + point(px(0.), px(piece.dy));
            let _ = piece
                .shaped
                .paint(origin, line_height, TextAlign::Left, None, window, cx);
        }
        for ix in std::mem::take(&mut self.placed) {
            if let Some(object) = self.objects.get_mut(ix) {
                object.element.paint(window, cx);
            }
        }

        if self.links.is_empty() {
            return;
        }
        let Some(on_link) = self.on_link.clone() else {
            return;
        };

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
                let aligned = line_x_in(prepared.layout.lines.get(line)?, available, align, centre);
                let piece = prepared.pieces.iter().find(|p| {
                    p.line == line && x >= aligned + p.x && x < aligned + p.x + p.width
                })?;
                link_at(&links, piece.range.start)
            }
        };

        let hitbox = state.hitbox.clone();
        let (hovered, pressed) =
            window.with_element_state::<State, _>(id.expect("BidiText has an id"), |s, _| {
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
                let now = if hitbox.is_hovered(window) {
                    hit(event.position)
                } else {
                    None
                };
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
        let line_height = window.pixel_snap(
            style
                .line_height
                .to_pixels(font_size.into(), window.rem_size()),
        );
        // a line holds its tallest inline picture
        let tallest = self.objects.iter().map(|o| o.height).fold(0., f32::max);
        let line_height = if f32::from(line_height) < tallest {
            window.pixel_snap(px(tallest.ceil()))
        } else {
            line_height
        };
        let objects = self
            .objects
            .iter()
            .map(|o| (o.range.clone(), o.width))
            .collect();
        let link_ranges: Vec<Range<usize>> = self.links.iter().map(|(r, _)| r.clone()).collect();
        let mut highlight_ranges: Vec<Range<usize>> =
            self.highlights.iter().map(|(r, _)| r.clone()).collect();
        highlight_ranges.extend(
            self.chips
                .iter()
                .flat_map(|c| c.ranges.iter().map(|(r, _)| r.clone())),
        );
        let points = split_points(&self.text, &highlight_ranges, &link_ranges);
        let spans = points
            .windows(2)
            .map(|w| {
                let range = w[0]..w[1];
                let mut run = match self
                    .highlights
                    .iter()
                    .find(|(r, _)| r.start <= range.start && range.end <= r.end)
                {
                    Some((_, h)) => style.clone().highlight(*h).to_run(range.len()),
                    None => style.to_run(range.len()),
                };
                // code: its own font, and system fonts for what it lacks
                if let Some(c) = &self.chips
                    && c.ranges
                        .iter()
                        .any(|(r, mono)| *mono && r.start <= range.start && range.end <= r.end)
                {
                    run.font.family = c.family.clone();
                    run.font.fallbacks = Some(FontFallbacks::from_fonts(c.fallbacks.clone()));
                }
                (range, run)
            })
            .collect();
        Key {
            text: self.text.clone(),
            spans,
            base: self.base,
            font_size,
            line_height,
            objects,
            chips: self.chips.clone(),
            base_font: style.font(),
        }
    }
}

/// Break the paragraph at `width` and shape every piece.
fn prepare(key: &Key, width: f32, window: &mut Window) -> Prepared {
    let text_system = window.text_system().clone();
    let text = key.text.as_ref();
    let size_of = |range: &Range<usize>| -> Pixels {
        match &key.chips {
            Some(c)
                if c.ranges
                    .iter()
                    .any(|(r, mono)| *mono && r.start <= range.start && range.end <= r.end) =>
            {
                key.font_size * c.scale
            }
            _ => key.font_size,
        }
    };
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
        // backgrounds are painted as chips (`chip_rects`), not by the shaper
        run.background_color = None;
        text_system.shape_line(SharedString::from(s), size_of(&range), &[run], None)
    };
    let pads = |range: &Range<usize>| -> f32 {
        key.chips
            .as_ref()
            .map_or(0., |c| chip_pads(&c.ranges, range, c.pad))
    };
    let text_width = |range: Range<usize>| -> f32 {
        spans_in(&key.spans, range.clone())
            .map(|(r, run)| f32::from(shape(r, run, false).width()))
            .sum::<f32>()
            + pads(&range)
    };
    // the paragraph's baseline in a line, for code in a smaller font
    let baseline = |s: &ShapedLine| -> f32 {
        let (ascent, descent) = (f32::from(s.ascent), f32::from(s.descent));
        (f32::from(key.line_height) - ascent - descent) / 2. + ascent
    };
    let reference = {
        let run = TextRun {
            len: 1,
            font: key.base_font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        baseline(&text_system.shape_line(SharedString::from(" "), key.font_size, &[run], None))
    };
    // inline pictures count their own width (atoms are never cut)
    let width_of =
        |range: Range<usize>| -> f32 { measure_with_objects(&key.objects, range, &text_width) };
    let atoms: Vec<Range<usize>> = key.objects.iter().map(|(r, _)| r.clone()).collect();

    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            base: key.base,
            max_width: width,
            atoms: &atoms,
        },
        |_, range| width_of(range),
    );

    let mut pieces = Vec::new();
    for (line_ix, line) in layout.lines.iter().enumerate() {
        for run in line
            .runs
            .iter()
            .filter(|r| !r.is_trailing_whitespace && !r.range.is_empty())
        {
            if let Some(ix) = run
                .atom
                .and_then(|a| layout.atoms.get(a))
                .and_then(|a| key.objects.iter().position(|(r, _)| r == a))
            {
                // one invisible space stands for the picture
                let mut space = spans_in(&key.spans, run.range.clone())
                    .next()
                    .map(|(_, tr)| tr.clone())
                    .unwrap_or_else(|| key.spans[0].1.clone());
                space.len = 1;
                // a picture inside a mention or an opened spoiler stands on
                // the same background as the words beside it
                let background = space.background_color.take();
                space.underline = None;
                space.strikethrough = None;
                let shaped =
                    text_system.shape_line(SharedString::from(" "), key.font_size, &[space], None);
                pieces.push(Piece {
                    line: line_ix,
                    x: run.x,
                    width: key.objects[ix].1,
                    range: run.range.clone(),
                    rtl: false,
                    shaped,
                    object: Some(ix),
                    dy: 0.,
                    pad: (0., 0.),
                    font_size: f32::from(key.font_size),
                    background,
                });
                continue;
            }
            let shaped: Vec<(Range<usize>, ShapedLine, Option<Hsla>)> =
                spans_in(&key.spans, run.range.clone())
                    .map(|(r, tr)| (r.clone(), shape(r, tr, run.is_rtl), tr.background_color))
                    .collect();
            // a chip's room at its ends: the start is on the right in a
            // right-to-left run
            let edges: Vec<(f32, f32)> = shaped
                .iter()
                .map(|(r, _, _)| {
                    let (start, end) = key
                        .chips
                        .as_ref()
                        .map_or((0., 0.), |c| chip_edges(&c.ranges, r, c.pad));
                    if run.is_rtl {
                        (end, start)
                    } else {
                        (start, end)
                    }
                })
                .collect();
            let widths: Vec<f32> = shaped
                .iter()
                .zip(&edges)
                .map(|((_, s, _), (l, r))| f32::from(s.width()) + l + r)
                .collect();
            let xs = place_pieces(run.x, run.width, run.is_rtl, &widths);
            for (((range, shaped, background), x), pad) in shaped.into_iter().zip(xs).zip(edges) {
                let font_size = f32::from(size_of(&range));
                let dy = if font_size == f32::from(key.font_size) {
                    0.
                } else {
                    (reference - baseline(&shaped)).round()
                };
                let width = f32::from(shaped.width());
                pieces.push(Piece {
                    line: line_ix,
                    x: x + pad.0,
                    width,
                    range,
                    rtl: run.is_rtl,
                    shaped,
                    object: None,
                    dy,
                    pad,
                    font_size,
                    background,
                });
            }
        }
    }
    Prepared {
        key: key.clone(),
        max_width: width,
        layout: Rc::new(layout),
        pieces: Rc::new(pieces),
    }
}

/// [`prepare`], and with `one_line` only the first line, ending in "…"
/// where the text went on.
fn prepare_lines(key: &Key, width: f32, one_line: bool, window: &mut Window) -> Prepared {
    let whole = prepare(key, width, window);
    if !one_line || whole.layout.lines.len() < 2 {
        return whole;
    }
    let mut run = window.text_style().to_run("…".len());
    run.font = key.base_font.clone();
    let dots = window
        .text_system()
        .clone()
        .shape_line("…".into(), key.font_size, &[run], None);
    let room = f32::from(dots.width());
    let cut = prepare(key, (width - room).max(0.), window);
    let mut layout = (*cut.layout).clone();
    layout.lines.truncate(1);
    let mut pieces: Vec<Piece> = cut.pieces.iter().filter(|p| p.line == 0).cloned().collect();
    let line = &mut layout.lines[0];
    let rtl = line.direction == Direction::Rtl;
    let end = line.range.end;
    if rtl {
        pieces.iter_mut().for_each(|p| p.x += room);
    }
    pieces.push(Piece {
        line: 0,
        x: if rtl { 0. } else { line.width },
        width: room,
        range: end..end,
        rtl,
        shaped: dots,
        object: None,
        dy: 0.,
        pad: (0., 0.),
        font_size: f32::from(key.font_size),
        background: None,
    });
    line.width += room;
    Prepared {
        key: key.clone(),
        max_width: width,
        layout: Rc::new(layout),
        pieces: Rc::new(pieces),
    }
}

/// Room a chip adds at the start and the end of `range` (a piece inside
/// one chip): `pad` where the range starts or ends one.
fn chip_edges(chips: &[(Range<usize>, bool)], range: &Range<usize>, pad: f32) -> (f32, f32) {
    let start = if chips.iter().any(|(c, _)| c.start == range.start) {
        pad
    } else {
        0.
    };
    let end = if chips.iter().any(|(c, _)| c.end == range.end) {
        pad
    } else {
        0.
    };
    (start, end)
}

/// Room the chips add inside `range`: `pad` for each chip start and each
/// chip end in it (so the parts of a range add up to the whole).
fn chip_pads(chips: &[(Range<usize>, bool)], range: &Range<usize>, pad: f32) -> f32 {
    chips
        .iter()
        .map(|(c, _)| {
            let start = range.start <= c.start && c.start < range.end;
            let end = range.start < c.end && c.end <= range.end;
            pad * (start as u8 + end as u8) as f32
        })
        .sum()
}

/// The rounded backgrounds of a layout: (line, left, right, colour,
/// height), one per run of touching pieces of one colour on a line, so a
/// code span or a mention is one chip even where the bidi layout or the
/// font fallback split it into pieces. An end without room of its own
/// reaches [`CHIP_REACH`] into the space beside it: no letter touches the edge.
fn chip_rects(pieces: &[Piece], line_height: f32) -> Vec<(usize, f32, f32, Hsla, f32)> {
    let mut sorted: Vec<&Piece> = pieces.iter().filter(|p| p.background.is_some()).collect();
    sorted.sort_by(|a, b| a.line.cmp(&b.line).then(a.x.total_cmp(&b.x)));
    let mut out: Vec<(usize, f32, f32, Hsla, f32)> = Vec::new();
    // where the last piece itself ends: two mentions with a space between
    // them stay two
    let mut ended = f32::MIN;
    for p in sorted {
        let Some(colour) = p.background else { continue };
        let reach = |pad: f32| if pad > 0. { pad } else { CHIP_REACH };
        let (left, right) = (p.x - reach(p.pad.0), p.x + p.width + reach(p.pad.1));
        let height = chip_height(p.font_size.max(0.), line_height);
        match out.last_mut() {
            Some(last)
                if last.0 == p.line && last.3 == colour && (p.x - p.pad.0 - ended).abs() < 1. =>
            {
                last.2 = right;
                last.4 = last.4.max(height);
            }
            _ => out.push((p.line, left, right, colour, height)),
        }
        ended = p.x + p.width + p.pad.1;
    }
    out
}

/// Width of `range`: its text, plus each inline object wholly inside it.
fn measure_with_objects(
    objects: &[(Range<usize>, f32)],
    range: Range<usize>,
    text_width: impl Fn(Range<usize>) -> f32,
) -> f32 {
    let mut width = 0.;
    let mut at = range.start;
    for (r, w) in objects
        .iter()
        .filter(|(r, _)| r.start >= range.start && r.end <= range.end)
    {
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
fn spans_in(
    spans: &[(Range<usize>, TextRun)],
    range: Range<usize>,
) -> impl Iterator<Item = (Range<usize>, &TextRun)> {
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
    if rtl {
        (format!("{RLM}{slice}{RLM}"), 2 * RLM.len())
    } else {
        (slice.to_owned(), 0)
    }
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
        let options = LayoutOptions {
            base: BaseDirection::Auto {
                fallback: Direction::Rtl,
            },
            max_width: 100.0,
            atoms: &[],
        };
        let layout = layout_paragraph("0:44 / 3:39 Now", &options, |_, r| r.len() as f32);
        let line = &layout.lines[0];
        assert_eq!(line.direction, Direction::Ltr);
        // its own direction: on the left; in an Arabic card: on the right
        assert_eq!(line_x(line, 100.0, None), 0.0);
        assert_eq!(
            line_x(line, 100.0, Some(Direction::Rtl)),
            100.0 - line.width
        );
        assert_eq!(line_x(line, 100.0, Some(Direction::Ltr)), 0.0);
    }

    /// (qa27) A `text_center()` box centres every line, unless a side is set.
    #[test]
    fn a_centred_box_centres_each_line() {
        let options = LayoutOptions {
            base: BaseDirection::Fixed(Direction::Rtl),
            max_width: 100.0,
            atoms: &[],
        };
        let layout = layout_paragraph("أهد هذا السيرفر", &options, |_, r| {
            r.len() as f32
        });
        let line = &layout.lines[0];
        assert_eq!(
            line_x_in(line, 100.0, None, true),
            (100.0 - line.width) / 2.0
        );
        assert_eq!(line_x_in(line, 100.0, None, false), 100.0 - line.width);
        assert_eq!(line_x_in(line, 100.0, Some(Direction::Ltr), true), 0.0);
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
        assert_eq!(
            place_pieces(10.0, 30.0, false, &[10.0, 20.0]),
            vec![10.0, 20.0]
        );
        // Logical first piece sits at the right edge of a right-to-left run.
        assert_eq!(
            place_pieces(10.0, 30.0, true, &[10.0, 20.0]),
            vec![30.0, 10.0]
        );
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
    fn chips_pad_their_ends_and_parts_add_up() {
        let chips = vec![(2..6, true), (8..10, false)];
        // the whole paragraph: two chips, four ends
        assert_eq!(chip_pads(&chips, &(0..12), 4.), 16.);
        // any cut adds up to the whole
        for cut in 0..=12 {
            assert_eq!(
                chip_pads(&chips, &(0..cut), 4.) + chip_pads(&chips, &(cut..12), 4.),
                16.,
                "cut at {cut}"
            );
        }
        // a piece: its own ends only
        assert_eq!(chip_edges(&chips, &(2..6), 4.), (4., 4.));
        assert_eq!(chip_edges(&chips, &(2..4), 4.), (4., 0.));
        assert_eq!(chip_edges(&chips, &(4..6), 4.), (0., 4.));
        assert_eq!(chip_edges(&chips, &(0..2), 4.), (0., 0.));
        assert_eq!(chip_edges(&chips, &(6..8), 4.), (0., 0.));
    }

    #[test]
    fn chip_heights_leave_room_between_lines() {
        // message text 16 / 22, card text 14 / 20, code at 85 %
        assert_eq!(chip_height(16., 22.), 20.);
        assert_eq!(chip_height(14., 20.), 18.);
        assert_eq!(chip_height(14. * 0.85, 20.), 17.);
        // a tall line (an emoji in it): the text's own height
        assert_eq!(chip_height(14., 40.), 20.);
        // never taller than the line
        assert_eq!(chip_height(20., 20.), 20.);
    }

    fn piece(line: usize, x: f32, width: f32, pad: (f32, f32), background: Option<Hsla>) -> Piece {
        Piece {
            line,
            x,
            width,
            range: 0..1,
            rtl: false,
            shaped: ShapedLine::default(),
            object: None,
            dy: 0.,
            pad,
            font_size: 14.,
            background,
        }
    }

    #[test]
    fn touching_pieces_of_one_colour_are_one_chip() {
        let code = Some(gpui::black());
        let mention = Some(gpui::white());
        // a code span split in three by the font fallback (`▬▬●▬`), then
        // plain text, then a mention on the next line
        let pieces = vec![
            piece(0, 4., 30., (4., 0.), code),
            piece(0, 34., 8., (0., 0.), code),
            piece(0, 42., 20., (0., 4.), code),
            piece(0, 66., 40., (0., 0.), None),
            piece(1, 0., 50., (0., 0.), mention),
        ];
        let rects = chip_rects(&pieces, 20.);
        assert_eq!(rects.len(), 2);
        assert_eq!((rects[0].0, rects[0].1, rects[0].2), (0, 0., 66.));
        assert_eq!(
            (rects[1].0, rects[1].1, rects[1].2),
            (1, -CHIP_REACH, 50. + CHIP_REACH)
        );
        assert_eq!(rects[0].4, 18.);
        // a gap between two spans: two chips
        let apart = vec![
            piece(0, 4., 20., (4., 4.), code),
            piece(0, 40., 20., (4., 4.), code),
        ];
        assert_eq!(chip_rects(&apart, 20.).len(), 2);
        // two mentions with a space between them: two chips that do not touch
        let two = chip_rects(
            &[
                piece(0, 0., 20., (0., 0.), mention),
                piece(0, 24., 20., (0., 0.), mention),
            ],
            20.,
        );
        assert_eq!(two.len(), 2);
        assert!(two[0].2 < two[1].1);
        // a right-to-left run gives its pieces right to left: still one chip
        let rtl = vec![
            piece(0, 42., 20., (0., 4.), code),
            piece(0, 4., 38., (4., 0.), code),
        ];
        assert_eq!(chip_rects(&rtl, 20.).len(), 1);
    }

    #[test]
    fn link_lookup() {
        let links = vec![(2..5, "a".to_owned()), (7..9, "b".to_owned())];
        assert_eq!(link_at(&links, 3), Some(0));
        assert_eq!(link_at(&links, 8), Some(1));
        assert_eq!(link_at(&links, 5), None);
    }
}

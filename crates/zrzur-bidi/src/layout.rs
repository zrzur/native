//! Paragraph layout: line breaking (UAX #14) and per-line visual reordering
//! (UAX #9), with widths from a caller-supplied measurer.
//!
//! GPUI wraps the logical string and then lays each visual line out left to
//! right, so a wrapped mixed Arabic/Latin paragraph puts a Latin word at the
//! wrong end of a line. Here the order is the one UAX #9 prescribes: the
//! whole paragraph (one hard line) gets its levels, the text is broken into
//! lines, and only then each line is reordered (rules L1 and L2).

use std::ops::Range;

use unicode_bidi::{BidiInfo, Level, ParagraphBidiInfo};
use unicode_linebreak::{BreakOpportunity, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

use crate::direction::{Direction, first_strong_skipping};

/// Small tolerance for float comparisons of widths.
const EPSILON: f32 = 1e-3;

/// How the base direction of each hard line is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseDirection {
    /// Every hard line (text between newlines) takes the direction of its
    /// own first letter, like the web's `dir="auto"` with
    /// `unicode-bidi: plaintext` on message paragraphs. A line without a
    /// letter takes the first letter of the whole text, then `fallback`
    /// (the interface direction for an input, `Ltr` for a message).
    Auto {
        /// Direction when the text has no letter at all.
        fallback: Direction,
    },
    /// Every line is laid out with this base direction.
    Fixed(Direction),
}

impl Default for BaseDirection {
    fn default() -> Self {
        BaseDirection::Auto {
            fallback: Direction::Ltr,
        }
    }
}

/// Input to [`layout_paragraph`].
#[derive(Clone, Debug)]
pub struct LayoutOptions<'a> {
    /// Base direction rule.
    pub base: BaseDirection,
    /// Width available for a line; `f32::INFINITY` breaks only at newlines.
    pub max_width: f32,
    /// Byte ranges that are opaque atoms: mentions, channel links, custom
    /// emoji. An atom is never split across lines, is one caret stop, is
    /// one [`Run`], and counts as a neutral character (like U+FFFC, or an
    /// FSI…PDI isolate) for the direction of the text around it. Ranges
    /// must lie on char boundaries; overlapping or invalid ranges are
    /// ignored.
    pub atoms: &'a [Range<usize>],
}

impl Default for LayoutOptions<'_> {
    fn default() -> Self {
        LayoutOptions {
            base: BaseDirection::default(),
            max_width: f32::INFINITY,
            atoms: &[],
        }
    }
}

/// One visual run of a line: text of one embedding level (and one atom or
/// the trailing whitespace), painted as a unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// Byte range in the paragraph text (logical order inside the run).
    pub range: Range<usize>,
    /// Resolved embedding level (even: LTR, odd: RTL).
    pub level: u8,
    /// `true` when the level is odd: glyphs go right to left inside the run.
    pub is_rtl: bool,
    /// Left edge, relative to the line's content origin (see [`Line`]).
    pub x: f32,
    /// Measured width.
    pub width: f32,
    /// Index into the layout's atoms when this run is an atom.
    pub atom: Option<usize>,
    /// The whitespace at the end of the line (UAX #9 L1), which hangs
    /// outside the content width.
    pub is_trailing_whitespace: bool,
}

impl Run {
    /// Direction the run's glyphs flow in.
    pub fn direction(&self) -> Direction {
        if self.is_rtl {
            Direction::Rtl
        } else {
            Direction::Ltr
        }
    }

    /// Right edge, relative to the line's content origin.
    pub fn right(&self) -> f32 {
        self.x + self.width
    }
}

/// One caret stop: a grapheme cluster, or a whole atom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    /// Byte range in the paragraph text.
    pub range: Range<usize>,
    /// Direction of the cluster's level.
    pub is_rtl: bool,
    /// Index of this cluster in logical order within the line.
    pub logical_index: usize,
    /// Index of the run holding the cluster.
    pub run: usize,
}

/// One visual line.
///
/// Coordinates: `x = 0` is the left edge of the line's content. Paint run
/// `r` at `line_origin + r.x`, where `line_origin = line.aligned_x(width)`.
/// The trailing whitespace hangs outside the content: to the right of it in
/// a left-to-right line, to the left (negative `x`) in a right-to-left line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Byte range of the line's text, without a line terminator.
    pub range: Range<usize>,
    /// Base (paragraph) direction of this line.
    pub direction: Direction,
    /// Runs in visual order, left to right.
    pub runs: Vec<Run>,
    /// Caret stops in visual order, left to right.
    pub clusters: Vec<Cluster>,
    /// Width of the content, without the trailing whitespace.
    pub width: f32,
    /// The whitespace at the end of the line.
    pub trailing_whitespace: Range<usize>,
    /// Width of the trailing whitespace.
    pub trailing_whitespace_width: f32,
    /// The line ends at a newline or a forced break (not a soft wrap).
    pub hard_break: bool,
}

impl Line {
    /// `x` of the line's content origin inside a box `available` wide,
    /// aligned to the start side of the line's direction (right for RTL).
    pub fn aligned_x(&self, available: f32) -> f32 {
        match self.direction {
            Direction::Ltr => 0.0,
            Direction::Rtl => (available - self.width).max(0.0),
        }
    }

    /// Is the line empty (an empty hard line)?
    pub fn is_empty(&self) -> bool {
        self.range.is_empty()
    }
}

/// A paragraph broken into lines and reordered for display.
#[derive(Clone, Debug, PartialEq)]
pub struct ParagraphLayout {
    /// Lines, top to bottom. Never empty: empty text has one empty line.
    pub lines: Vec<Line>,
    /// The atoms that were used (sorted, valid ones only).
    pub atoms: Vec<Range<usize>>,
}

impl ParagraphLayout {
    /// Width of the widest line's content.
    pub fn width(&self) -> f32 {
        self.lines.iter().map(|l| l.width).fold(0.0, f32::max)
    }
}

/// Lay out a paragraph.
///
/// `measure(slice, range)` returns the advance width of `slice`, which is
/// `&text[range]`; the range lets the caller apply style spans (bold, code,
/// atoms drawn as pills). It is called for line-breaking segments (words
/// with their trailing spaces measured apart) and once per visual run.
pub fn layout_paragraph<M>(
    text: &str,
    options: &LayoutOptions<'_>,
    mut measure: M,
) -> ParagraphLayout
where
    M: FnMut(&str, Range<usize>) -> f32,
{
    let atoms = clean_atoms(text, options.atoms);
    let whole = match options.base {
        BaseDirection::Fixed(dir) => dir,
        BaseDirection::Auto { fallback } => first_strong_skipping(text, &atoms).unwrap_or(fallback),
    };

    let mut lines = Vec::new();
    for (hard, terminated) in hard_lines(text) {
        let dir = match options.base {
            BaseDirection::Fixed(dir) => dir,
            BaseDirection::Auto { .. } => {
                let local: Vec<Range<usize>> = atoms
                    .iter()
                    .filter(|a| a.start >= hard.start && a.end <= hard.end)
                    .map(|a| a.start - hard.start..a.end - hard.start)
                    .collect();
                first_strong_skipping(&text[hard.clone()], &local).unwrap_or(whole)
            }
        };
        if hard.is_empty() {
            lines.push(empty_line(hard.start, dir, terminated));
            continue;
        }
        // Atoms become neutral characters for the bidi algorithm: the same
        // bytes, each replaced by '!' (class ON), so offsets stay the same.
        let mut bytes = text.as_bytes()[hard.clone()].to_vec();
        for a in atoms
            .iter()
            .filter(|a| a.start >= hard.start && a.end <= hard.end)
        {
            bytes[a.start - hard.start..a.end - hard.start].fill(b'!');
        }
        // A slash command's `/` reads with its Latin name: an 'a' (class L)
        // stands for it, so `/play` in a right-to-left line stays `/play`
        // (alone the neutral took the line's direction and read `play/`)
        for i in command_slashes(&text[hard.clone()]) {
            if bytes[i] == b'/' {
                bytes[i] = b'a';
            }
        }
        let proxy = String::from_utf8(bytes).expect("atoms lie on char boundaries");
        let bidi = ParagraphBidiInfo::new(&proxy, Some(dir.level()));

        let breaks = break_lines(text, hard.clone(), &atoms, options.max_width, &mut measure);
        let count = breaks.len();
        for (i, (range, forced)) in breaks.into_iter().enumerate() {
            let hard_break = forced || (i + 1 == count && terminated);
            lines.push(build_line(
                text,
                &bidi,
                hard.start,
                range,
                dir,
                &atoms,
                hard_break,
                &mut measure,
            ));
        }
    }
    ParagraphLayout { lines, atoms }
}

/// Sorted, valid, non-overlapping, non-empty atoms.
fn clean_atoms(text: &str, atoms: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut sorted: Vec<Range<usize>> = atoms
        .iter()
        .filter(|a| {
            a.start < a.end
                && a.end <= text.len()
                && text.is_char_boundary(a.start)
                && text.is_char_boundary(a.end)
        })
        .cloned()
        .collect();
    sorted.sort_by_key(|a| (a.start, a.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(sorted.len());
    for a in sorted {
        if out.last().is_none_or(|last| last.end <= a.start) {
            out.push(a);
        }
    }
    out
}

/// Paragraph separators (bidi class B): every one starts a new bidi
/// paragraph, which the web's `unicode-bidi: plaintext` matches.
fn is_paragraph_separator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{1C}'..='\u{1E}' | '\u{85}' | '\u{2029}')
}

/// Forced line breaks that do not end the bidi paragraph (class WS/S).
fn is_forced_break(c: char) -> bool {
    matches!(c, '\u{0B}' | '\u{0C}' | '\u{2028}')
}

/// Hard lines: ranges without their terminator, and whether a terminator
/// follows. "a\n" gives "a" and an empty last line.
fn hard_lines(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut iter = text.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if is_paragraph_separator(c) {
            out.push((start..i, true));
            let mut end = i + c.len_utf8();
            if c == '\r'
                && let Some(&(j, '\n')) = iter.peek()
            {
                iter.next();
                end = j + 1;
            }
            start = end;
        }
    }
    out.push((start..text.len(), false));
    out
}

fn empty_line(at: usize, direction: Direction, hard_break: bool) -> Line {
    Line {
        range: at..at,
        direction,
        runs: Vec::new(),
        clusters: Vec::new(),
        width: 0.0,
        trailing_whitespace: at..at,
        trailing_whitespace_width: 0.0,
        hard_break,
    }
}

/// End of `range` with its trailing whitespace removed.
fn trim_end(text: &str, range: Range<usize>) -> usize {
    range.start + text[range].trim_end_matches(char::is_whitespace).len()
}

/// Caret stops of `range`: extended grapheme clusters, each atom whole.
pub(crate) fn clusters_of(
    text: &str,
    range: Range<usize>,
    atoms: &[Range<usize>],
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut atoms = atoms
        .iter()
        .filter(|a| a.start >= range.start && a.end <= range.end)
        .peekable();
    for (i, g) in text[range.clone()].grapheme_indices(true) {
        let start = range.start + i;
        let end = start + g.len();
        // Inside or at an atom: the atom is one cluster.
        while atoms.peek().is_some_and(|a| a.end <= start) {
            atoms.next();
        }
        if let Some(a) = atoms.peek().map(|a| (*a).clone())
            && a.start < end
        {
            if out
                .last()
                .is_none_or(|last: &Range<usize>| last.end <= a.start)
            {
                if start < a.start {
                    out.push(start..a.start);
                }
                out.push(a.clone());
            }
            if end > a.end {
                out.push(a.end..end);
            }
            continue;
        }
        out.push(start..end);
    }
    out
}

/// A word's leading `/` stays with it: `/quran` never ends a line with the
/// `/` and starts the next with `quran` (browsers keep slash commands
/// whole too). UAX #14 alone allows a break after `/`.
fn after_leading_slash(text: &str, pos: usize) -> bool {
    let (before, after) = text.split_at(pos);
    let mut back = before.chars().rev();
    if back.next() != Some('/') || !after.chars().next().is_some_and(char::is_alphanumeric) {
        return false;
    }
    back.next()
        .is_none_or(|c| c.is_whitespace() || matches!(c, '\u{2066}'..='\u{2069}'))
}

/// Byte offsets of the `/` that starts a slash command with a Latin name
/// (`/play`, `/quran start`): at the start of the text or after a space, an
/// isolate mark or an opening bracket or quote, and followed by an ASCII
/// letter or digit. Paths (`a/b`) and addresses (`https://`) are left alone.
pub fn command_slashes(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.match_indices('/').map(|(i, _)| i).filter(move |&i| {
        let next_ok = text[i + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric());
        let prev_ok = text[..i].chars().next_back().is_none_or(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '\u{2066}'
                        ..='\u{2069}'
                            | '\u{200E}'
                            | '\u{200F}'
                            | '('
                            | '['
                            | '{'
                            | '"'
                            | '\''
                            | '«'
                            | '“'
                            | '‘'
                )
        });
        next_ok && prev_ok
    })
}

/// UAX #9 analysis of `text` (`level`: the paragraph level, `None` from its
/// first strong letter) in which every slash command's `/`
/// ([`command_slashes`]) counts as a Latin letter, so it reads with its
/// name: "اكتب /play" keeps "/play", not "play/". Same byte offsets as
/// `text`; for code that reorders with `unicode_bidi` itself (the composer).
pub fn command_bidi_info(text: &str, level: Option<Level>) -> BidiInfo<'_> {
    let slashes: Vec<usize> = command_slashes(text).collect();
    if slashes.is_empty() {
        return BidiInfo::new(text, level);
    }
    let mut bytes = text.as_bytes().to_vec();
    for i in slashes {
        bytes[i] = b'a';
    }
    let proxy = String::from_utf8(bytes).expect("an ASCII byte for an ASCII byte");
    let info = BidiInfo::new(&proxy, level);
    BidiInfo {
        text,
        original_classes: info.original_classes,
        levels: info.levels,
        paragraphs: info.paragraphs,
    }
}

/// Break one hard line into line ranges (each with "ends at a forced
/// break"), greedily, at UAX #14 opportunities outside atoms.
fn break_lines<M>(
    text: &str,
    hard: Range<usize>,
    atoms: &[Range<usize>],
    max_width: f32,
    measure: &mut M,
) -> Vec<(Range<usize>, bool)>
where
    M: FnMut(&str, Range<usize>) -> f32,
{
    let s = &text[hard.clone()];
    let inside_atom = |pos: usize| atoms.iter().any(|a| a.start < pos && pos < a.end);
    let opportunities: Vec<(usize, bool)> = linebreaks(s)
        .map(|(i, op)| (hard.start + i, op == BreakOpportunity::Mandatory))
        .filter(|&(pos, _)| pos == hard.end || !inside_atom(pos))
        .filter(|&(pos, _)| !after_leading_slash(text, pos))
        .collect();

    // A line that fits as a whole stays whole. Its words measured one by one
    // add up to a little more than the line itself (kerning, rounding), so a
    // box exactly as wide as its text lost the last word to a second line.
    let wraps = max_width.is_finite() && {
        let content = hard.start..trim_end(text, hard.clone());
        content.is_empty() || measure(&text[content.clone()], content) > max_width + EPSILON
    };
    let mut lines = Vec::new();
    let mut line_start = hard.start;
    let mut width = 0.0f32;
    let mut seg_start = hard.start;
    for (pos, mandatory) in opportunities {
        if !wraps && !(mandatory && pos != hard.end) {
            if pos == hard.end {
                break;
            }
            continue;
        }
        let seg = seg_start..pos;
        seg_start = pos;
        if wraps && !seg.is_empty() {
            let content_end = trim_end(text, seg.clone());
            let content_w = if content_end > seg.start {
                measure(&text[seg.start..content_end], seg.start..content_end)
            } else {
                0.0
            };
            let space_w = if content_end < seg.end {
                measure(&text[content_end..seg.end], content_end..seg.end)
            } else {
                0.0
            };
            if seg.start > line_start && width + content_w > max_width + EPSILON {
                lines.push((line_start..seg.start, false));
                line_start = seg.start;
                width = 0.0;
            }
            if seg.start == line_start && content_w > max_width + EPSILON {
                // A word wider than the line (a long link): break it between
                // clusters, never inside an atom (CSS overflow-wrap: anywhere).
                let pieces = split_long(text, seg.start..content_end, atoms, max_width, measure);
                let (last, rest) = pieces.split_last().expect("at least one piece");
                for p in rest {
                    lines.push((p.clone(), false));
                }
                line_start = last.start;
                width = measure(&text[last.clone()], last.clone());
            } else {
                width += content_w;
            }
            width += space_w;
        }
        if mandatory && pos != hard.end {
            lines.push((line_start..pos, true));
            line_start = pos;
            width = 0.0;
        }
    }
    lines.push((line_start..hard.end, false));
    // A forced break at the very end leaves an empty line after it.
    if s.ends_with(is_forced_break) {
        if let Some(last) = lines.last_mut() {
            last.1 = true;
        }
        lines.push((hard.end..hard.end, false));
    }
    lines
}

/// Split `range` into pieces at most `max_width` wide (each at least one
/// cluster), by binary search over cluster boundaries.
fn split_long<M>(
    text: &str,
    range: Range<usize>,
    atoms: &[Range<usize>],
    max_width: f32,
    measure: &mut M,
) -> Vec<Range<usize>>
where
    M: FnMut(&str, Range<usize>) -> f32,
{
    let ends: Vec<usize> = clusters_of(text, range.clone(), atoms)
        .iter()
        .map(|c| c.end)
        .collect();
    let mut pieces = Vec::new();
    let mut start = range.start;
    let mut first = 0; // index into `ends` of the first cluster of the piece
    while first < ends.len() {
        // Largest k >= first with width(start..ends[k]) <= max_width.
        let (mut lo, mut hi) = (first, ends.len() - 1);
        let mut best = first;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            if measure(&text[start..ends[mid]], start..ends[mid]) <= max_width + EPSILON {
                best = mid;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        pieces.push(start..ends[best]);
        start = ends[best];
        first = best + 1;
    }
    if pieces.is_empty() {
        pieces.push(range);
    }
    pieces
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PieceKind {
    Text,
    Atom(usize),
    TrailingWhitespace,
}

struct Piece {
    range: Range<usize>,
    level: Level,
    kind: PieceKind,
    /// Clusters (logical indices) in the piece.
    clusters: Range<usize>,
}

/// Reorder one line (UAX #9 L1 via `reordered_levels`, then L2 on pieces)
/// and measure its runs.
#[allow(clippy::too_many_arguments)]
fn build_line<M>(
    text: &str,
    bidi: &ParagraphBidiInfo<'_>,
    hard_start: usize,
    range: Range<usize>,
    direction: Direction,
    atoms: &[Range<usize>],
    hard_break: bool,
    measure: &mut M,
) -> Line
where
    M: FnMut(&str, Range<usize>) -> f32,
{
    if range.is_empty() {
        return empty_line(range.start, direction, hard_break);
    }
    let local = range.start - hard_start..range.end - hard_start;
    let levels = bidi.reordered_levels(local);
    let level_at = |pos: usize| levels[pos - hard_start];

    let clusters = clusters_of(text, range.clone(), atoms);
    let content_end = trim_end(text, range.clone());
    let trailing = content_end..range.end;

    // Pieces: maximal stretches of clusters with one level and one kind. A
    // cluster takes the level of its first byte, so a grapheme (emoji with
    // ZWJ, letter with marks) is never split between runs.
    let mut pieces: Vec<Piece> = Vec::new();
    for (i, c) in clusters.iter().enumerate() {
        let kind = if let Some(a) = atoms.iter().position(|a| *a == *c) {
            PieceKind::Atom(a)
        } else if c.start >= trailing.start {
            PieceKind::TrailingWhitespace
        } else {
            PieceKind::Text
        };
        let level = if kind == PieceKind::TrailingWhitespace {
            direction.level()
        } else {
            level_at(c.start)
        };
        match pieces.last_mut() {
            Some(p)
                if p.kind == kind && p.level == level && !matches!(kind, PieceKind::Atom(_)) =>
            {
                p.range.end = c.end;
                p.clusters.end = i + 1;
            }
            _ => pieces.push(Piece {
                range: c.clone(),
                level,
                kind,
                clusters: i..i + 1,
            }),
        }
    }

    // L2: from the highest level down to the lowest odd level, reverse every
    // maximal sequence of pieces at that level or higher.
    let max = pieces.iter().map(|p| p.level.number()).max().unwrap_or(0);
    let min_odd = pieces
        .iter()
        .map(|p| p.level.number())
        .min()
        .map(|m| if m % 2 == 0 { m + 1 } else { m })
        .unwrap_or(1);
    let mut level = max;
    while level >= min_odd {
        let mut i = 0;
        while i < pieces.len() {
            if pieces[i].level.number() < level {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < pieces.len() && pieces[j].level.number() >= level {
                j += 1;
            }
            pieces[i..j].reverse();
            i = j;
        }
        level -= 1;
    }

    // Measure runs and place them.
    let mut runs: Vec<Run> = pieces
        .iter()
        .map(|p| Run {
            range: p.range.clone(),
            level: p.level.number(),
            is_rtl: p.level.is_rtl(),
            x: 0.0,
            width: measure(&text[p.range.clone()], p.range.clone()),
            atom: match p.kind {
                PieceKind::Atom(a) => Some(a),
                _ => None,
            },
            is_trailing_whitespace: p.kind == PieceKind::TrailingWhitespace,
        })
        .collect();
    let trailing_width: f32 = runs
        .iter()
        .filter(|r| r.is_trailing_whitespace)
        .map(|r| r.width)
        .sum();
    let width: f32 = runs
        .iter()
        .filter(|r| !r.is_trailing_whitespace)
        .map(|r| r.width)
        .sum();
    let mut x = if direction.is_rtl() {
        -trailing_width
    } else {
        0.0
    };
    for r in &mut runs {
        r.x = x;
        x += r.width;
    }

    // Clusters in visual order.
    let mut visual = Vec::with_capacity(clusters.len());
    for (run_index, p) in pieces.iter().enumerate() {
        let rtl = p.level.is_rtl();
        let mut indices: Vec<usize> = p.clusters.clone().collect();
        if rtl {
            indices.reverse();
        }
        for i in indices {
            visual.push(Cluster {
                range: clusters[i].clone(),
                is_rtl: rtl,
                logical_index: i,
                run: run_index,
            });
        }
    }

    Line {
        range,
        direction,
        runs,
        clusters: visual,
        width,
        trailing_whitespace: trailing,
        trailing_whitespace_width: trailing_width,
        hard_break,
    }
}

#[cfg(test)]
mod slash_tests {
    use super::after_leading_slash;

    #[test]
    fn a_slash_command_stays_whole() {
        assert!(after_leading_slash("see /quran", 5));
        assert!(after_leading_slash("/quran", 1));
        assert!(after_leading_slash("\u{2068}/quran", 4));
        assert!(!after_leading_slash("a/b", 2));
        assert!(!after_leading_slash("https://x.y/path", 12));
        assert!(!after_leading_slash("/ x", 1));
    }

    #[test]
    fn command_slashes_found() {
        let found = |s: &str| super::command_slashes(s).collect::<Vec<_>>();
        assert_eq!(found("/play"), vec![0]);
        assert_eq!(found("شغّل /play الآن"), vec!["شغّل ".len()]);
        assert_eq!(found("(/help)"), vec![1]);
        assert!(found("a/b").is_empty());
        assert!(found("https://x.y/path").is_empty());
        assert!(found("1 / 2").is_empty());
        assert!(found("/آية").is_empty());
    }

    #[test]
    fn command_bidi_info_keeps_the_slash_with_its_name() {
        use unicode_bidi::Level;
        let visual = |text: &str| -> Vec<(String, bool)> {
            let info = super::command_bidi_info(text, Some(Level::rtl()));
            assert_eq!(info.text, text);
            let para = &info.paragraphs[0];
            let (levels, runs) = info.visual_runs(para, para.range.clone());
            runs.into_iter()
                .filter(|r| !r.is_empty())
                .map(|r| (text[r.clone()].to_string(), levels[r.start].is_rtl()))
                .collect()
        };
        // "/play" is one left-to-right run, slash first
        let runs = visual("اكتب /play");
        assert!(runs.contains(&("/play".to_string(), false)), "{runs:?}");
        let runs = visual("/play شغّل");
        assert!(runs.contains(&("/play".to_string(), false)), "{runs:?}");
        // paths keep the plain analysis
        let plain = unicode_bidi::BidiInfo::new("ملف a/b", Some(Level::rtl()));
        assert_eq!(
            super::command_bidi_info("ملف a/b", Some(Level::rtl())).levels,
            plain.levels
        );
        // offsets are the text's: the caret code reads the same bytes
        let info = super::command_bidi_info("اكتب /play", None);
        assert_eq!(info.levels.len(), "اكتب /play".len());
        assert!(info.paragraphs[0].level.is_rtl());
    }

    #[test]
    fn a_command_in_an_arabic_line_keeps_its_slash_in_front() {
        use super::{BaseDirection, LayoutOptions, layout_paragraph};
        use crate::Direction;
        for text in ["اكتب /play للتشغيل", "/play"] {
            let options = LayoutOptions {
                base: BaseDirection::Fixed(Direction::Rtl),
                max_width: f32::INFINITY,
                atoms: &[],
            };
            let layout = layout_paragraph(text, &options, |s, _| s.chars().count() as f32);
            let line = &layout.lines[0];
            let slash = text.find('/').unwrap();
            // the run holding the slash is left to right and also holds "play"
            let run = line.runs.iter().find(|r| r.range.contains(&slash)).unwrap();
            assert!(!run.is_rtl, "{text:?}: {:?}", line.runs);
            assert!(
                text[run.range.clone()].contains("/play"),
                "{text:?}: {:?}",
                line.runs
            );
        }
    }
}

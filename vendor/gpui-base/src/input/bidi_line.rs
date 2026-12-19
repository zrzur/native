// Added by Zrzur (2026); not part of the upstream crate. See vendor/README.md.
//! (Zrzur) Shaping an input line in visual order.
//!
//! GPUI shapes a line as one left-to-right run, so a line that mixes Arabic
//! and Latin shows its words in typing order ("مرحبا Zrzur سلام" read as
//! "سلام Zrzur مرحبا"). Here the line is split into the Unicode bidi
//! algorithm's visual runs (UAX #9, the paragraph direction from its first
//! strong letter, as `dir="auto"`), each run is shaped on its own and placed
//! left to right in visual order, keeping each glyph's offset in the text.
//! `LineLayout::rtl` marks the right-to-left runs so GPUI's carets and hit
//! tests map offsets and x correctly. Lines with no right-to-left letter are
//! shaped as before.
//!
//! The interface, not the text, decides where a line starts (Maher
//! 2026-12-18, evening: one side for everything, the eye does not jump):
//! Arabic typed in the English interface starts at the left edge and
//! English in the Arabic interface at the right edge ([`start_edge`]). Each
//! paragraph is still shaped in its own reading order (its first strong
//! letter, as `dir="auto"`), so Arabic words read right to left inside a
//! left-aligned line.

use std::ops::Range;

use gpui::{LineLayout, Pixels, ShapedLine, ShapedRun, SharedString, TextAlign, TextRun, Window, px};
use unicode_bidi::{BidiClass, BidiInfo, Level};

/// The direction of a paragraph from its first strong letter (UAX #9 P2/P3,
/// as `dir="auto"`): `Some(true)` right to left, `Some(false)` left to right,
/// `None` when it has no strong letter (only digits, emoji, punctuation or
/// nothing). Looks at the first 4096 characters at most.
pub fn first_strong_rtl(text: impl IntoIterator<Item = char>) -> Option<bool> {
    text.into_iter()
        .take(4096)
        .find_map(|c| match unicode_bidi::bidi_class(c) {
            BidiClass::L => Some(false),
            BidiClass::R | BidiClass::AL => Some(true),
            _ => None,
        })
}

/// The edge a paragraph reads from: its own direction, or when it has no
/// strong letter (an empty line, digits or emoji only) the direction of the
/// whole text (`fallback_rtl`, itself the interface's when the text has no
/// letter at all), as an empty line of a `dir="auto"` box. Orders a line;
/// where it is placed is [`start_edge`].
pub fn paragraph_align(para_rtl: Option<bool>, fallback_rtl: bool) -> TextAlign {
    if para_rtl.unwrap_or(fallback_rtl) {
        TextAlign::Right
    } else {
        TextAlign::Left
    }
}

/// The edge every paragraph of a text area starts at, whatever it reads
/// in: the interface's start edge (left in a left-to-right layout, right in
/// a right-to-left one). A single-line field keeps the alignment it was
/// given (the `Input` takes it from the layout direction; `Field::ltr` and
/// centred fields set theirs apart on purpose), its text does not move it.
pub fn start_edge(rtl_layout: bool) -> TextAlign {
    if rtl_layout { TextAlign::Right } else { TextAlign::Left }
}

/// A row that holds inline tokens (custom emoji drawn as pictures) in visual
/// order: its pieces from left to right, each a byte range of `text` that is
/// either one whole token or text of one direction, with whether it reads
/// right to left. A token counts as a neutral object (U+FFFC) for the bidi
/// algorithm, so its source text (a Latin id) does not turn the row around.
/// `tokens` are byte ranges in `text`, sorted.
pub fn visual_pieces(text: &str, tokens: &[Range<usize>], para_rtl: bool) -> Vec<(Range<usize>, bool)> {
    if text.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<Range<usize>> = tokens
        .iter()
        .map(|t| t.start.min(text.len())..t.end.min(text.len()))
        .filter(|t| !t.is_empty())
        .collect();
    let split = |run: Range<usize>| -> Vec<Range<usize>> {
        let mut cuts: Vec<usize> = tokens
            .iter()
            .flat_map(|t| [t.start, t.end])
            .filter(|&c| c > run.start && c < run.end)
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut parts = Vec::with_capacity(cuts.len() + 1);
        let mut at = run.start;
        for c in cuts {
            parts.push(at..c);
            at = c;
        }
        parts.push(at..run.end);
        parts
    };
    let logical = || split(0..text.len()).into_iter().map(|r| (r, false)).collect();
    // A token's bytes become '*' (a neutral, as U+FFFC), same length
    let mut masked = text.as_bytes().to_vec();
    for t in &tokens {
        masked[t.clone()].fill(b'*');
    }
    // (Zrzur) a slash command's `/` reads with its name ("/play", not
    // "play/"): an 'a' stands for it, as in messages (zrzur-bidi)
    for i in zrzur_bidi::command_slashes(text) {
        if masked[i] == b'/' {
            masked[i] = b'a';
        }
    }
    let Ok(masked) = String::from_utf8(masked) else {
        return logical();
    };
    if !para_rtl && !has_rtl(&masked) {
        return logical();
    }
    let level = if para_rtl { Level::rtl() } else { Level::ltr() };
    let info = BidiInfo::new(&masked, Some(level));
    let Some(para) = info.paragraphs.first() else {
        return logical();
    };
    let (levels, runs) = info.visual_runs(para, para.range.clone());
    let mut out = Vec::new();
    for run in runs {
        if run.is_empty() {
            continue;
        }
        let rtl = levels[run.start].is_rtl();
        let mut parts = split(run);
        if rtl {
            parts.reverse();
        }
        out.extend(parts.into_iter().map(|p| (p, rtl)));
    }
    out
}

fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32,
            0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
    })
}

/// The runs covering `start..end` of the text, cut to it
fn slice_runs(runs: &[TextRun], start: usize, end: usize) -> Vec<TextRun> {
    let mut out = Vec::new();
    let mut at = 0usize;
    for run in runs {
        let (a, b) = (at, at + run.len);
        at = b;
        let (s, e) = (a.max(start), b.min(end));
        if s < e {
            let mut r = run.clone();
            r.len = e - s;
            out.push(r);
        }
        if at >= end {
            break;
        }
    }
    out
}

/// `shape_line` in visual order for a line with right-to-left text.
/// `para_rtl` is the direction of the paragraph the line is; `None` takes it
/// from the line's own first strong letter.
pub(crate) fn shape_line(
    window: &mut Window,
    text: SharedString,
    font_size: Pixels,
    runs: &[TextRun],
    para_rtl: Option<bool>,
) -> ShapedLine {
    if !(has_rtl(&text) || para_rtl == Some(true)) {
        return window.text_system().shape_line(text, font_size, runs, None);
    }
    let owned = text.to_string();
    let level = para_rtl.map(|rtl| if rtl { Level::rtl() } else { Level::ltr() });
    let info = zrzur_bidi::command_bidi_info(&owned, level);
    shape_row(window, text, font_size, runs, Some(&info), 0)
}

/// The bidi analysis of a whole paragraph (one logical line of a text area),
/// made once and shared by its wrapped rows, so a neutral at a row's edge
/// (the `/` of a wrapped link, a `»`) is resolved between its neighbours in
/// the paragraph, as a browser does, not at the row's edge. `None` for a
/// left-to-right paragraph without right-to-left letters. A slash command's
/// `/` reads with its name (`zrzur_bidi::command_bidi_info`): "اكتب /play"
/// shows "/play", not "play/"; offsets stay the text's.
pub(crate) fn paragraph_bidi(text: &str, para_rtl: bool) -> Option<BidiInfo<'_>> {
    (para_rtl || has_rtl(text)).then(|| {
        zrzur_bidi::command_bidi_info(text, Some(if para_rtl { Level::rtl() } else { Level::ltr() }))
    })
}

/// Swap a paired punctuation mark for its mirror image (Bidi_Mirrored), as
/// in a right-to-left run: `»` reads `«`, `(` reads `)`. Same byte length.
pub fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        _ => c,
    }
}

/// The pieces a right-to-left run of `t` is shaped in, left to right, as
/// ranges of `t`. GPUI shapes a piece with a left-to-right base, so only the
/// stretch from the first to the last right-to-left letter goes as one piece
/// (the neutrals inside it fall between two such letters and read right to
/// left there too); the neutrals at its ends (spaces, `**`, `#`, `»`, emoji)
/// are shaped one grapheme each and placed in reverse: the run's logical end
/// on its left, its start on its right.
pub fn rtl_pieces(t: &str) -> Vec<(Range<usize>, bool)> {
    use unicode_segmentation::UnicodeSegmentation as _;
    let strong = |c: char| matches!(unicode_bidi::bidi_class(c), BidiClass::R | BidiClass::AL);
    let first = t.char_indices().find(|&(_, c)| strong(c)).map(|(i, _)| i);
    let last = t
        .char_indices()
        .rev()
        .find(|&(_, c)| strong(c))
        .map(|(i, c)| i + c.len_utf8());
    let edge = |from: usize, to: usize| -> Vec<(Range<usize>, bool)> {
        let mut v: Vec<(Range<usize>, bool)> = t[from..to]
            .grapheme_indices(true)
            .map(|(i, g)| (from + i..from + i + g.len(), true))
            .collect();
        v.reverse();
        v
    };
    match (first, last) {
        (Some(a), Some(b)) => {
            // marks and joiners that follow the last letter stay on it
            let b = b + t[b..]
                .char_indices()
                .find(|&(_, c)| !matches!(unicode_bidi::bidi_class(c), BidiClass::NSM | BidiClass::BN))
                .map_or(t.len() - b, |(i, _)| i);
            let mut v = edge(b, t.len());
            v.push((a..b, false));
            v.extend(edge(0, a));
            v
        }
        _ => edge(0, t.len()),
    }
}

/// `shape_line` for one row (`text`) of a paragraph analysed in `bidi`, the
/// row starting at `row_start` in it. With no analysis, the row is shaped
/// as GPUI does.
pub(crate) fn shape_row(
    window: &mut Window,
    text: SharedString,
    font_size: Pixels,
    runs: &[TextRun],
    bidi: Option<&BidiInfo<'_>>,
    row_start: usize,
) -> ShapedLine {
    let shaped = window.text_system().shape_line(text.clone(), font_size, runs, None);
    let Some(info) = bidi else {
        return shaped;
    };
    let row = row_start..row_start + text.len();
    if runs.iter().map(|r| r.len).sum::<usize>() != text.len() || row.end > info.text.len() {
        return shaped;
    }
    let Some(para) = info
        .paragraphs
        .iter()
        .find(|p| p.range.start <= row.start && row.end <= p.range.end)
    else {
        return shaped;
    };
    let (levels, visual) = info.visual_runs(para, row.clone());
    let mut glyph_runs: Vec<ShapedRun> = Vec::new();
    let mut rtl = Vec::new();
    let (mut x, mut ascent, mut descent) = (px(0.), shaped.ascent, shaped.descent);
    for run in visual {
        if run.is_empty() {
            continue;
        }
        let is_rtl = levels[run.start].is_rtl();
        // in the row's own offsets from here
        let range = run.start - row_start..run.end - row_start;
        if is_rtl {
            rtl.push(range.clone());
        }
        let pieces: Vec<(Range<usize>, bool)> = if is_rtl {
            rtl_pieces(&text[range.clone()])
                .into_iter()
                .map(|(r, edge)| (range.start + r.start..range.start + r.end, edge))
                .collect()
        } else {
            vec![(range.clone(), false)]
        };
        for (part, edge) in pieces {
            let piece: SharedString = if edge {
                text[part.clone()].chars().map(mirrored).collect::<String>().into()
            } else {
                text[part.clone()].to_string().into()
            };
            let piece_runs = slice_runs(runs, part.start, part.end);
            let line = window.text_system().shape_line(piece, font_size, &piece_runs, None);
            for run in line.runs.iter() {
                let mut glyphs = run.glyphs.clone();
                glyphs.translate(part.start, x);
                glyph_runs.push(ShapedRun { font_id: run.font_id, glyphs });
            }
            ascent = ascent.max(line.ascent);
            descent = descent.max(line.descent);
            x += line.width;
        }
    }
    if rtl.is_empty() {
        return shaped;
    }
    let layout = LineLayout { font_size, width: x, ascent, descent, runs: glyph_runs, len: text.len(), rtl };
    shaped.with_layout(layout)
}

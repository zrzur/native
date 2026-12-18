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

use gpui::{LineLayout, Pixels, ShapedLine, ShapedRun, SharedString, TextRun, Window, px};
use unicode_bidi::BidiInfo;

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

/// `shape_line` in visual order for a line with right-to-left text
pub(crate) fn shape_line(window: &mut Window, text: SharedString, font_size: Pixels, runs: &[TextRun]) -> ShapedLine {
    let shaped = window.text_system().shape_line(text.clone(), font_size, runs, None);
    if !has_rtl(&text) || runs.iter().map(|r| r.len).sum::<usize>() != text.len() {
        return shaped;
    }
    let info = BidiInfo::new(&text, None);
    let Some(para) = info.paragraphs.first() else {
        return shaped;
    };
    let (levels, visual) = info.visual_runs(para, para.range.clone());
    let mut glyph_runs: Vec<ShapedRun> = Vec::new();
    let mut rtl = Vec::new();
    let (mut x, mut ascent, mut descent) = (px(0.), shaped.ascent, shaped.descent);
    for range in visual {
        if range.is_empty() {
            continue;
        }
        let is_rtl = levels[range.start].is_rtl();
        if is_rtl {
            rtl.push(range.clone());
        }
        // GPUI shapes a piece with a left-to-right base, so spaces at the
        // ends of a right-to-left piece would land on the wrong side: shape
        // them apart and place them where they belong (the piece's logical
        // end on its left, its start on its right)
        let pieces: Vec<std::ops::Range<usize>> = if is_rtl {
            let t = &text[range.clone()];
            let lead = t.len() - t.trim_start().len();
            let trail = t.len() - t.trim_end().len();
            if lead + trail >= t.len() {
                vec![range.clone()]
            } else {
                let core = range.start + lead..range.end - trail;
                [range.end - trail..range.end, core, range.start..range.start + lead]
                    .into_iter()
                    .filter(|r| !r.is_empty())
                    .collect()
            }
        } else {
            vec![range.clone()]
        };
        for part in pieces {
            let piece: SharedString = text[part.clone()].to_string().into();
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

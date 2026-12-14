//! Carets and selection for an Arabic-capable text input.
//!
//! A logical offset can show at two places where directions change, so a
//! caret carries an [`Affinity`]: the cluster it sticks to. `Upstream`
//! sticks to the cluster that ends at the offset (the one just typed),
//! `Downstream` to the cluster that starts there. The same rule picks the
//! line at a soft wrap: the end of line 1 (`Upstream`) or the start of
//! line 2 (`Downstream`).

use std::ops::Range;

use unicode_segmentation::GraphemeCursor;

use crate::layout::{Line, ParagraphLayout};

/// Which neighbouring cluster a caret sticks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Affinity {
    /// The cluster that ends at the offset (logically before it).
    Upstream,
    /// The cluster that starts at the offset (logically after it).
    #[default]
    Downstream,
}

/// A caret: a byte offset in the paragraph text plus its affinity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Caret {
    /// Byte offset, on a cluster boundary.
    pub offset: usize,
    /// Side it sticks to.
    pub affinity: Affinity,
}

impl Caret {
    /// A caret sticking to the cluster before `offset`.
    pub fn upstream(offset: usize) -> Caret {
        Caret {
            offset,
            affinity: Affinity::Upstream,
        }
    }

    /// A caret sticking to the cluster after `offset`.
    pub fn downstream(offset: usize) -> Caret {
        Caret {
            offset,
            affinity: Affinity::Downstream,
        }
    }
}

/// A visual direction of movement (arrow keys).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movement {
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
}

/// A cluster with its horizontal extent, in the line's coordinates (see
/// [`Line`]); same order as [`Line::clusters`] (visual, left to right).
#[derive(Clone, Debug, PartialEq)]
pub struct PositionedCluster {
    /// Byte range in the paragraph text.
    pub range: Range<usize>,
    /// Direction of the cluster.
    pub is_rtl: bool,
    /// Left edge.
    pub left: f32,
    /// Right edge.
    pub right: f32,
}

impl Line {
    /// Horizontal extents of the clusters, measured as prefixes of each run
    /// in logical order (`measure` as in [`crate::layout_paragraph`]). A
    /// prefix of an Arabic word is shaped with a final form where the full
    /// word has a medial one, so edges inside a word can be off by a pixel;
    /// a caller with exact glyph positions (GPUI `ShapedLine::x_for_index`
    /// per run) can build [`PositionedCluster`]s itself.
    pub fn cluster_positions<M>(&self, text: &str, mut measure: M) -> Vec<PositionedCluster>
    where
        M: FnMut(&str, Range<usize>) -> f32,
    {
        let mut out: Vec<PositionedCluster> = self
            .clusters
            .iter()
            .map(|c| PositionedCluster {
                range: c.range.clone(),
                is_rtl: c.is_rtl,
                left: 0.0,
                right: 0.0,
            })
            .collect();
        let mut i = 0;
        while i < self.clusters.len() {
            let run_index = self.clusters[i].run;
            let mut j = i;
            while j < self.clusters.len() && self.clusters[j].run == run_index {
                j += 1;
            }
            let run = &self.runs[run_index];
            if run.atom.is_some() {
                for p in &mut out[i..j] {
                    p.left = run.x;
                    p.right = run.right();
                }
            } else {
                // Visual positions i..j; in logical order they are the same
                // clusters, reversed for a right-to-left run.
                let mut logical: Vec<usize> = (i..j).collect();
                if run.is_rtl {
                    logical.reverse();
                }
                let mut before = 0.0f32;
                for k in logical {
                    let end = out[k].range.end;
                    let upto = if end == run.range.end {
                        run.width
                    } else {
                        measure(&text[run.range.start..end], run.range.start..end)
                            .clamp(before, run.width)
                    };
                    if run.is_rtl {
                        out[k].right = run.right() - before;
                        out[k].left = run.right() - upto;
                    } else {
                        out[k].left = run.x + before;
                        out[k].right = run.x + upto;
                    }
                    before = upto;
                }
            }
            i = j;
        }
        out
    }

    /// Visual boundary (0 = left edge, `clusters.len()` = right edge) where
    /// a caret on this line is drawn.
    pub fn caret_visual_index(&self, caret: Caret) -> usize {
        let n = self.clusters.len();
        if n == 0 {
            return 0;
        }
        let ending = self
            .clusters
            .iter()
            .position(|c| c.range.end == caret.offset);
        let starting = self
            .clusters
            .iter()
            .position(|c| c.range.start == caret.offset);
        let from_ending = |v: usize| if self.clusters[v].is_rtl { v } else { v + 1 };
        let from_starting = |v: usize| if self.clusters[v].is_rtl { v + 1 } else { v };
        match (caret.affinity, ending, starting) {
            (crate::Affinity::Upstream, Some(v), _) => from_ending(v),
            (crate::Affinity::Downstream, _, Some(v)) => from_starting(v),
            (_, Some(v), None) => from_ending(v),
            (_, None, Some(v)) => from_starting(v),
            _ => {
                // Inside a cluster (snap to its start) or off the line.
                if let Some(v) = self
                    .clusters
                    .iter()
                    .position(|c| c.range.contains(&caret.offset))
                {
                    from_starting(v)
                } else if (caret.offset <= self.range.start) != self.direction.is_rtl() {
                    0
                } else {
                    n
                }
            }
        }
    }

    /// Caret on the left (`right_side = false`) or right edge of the
    /// cluster at visual position `v`.
    fn edge_caret(&self, v: usize, right_side: bool) -> Caret {
        let c = &self.clusters[v];
        // The left edge of an LTR cluster is its logical start; of an RTL
        // cluster its logical end. A caret at that edge sticks to `c`.
        if right_side != c.is_rtl {
            Caret::upstream(c.range.end)
        } else {
            Caret::downstream(c.range.start)
        }
    }

    /// The caret one cluster to the right, or `None` at the right edge.
    pub fn move_right(&self, caret: Caret) -> Option<Caret> {
        let k = self.caret_visual_index(caret);
        (k < self.clusters.len()).then(|| self.edge_caret(k, true))
    }

    /// The caret one cluster to the left, or `None` at the left edge.
    pub fn move_left(&self, caret: Caret) -> Option<Caret> {
        let k = self.caret_visual_index(caret);
        (k > 0).then(|| self.edge_caret(k - 1, false))
    }

    /// `x` of a caret, from [`Line::cluster_positions`]. 0 on an empty
    /// line (paint it at [`Line::aligned_x`]).
    pub fn caret_x(&self, caret: Caret, positions: &[PositionedCluster]) -> f32 {
        let k = self.caret_visual_index(caret);
        match positions.get(k) {
            Some(p) => p.left,
            None => positions.last().map_or(0.0, |p| p.right),
        }
    }

    /// The caret nearest to `x` (line coordinates): the nearer edge of the
    /// cluster under `x`, sticking to that cluster.
    pub fn hit_test(&self, x: f32, positions: &[PositionedCluster]) -> Caret {
        let Some(first) = positions.first() else {
            return Caret::downstream(self.range.start);
        };
        if x <= first.left {
            return self.edge_caret(0, false);
        }
        for (v, p) in positions.iter().enumerate() {
            if x < p.right {
                return self.edge_caret(v, x >= (p.left + p.right) / 2.0);
            }
        }
        self.edge_caret(positions.len() - 1, true)
    }

    /// Horizontal spans (left to right, merged) that a logical selection
    /// covers on this line; a mixed-direction selection can be several.
    pub fn selection_spans(
        &self,
        selection: Range<usize>,
        positions: &[PositionedCluster],
    ) -> Vec<Range<f32>> {
        let mut spans: Vec<Range<f32>> = Vec::new();
        for p in positions {
            if p.range.start < selection.end && selection.start < p.range.end {
                match spans.last_mut() {
                    Some(last) if (last.end - p.left).abs() < 1e-3 => last.end = p.right,
                    _ => spans.push(p.left..p.right),
                }
            }
        }
        spans
    }
}

impl ParagraphLayout {
    /// Index of the line a caret is on. At a soft wrap the offset ends one
    /// line and starts the next: `Upstream` picks the first.
    pub fn line_index(&self, caret: Caret) -> usize {
        let last = self.lines.len() - 1;
        let i = self
            .lines
            .partition_point(|l| l.range.end < caret.offset)
            .min(last);
        let line = &self.lines[i];
        if caret.affinity == Affinity::Downstream
            && caret.offset == line.range.end
            && i < last
            && self.lines[i + 1].range.start == caret.offset
        {
            i + 1
        } else {
            i
        }
    }

    /// Move a caret one step left or right on screen. At the edge of a
    /// line it goes to the logical start of the next line (when moving in
    /// the line's direction) or the logical end of the previous one; at
    /// the first or last line it stays.
    pub fn move_visually(&self, caret: Caret, movement: Movement) -> Caret {
        let i = self.line_index(caret);
        let line = &self.lines[i];
        let step = match movement {
            Movement::Left => line.move_left(caret),
            Movement::Right => line.move_right(caret),
        };
        if let Some(next) = step {
            return next;
        }
        let forward = (movement == Movement::Right) != line.direction.is_rtl();
        if forward {
            match self.lines.get(i + 1) {
                Some(next) => Caret::downstream(next.range.start),
                None => caret,
            }
        } else if i > 0 {
            Caret::upstream(self.lines[i - 1].range.end)
        } else {
            caret
        }
    }

    /// Caret at the logical start of the caret's line (Home).
    pub fn line_start(&self, caret: Caret) -> Caret {
        Caret::downstream(self.lines[self.line_index(caret)].range.start)
    }

    /// Caret at the logical end of the caret's line (End).
    pub fn line_end(&self, caret: Caret) -> Caret {
        Caret::upstream(self.lines[self.line_index(caret)].range.end)
    }
}

/// The cluster boundary after `offset` (Delete, logical right): the end of
/// the grapheme cluster, or of the atom, at `offset`. `text.len()` at the end.
pub fn next_boundary(text: &str, atoms: &[Range<usize>], offset: usize) -> usize {
    if offset >= text.len() {
        return text.len();
    }
    if let Some(a) = atoms.iter().find(|a| a.start <= offset && offset < a.end) {
        return a.end;
    }
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    let next = cursor
        .next_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(text.len());
    match atoms.iter().find(|a| offset < a.start && a.start < next) {
        Some(a) => a.start,
        None => next,
    }
}

/// The cluster boundary before `offset` (Backspace, logical left). 0 at
/// the start.
pub fn prev_boundary(text: &str, atoms: &[Range<usize>], offset: usize) -> usize {
    if offset == 0 {
        return 0;
    }
    let offset = offset.min(text.len());
    if let Some(a) = atoms.iter().find(|a| a.start < offset && offset <= a.end) {
        return a.start;
    }
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    let prev = cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0);
    match atoms.iter().rev().find(|a| prev < a.end && a.end < offset) {
        Some(a) => a.end,
        None => prev,
    }
}

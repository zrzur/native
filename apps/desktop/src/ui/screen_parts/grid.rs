//! (lane tall) The logic of the arrangement, with no drawing in it: parts in
//! rows from top to bottom, one to four beside each other in a row. Moving,
//! adding, removing, resizing, where a carried part would go, and the place
//! of everything in a box of a given size.
//!
//! The saved list stays flat ([`Part`], as before): a part with `beside` set
//! stands in the row of the part before it, `size` is its row's share of the
//! height and `wide` its share of the row's width. A file from before has
//! neither field, so it reads as it was: one part a row.

use crate::ui::settings::screen_layout::{
    MAX_CELLS, MAX_PARTS, MAX_ROWS, MIN_PARTS, MIN_SHARE, Part, make,
};

/// Between two rows and between two parts of a row
pub const GAP: f32 = 8.;
/// A folded row: its bar
pub const BAR: f32 = 30.;
/// The channels in one line
pub const CHIPS: f32 = 48.;

/// A box, start to end already turned for right-to-left
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// Between `self` (t = 0) and `to` (t = 1)
    pub fn toward(&self, to: &Rect, t: f32) -> Rect {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Rect {
            x: m(self.x, to.x),
            y: m(self.y, to.y),
            w: m(self.w, to.w),
            h: m(self.h, to.h),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub size: f64,
    pub cells: Vec<Part>,
}

impl Row {
    pub fn folded(&self) -> bool {
        self.cells.first().is_some_and(|p| p.folded)
    }

    /// A row that is as high as what it shows, whatever the window
    pub fn fixed(&self) -> Option<f32> {
        if self.folded() {
            Some(BAR)
        } else if self.cells.iter().all(|p| p.kind == "chips") {
            Some(CHIPS)
        } else {
            None
        }
    }

    fn least(&self) -> f32 {
        self.cells
            .iter()
            .map(|p| least_height(&p.kind))
            .fold(0., f32::max)
    }
}

/// The small parts of a phone's home screen, drawn without a bar
pub fn is_widget(kind: &str) -> bool {
    matches!(
        kind,
        "clock" | "picture" | "shortcuts" | "voice" | "friends" | "events" | "chats"
    )
}

pub fn least_height(kind: &str) -> f32 {
    match kind {
        "chips" => CHIPS,
        "clock" | "shortcuts" => 64.,
        k if is_widget(k) => 88.,
        // the call's stage: a picture and its buttons
        "stage" => 240.,
        _ => 120.,
    }
}

/// The narrowest it may be beside another
pub fn least_width(kind: &str) -> f32 {
    match kind {
        k if is_widget(k) => 160.,
        // the row of call buttons
        "stage" | "call" => 380.,
        _ => 260.,
    }
}

/// How high a new part starts (of 100)
pub fn first_size(kind: &str) -> f64 {
    match kind {
        "chips" => 5.,
        "clock" | "shortcuts" => 8.,
        k if is_widget(k) => 15.,
        _ => 30.,
    }
}

pub fn rows(parts: &[Part]) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for p in parts {
        match out.last_mut() {
            Some(row) if p.beside => row.cells.push(p.clone()),
            _ => out.push(Row {
                size: p.size,
                cells: vec![p.clone()],
            }),
        }
    }
    out
}

/// Back to the saved list: the row's height and fold on each of its parts,
/// the widths of a row adding up to 100
pub fn flat(rows: Vec<Row>) -> Vec<Part> {
    let mut out = vec![];
    for row in rows {
        let folded = row.folded();
        let total: f64 = row
            .cells
            .iter()
            .map(|p| p.wide)
            .sum::<f64>()
            .max(f64::MIN_POSITIVE);
        for (i, p) in row.cells.into_iter().enumerate() {
            let wide = p.wide / total * 100.;
            out.push(Part {
                beside: i > 0,
                size: row.size,
                wide,
                folded,
                ..p
            });
        }
    }
    out
}

fn at(rows: &[Row], id: &str) -> Option<(usize, usize)> {
    rows.iter()
        .enumerate()
        .find_map(|(r, row)| row.cells.iter().position(|p| p.id == id).map(|c| (r, c)))
}

/// Takes a part out; its row goes when it was alone in it
fn take(rows: &mut Vec<Row>, id: &str) -> Option<Part> {
    let (r, c) = at(rows, id)?;
    let part = rows[r].cells.remove(c);
    if rows[r].cells.is_empty() {
        rows.remove(r);
    }
    Some(part)
}

/// Where a part goes, counted in the rows without it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// a row of its own, before row `n`
    Row(usize),
    Beside {
        row: usize,
        cell: usize,
    },
}

/// Whether one more part may stand in the row
fn has_room(row: &Row, kind: &str, width: f32) -> bool {
    let n = row.cells.len() + 1;
    n <= MAX_CELLS
        && kind != "chips"
        && row.cells.iter().all(|p| p.kind != "chips")
        && row.cells.iter().map(|p| least_width(&p.kind)).sum::<f32>()
            + least_width(kind)
            + GAP * (n - 1) as f32
            <= width
}

fn insert(rows: &mut Vec<Row>, mut part: Part, spot: Spot) {
    match spot {
        Spot::Beside { row, cell } if row < rows.len() => {
            let r = &mut rows[row];
            // as wide as the others are on average
            part.wide = r.cells.iter().map(|p| p.wide).sum::<f64>() / r.cells.len().max(1) as f64;
            part.folded = r.folded();
            r.cells.insert(cell.min(r.cells.len()), part);
        }
        Spot::Beside { row, .. } | Spot::Row(row) => {
            part.wide = 100.;
            rows.insert(
                row.min(rows.len()),
                Row {
                    size: part.size,
                    cells: vec![part],
                },
            );
        }
    }
}

/// The part with `id` at `spot`
pub fn put(parts: &[Part], id: &str, spot: Spot) -> Vec<Part> {
    let mut r = rows(parts);
    let Some(part) = take(&mut r, id) else {
        return parts.to_vec();
    };
    if matches!(spot, Spot::Row(_)) && r.len() >= MAX_ROWS {
        return parts.to_vec();
    }
    insert(&mut r, part, spot);
    flat(r)
}

/// A new part under the others (beside the last ones when the rows are all
/// taken); `None` when there is no place left
pub fn add(
    parts: &[Part],
    kind: &str,
    path: Option<String>,
    width: f32,
) -> Option<(Vec<Part>, String)> {
    if parts.len() >= MAX_PARTS {
        return None;
    }
    let mut r = rows(parts);
    let part = make(kind, first_size(kind), path);
    let id = part.id.clone();
    // widgets pair up in the last row, as they do on a phone, where there is
    // room for two and they are about as high
    let pair = r.last().is_some_and(|row| {
        let p = &row.cells[0];
        is_widget(kind)
            && row.cells.len() == 1
            && is_widget(&p.kind)
            && !p.folded
            && first_size(&p.kind) == part.size
            && width >= 720.
    });
    let spot = if pair {
        Spot::Beside {
            row: r.len() - 1,
            cell: 1,
        }
    } else if r.len() < MAX_ROWS {
        // the channels in one line belong over everything
        Spot::Row(if kind == "chips" { 0 } else { r.len() })
    } else {
        let row = r.iter().rposition(|row| has_room(row, kind, width))?;
        Spot::Beside {
            row,
            cell: r[row].cells.len(),
        }
    };
    // its share comes from all the others alike
    if matches!(spot, Spot::Row(_)) {
        let total: f64 = r
            .iter()
            .filter(|x| x.fixed().is_none())
            .map(|x| x.size)
            .sum();
        if total > 0. {
            for row in r.iter_mut().filter(|x| x.fixed().is_none()) {
                row.size = row.size / total * (100. - part.size);
            }
        }
    }
    insert(&mut r, part, spot);
    Some((flat(r), id))
}

/// The part's row in two: a new part under it with half its height
pub fn split(parts: &[Part], id: &str, kind: &str, path: Option<String>) -> Vec<Part> {
    let mut r = rows(parts);
    let Some((row, _)) = at(&r, id) else {
        return parts.to_vec();
    };
    if parts.len() >= MAX_PARTS || r.len() >= MAX_ROWS {
        return parts.to_vec();
    }
    let half = r[row].size / 2.;
    r[row].size = half;
    for p in r[row].cells.iter_mut() {
        p.folded = false;
    }
    insert(
        &mut r,
        make(if kind == "here" { "members" } else { kind }, half, path),
        Spot::Row(row + 1),
    );
    flat(r)
}

/// The order and the rows, without the sizes
pub fn shape(parts: &[Part]) -> Vec<(&str, bool)> {
    parts.iter().map(|p| (p.id.as_str(), p.beside)).collect()
}

/// Without the part; "where I am" always stays
pub fn remove(parts: &[Part], id: &str) -> Vec<Part> {
    if parts.len() <= MIN_PARTS || parts.iter().any(|p| p.id == id && p.kind == "here") {
        return parts.to_vec();
    }
    let mut r = rows(parts);
    let Some((row, _)) = at(&r, id) else {
        return parts.to_vec();
    };
    let (alone, size) = (
        r[row].cells.len() == 1 && r[row].fixed().is_none(),
        r[row].size,
    );
    take(&mut r, id);
    // the height of a row that goes is given to the one before it
    if alone && !r.is_empty() {
        let heir = (0..row)
            .rev()
            .chain(row..r.len())
            .find(|i| r[*i].fixed().is_none());
        if let Some(i) = heir {
            r[i].size += size;
        }
    }
    flat(r)
}

/// A row folds as a whole
pub fn fold(parts: &[Part], id: &str) -> Vec<Part> {
    let mut r = rows(parts);
    if let Some((row, _)) = at(&r, id) {
        let on = !r[row].folded();
        for p in r[row].cells.iter_mut() {
            p.folded = on;
        }
    }
    flat(r)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    /// towards the start of the line (left in English, right in Arabic)
    Start,
    End,
}

/// One step with the keyboard. Up and down: out of a shared row into one of
/// its own, else past the next row. Start and end: past the neighbour, or
/// into the row above (start) or below (end) when it stands alone.
pub fn step(parts: &[Part], id: &str, dir: Dir, width: f32) -> Vec<Part> {
    let r = rows(parts);
    let Some((row, cell)) = at(&r, id) else {
        return parts.to_vec();
    };
    let n = r[row].cells.len();
    let kind = r[row].cells[cell].kind.clone();
    let alone = n == 1;
    let spot = match dir {
        Dir::Up if !alone => Spot::Row(row),
        Dir::Down if !alone => Spot::Row(row + 1),
        Dir::Up if row > 0 => Spot::Row(row - 1),
        Dir::Down if row + 1 < r.len() => Spot::Row(row + 1),
        Dir::Start if cell > 0 => Spot::Beside {
            row,
            cell: cell - 1,
        },
        Dir::End if cell + 1 < n => Spot::Beside {
            row,
            cell: cell + 1,
        },
        Dir::Start if alone && row > 0 && has_room(&r[row - 1], &kind, width) => Spot::Beside {
            row: row - 1,
            cell: r[row - 1].cells.len(),
        },
        // the row below is the one at `row` once this part is out
        Dir::End if alone && row + 1 < r.len() && has_room(&r[row + 1], &kind, width) => {
            Spot::Beside { row, cell: 0 }
        }
        _ => return parts.to_vec(),
    };
    put(parts, id, spot)
}

/// The line under row `index` moved by `dy` pixels in a box `height` high:
/// the nearest rows that can change on both sides give and take
pub fn resize_row(parts: &[Part], index: usize, dy: f32, height: f32) -> Vec<Part> {
    let mut r = rows(parts);
    if index + 1 >= r.len() {
        return parts.to_vec();
    }
    let a = (0..=index).rev().find(|i| r[*i].fixed().is_none());
    let b = (index + 1..r.len()).find(|i| r[*i].fixed().is_none());
    let (Some(a), Some(b)) = (a, b) else {
        return parts.to_vec();
    };
    let room = flexible(&r, height).max(1.);
    let total: f64 = r
        .iter()
        .filter(|x| x.fixed().is_none())
        .map(|x| x.size)
        .sum::<f64>()
        .max(f64::MIN_POSITIVE);
    let share = |px: f32| (px / room) as f64 * total;
    let both = r[a].size + r[b].size;
    let (la, lb) = (
        share(r[a].least()).min(both / 2.),
        share(r[b].least()).min(both / 2.),
    );
    let next = (r[a].size + share(dy)).clamp(la, both - lb);
    r[a].size = next;
    r[b].size = both - next;
    flat(r)
}

/// The line after part `cell` of row `row` moved by `dx` towards the end
pub fn resize_cell(parts: &[Part], row: usize, cell: usize, dx: f32, width: f32) -> Vec<Part> {
    let mut r = rows(parts);
    let Some(line) = r.get_mut(row) else {
        return parts.to_vec();
    };
    let n = line.cells.len();
    if cell + 1 >= n {
        return parts.to_vec();
    }
    let room = (width - GAP * (n - 1) as f32).max(1.);
    let total: f64 = line
        .cells
        .iter()
        .map(|p| p.wide)
        .sum::<f64>()
        .max(f64::MIN_POSITIVE);
    let share = |px: f32| (px / room) as f64 * total;
    let both = line.cells[cell].wide + line.cells[cell + 1].wide;
    let least = |p: &Part| share(least_width(&p.kind)).min(both / 2.);
    let (la, lb) = (least(&line.cells[cell]), least(&line.cells[cell + 1]));
    let next = (line.cells[cell].wide + share(dx)).clamp(la, both - lb);
    line.cells[cell].wide = next;
    line.cells[cell + 1].wide = both - next;
    flat(r)
}

/// The keyboard's resize of a part: its lower line (the upper one for the
/// last row), its end line (the start one for the last of a row)
pub fn grow(parts: &[Part], id: &str, dx: f32, dy: f32, width: f32, height: f32) -> Vec<Part> {
    let r = rows(parts);
    let Some((row, cell)) = at(&r, id) else {
        return parts.to_vec();
    };
    let mut next = parts.to_vec();
    if dy != 0. {
        next = if row + 1 < r.len() {
            resize_row(&next, row, dy, height)
        } else if row > 0 {
            resize_row(&next, row - 1, -dy, height)
        } else {
            next
        };
    }
    if dx != 0. {
        let n = r[row].cells.len();
        next = if cell + 1 < n {
            resize_cell(&next, row, cell, dx, width)
        } else if cell > 0 {
            resize_cell(&next, row, cell - 1, -dx, width)
        } else {
            next
        };
    }
    next
}

/// The height the rows that can change share
fn flexible(rows: &[Row], height: f32) -> f32 {
    let fixed: f32 = rows.iter().filter_map(Row::fixed).sum();
    height - fixed - GAP * rows.len().saturating_sub(1) as f32
}

/// `room` handed out by weight, nobody under their least (when all the
/// leasts together do not fit, they shrink alike)
fn share_out(room: f32, wants: &[(f64, f32)]) -> Vec<f32> {
    let least: f32 = wants.iter().map(|w| w.1).sum();
    if least >= room {
        let k = if least > 0. { room.max(0.) / least } else { 0. };
        return wants.iter().map(|w| w.1 * k).collect();
    }
    let mut held = vec![false; wants.len()];
    loop {
        let left = room
            - wants
                .iter()
                .zip(&held)
                .filter(|(_, h)| **h)
                .map(|(w, _)| w.1)
                .sum::<f32>();
        let total: f64 = wants
            .iter()
            .zip(&held)
            .filter(|(_, h)| !**h)
            .map(|(w, _)| w.0)
            .sum::<f64>()
            .max(f64::MIN_POSITIVE);
        let size = |w: &(f64, f32)| (w.0 / total) as f32 * left;
        let short: Vec<usize> = (0..wants.len())
            .filter(|i| !held[*i] && size(&wants[*i]) < wants[*i].1)
            .collect();
        if short.is_empty() {
            return wants
                .iter()
                .zip(&held)
                .map(|(w, h)| if *h { w.1 } else { size(w) })
                .collect();
        }
        for i in short {
            held[i] = true;
        }
    }
}

/// Everything's place in a box of `w` by `h`
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub parts: Vec<(String, Rect)>,
    /// the line under row n
    pub rows: Vec<(usize, Rect)>,
    /// the line after part c of row r
    pub cells: Vec<(usize, usize, Rect)>,
}

impl Places {
    pub fn of(&self, id: &str) -> Option<Rect> {
        self.parts.iter().find(|(i, _)| i == id).map(|(_, r)| *r)
    }
}

pub fn places(parts: &[Part], w: f32, h: f32, rtl: bool) -> Places {
    let r = rows(parts);
    let mut out = Places::default();
    let wants: Vec<(f64, f32)> = r
        .iter()
        .filter(|x| x.fixed().is_none())
        .map(|x| (x.size.max(0.), x.least()))
        .collect();
    let mut heights = share_out(flexible(&r, h), &wants).into_iter();
    let turn = |x: f32, width: f32| if rtl { w - x - width } else { x };
    let mut y = 0.;
    let count = r.len();
    for (ri, row) in r.iter().enumerate() {
        let height = row.fixed().unwrap_or_else(|| heights.next().unwrap_or(0.));
        let n = row.cells.len();
        let wants: Vec<(f64, f32)> = row
            .cells
            .iter()
            .map(|p| (p.wide.max(0.), least_width(&p.kind)))
            .collect();
        let widths = share_out(w - GAP * (n - 1) as f32, &wants);
        let mut x = 0.;
        for (ci, (p, width)) in row.cells.iter().zip(widths).enumerate() {
            out.parts.push((
                p.id.clone(),
                Rect {
                    x: turn(x, width),
                    y,
                    w: width,
                    h: height,
                },
            ));
            x += width;
            if ci + 1 < n {
                out.cells.push((
                    ri,
                    ci,
                    Rect {
                        x: turn(x, GAP),
                        y,
                        w: GAP,
                        h: height,
                    },
                ));
                x += GAP;
            }
        }
        y += height;
        if ri + 1 < count {
            out.rows.push((
                ri,
                Rect {
                    x: 0.,
                    y,
                    w,
                    h: GAP,
                },
            ));
            y += GAP;
        }
    }
    out
}

/// Where the carried part would go with the pointer at `x`, `y`: near the
/// upper or lower edge of a row, a row of its own there; in its middle,
/// beside what stands in it. `None`: over its own place, nothing changes.
pub fn spot_at(
    parts: &[Part],
    id: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rtl: bool,
) -> Option<Spot> {
    let all = rows(parts);
    let now = places(parts, w, h, rtl);
    if now.of(id)?.has(x, y) {
        return None;
    }
    let kind = parts.iter().find(|p| p.id == id)?.kind.clone();
    // the rows without the carried part, each with its box as drawn now
    let mut rest: Vec<(Row, Rect)> = vec![];
    for row in &all {
        let r = row.cells.first().and_then(|p| now.of(&p.id))?;
        let cells: Vec<Part> = row.cells.iter().filter(|p| p.id != id).cloned().collect();
        if !cells.is_empty() {
            rest.push((
                Row {
                    size: row.size,
                    cells,
                },
                r,
            ));
        }
    }
    let under = rest.iter().position(|(_, r)| y < r.y + r.h + GAP / 2.);
    let Some(i) = under else {
        return Some(Spot::Row(rest.len()));
    };
    let (row, r) = &rest[i];
    let edge = (r.h * 0.3).min(90.);
    let room = has_room(row, &kind, w);
    let from_top = y - r.y;
    if !room {
        return Some(Spot::Row(if from_top < r.h / 2. { i } else { i + 1 }));
    }
    if from_top < edge {
        return Some(Spot::Row(i));
    }
    if from_top > r.h - edge {
        return Some(Spot::Row(i + 1));
    }
    let cell = row
        .cells
        .iter()
        .filter_map(|p| now.of(&p.id))
        .filter(|c| {
            let middle = c.x + c.w / 2.;
            if rtl { x < middle } else { x > middle }
        })
        .count();
    Some(Spot::Beside { row: i, cell })
}

/// The rules of a saved list about rows: the first part starts one, no row
/// over [`MAX_CELLS`], no more than [`MAX_ROWS`], widths and heights sound
pub fn tidy(parts: Vec<Part>) -> Vec<Part> {
    let mut parts = parts;
    let (mut cells, mut count) = (0, 0);
    for p in parts.iter_mut() {
        if !p.wide.is_finite() || p.wide <= 0. {
            p.wide = 100.;
        }
        if !p.size.is_finite() || p.size <= 0. {
            p.size = 1.;
        }
        if count == 0 || !p.beside || cells >= MAX_CELLS {
            p.beside = false;
            (cells, count) = (0, count + 1);
        }
        cells += 1;
    }
    let mut r = rows(&parts);
    while r.len() > MAX_ROWS {
        let Some(i) = r
            .iter()
            .rposition(|row| row.cells.iter().all(|p| p.kind != "here"))
        else {
            break;
        };
        r.remove(i);
    }
    for _ in 0..2 {
        let total: f64 = r.iter().map(|x| x.size).sum::<f64>().max(f64::MIN_POSITIVE);
        for row in r.iter_mut() {
            row.size = (row.size / total * 100.).max(MIN_SHARE);
        }
    }
    let total: f64 = r.iter().map(|x| x.size).sum::<f64>().max(f64::MIN_POSITIVE);
    for row in r.iter_mut() {
        row.size = row.size / total * 100.;
    }
    flat(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(kinds: &[&str]) -> Vec<Part> {
        kinds.iter().map(|k| make(k, 25., None)).collect()
    }

    /// "here,clock|members": rows by |, parts by ,
    fn drawn(p: &[Part]) -> String {
        rows(p)
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| c.kind.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn a_part_goes_beside_and_back_to_its_own_row() {
        let p = parts(&["here", "clock", "members"]);
        let r = put(&p, &p[1].id, Spot::Beside { row: 1, cell: 0 });
        assert_eq!(drawn(&r), "here|clock,members");
        assert_eq!((r[1].wide, r[2].wide), (50., 50.));
        let r = put(&r, &p[1].id, Spot::Row(0));
        assert_eq!(drawn(&r), "clock|here|members");
        assert!(r.iter().all(|x| !x.beside && x.wide == 100.));
        assert_eq!(put(&p, "nope", Spot::Row(0)), p);
    }

    #[test]
    fn keyboard_steps() {
        let p = parts(&["here", "clock", "members"]);
        let id = p[1].id.clone();
        assert_eq!(drawn(&step(&p, &id, Dir::Up, 1000.)), "clock|here|members");
        assert_eq!(
            drawn(&step(&p, &id, Dir::Down, 1000.)),
            "here|members|clock"
        );
        let r = step(&p, &id, Dir::Start, 1000.);
        assert_eq!(drawn(&r), "here,clock|members");
        assert_eq!(
            drawn(&step(&r, &id, Dir::Start, 1000.)),
            "clock,here|members"
        );
        assert_eq!(
            drawn(&step(&r, &id, Dir::Down, 1000.)),
            "here|clock|members"
        );
        assert_eq!(drawn(&step(&p, &id, Dir::End, 1000.)), "here|clock,members");
        // no room beside in a narrow window; nothing over the first row
        assert_eq!(step(&p, &id, Dir::Start, 300.), p);
        assert_eq!(step(&p, &p[0].id, Dir::Up, 1000.), p);
    }

    #[test]
    fn add_and_remove() {
        let mut p = parts(&["here"]);
        let (r, id) = add(&p, "clock", None, 1000.).unwrap();
        assert_eq!(drawn(&r), "here|clock");
        assert!(r[1].size < r[0].size);
        p = remove(&r, &id);
        assert_eq!(drawn(&p), "here");
        // where I am never goes
        assert_eq!(remove(&r, &r[0].id), r);
        assert_eq!(
            drawn(&add(&r, "chips", None, 1000.).unwrap().0),
            "chips|here|clock"
        );
        // widgets about as high pair up where there is room for two
        assert_eq!(
            drawn(&add(&r, "shortcuts", None, 1000.).unwrap().0),
            "here|clock,shortcuts"
        );
        assert_eq!(
            drawn(&add(&r, "shortcuts", None, 500.).unwrap().0),
            "here|clock|shortcuts"
        );
        assert_eq!(
            drawn(&add(&r, "chats", None, 1000.).unwrap().0),
            "here|clock|chats"
        );
        // rows first, then beside, then full
        let mut p = parts(&["here"]);
        while let Some((next, _)) = add(&p, "clock", None, 1000.) {
            p = next;
        }
        assert_eq!(p.len(), MAX_PARTS);
        assert!(rows(&p).len() <= MAX_ROWS);
    }

    #[test]
    fn lines_keep_both_sides() {
        let p = parts(&["here", "members", "call"]);
        let r = resize_row(&p, 0, 5000., 1016.);
        let pl = places(&r, 800., 1016., false);
        assert!(pl.parts.iter().all(|(_, b)| b.h >= 119.), "{pl:?}");
        let sum = |x: &[Part]| x.iter().map(|p| p.size).sum::<f64>();
        assert!((sum(&r) - sum(&p)).abs() < 1e-6);
        // the last row has no line under it
        assert_eq!(resize_row(&p, 2, 10., 1000.), p);
        // 100 px are 100 px
        let before = places(&p, 800., 1016., false).of(&p[0].id).unwrap().h;
        let after = places(&resize_row(&p, 0, 100., 1016.), 800., 1016., false)
            .of(&p[0].id)
            .unwrap()
            .h;
        assert!((after - before - 100.).abs() < 0.01);
    }

    #[test]
    fn a_line_beside_a_folded_row_moves_the_next_one() {
        let mut p = parts(&["here", "members", "call"]);
        p[1].folded = true;
        let r = resize_row(&p, 0, 100., 1000.);
        assert!(r[0].size > p[0].size && r[2].size < p[2].size);
        assert_eq!(r[1].size, p[1].size);
    }

    #[test]
    fn widths_resize_and_mirror() {
        let p = parts(&["here", "clock"]);
        let p = put(&p, &p[1].id, Spot::Beside { row: 0, cell: 1 });
        let r = resize_cell(&p, 0, 0, 100., 1008.);
        let pl = places(&r, 1008., 500., false);
        assert!((pl.of(&p[0].id).unwrap().w - 600.).abs() < 0.01);
        let rl = places(&r, 1008., 500., true);
        // Arabic: the first part starts on the right
        assert!((rl.of(&p[0].id).unwrap().x - 408.).abs() < 0.01);
        assert_eq!(rl.of(&p[1].id).unwrap().x, 0.);
        let r = resize_cell(&p, 0, 0, 9000., 1008.);
        assert!(
            (places(&r, 1008., 500., false).of(&p[1].id).unwrap().w - least_width("clock")).abs()
                < 0.01
        );
    }

    #[test]
    fn places_fill_the_box_even_when_small() {
        let p = parts(&["chips", "here", "clock", "members", "events"]);
        for h in [1800., 950., 420., 90.] {
            let pl = places(&p, 700., h, false);
            let last = pl.parts.last().unwrap().1;
            assert!(pl.parts.iter().all(|(_, r)| r.h >= 0. && r.w == 700.));
            if h > 400. {
                assert!((last.y + last.h - h).abs() < 0.5, "{h}: {last:?}");
            }
        }
        assert_eq!(places(&p, 700., 900., false).of(&p[0].id).unwrap().h, CHIPS);
    }

    #[test]
    fn the_pointer_finds_the_spot() {
        let p = parts(&["here", "members", "clock"]);
        let id = p[2].id.clone();
        let pl = places(&p, 1000., 1000., false);
        let here = pl.of(&p[0].id).unwrap();
        let at = |x: f32, y: f32, rtl: bool| spot_at(&p, &id, x, y, 1000., 1000., rtl);
        assert_eq!(at(500., here.y + 5., false), Some(Spot::Row(0)));
        assert_eq!(at(500., here.y + here.h - 5., false), Some(Spot::Row(1)));
        assert_eq!(
            at(100., here.y + here.h / 2., false),
            Some(Spot::Beside { row: 0, cell: 0 })
        );
        assert_eq!(
            at(900., here.y + here.h / 2., false),
            Some(Spot::Beside { row: 0, cell: 1 })
        );
        assert_eq!(
            at(900., here.y + here.h / 2., true),
            Some(Spot::Beside { row: 0, cell: 0 })
        );
        // over itself: nothing; below everything: the end
        assert_eq!(at(500., 990., false), None);
        assert_eq!(at(500., 1200., false), Some(Spot::Row(2)));
        // a narrow window has no beside
        assert_eq!(
            spot_at(&p, &id, 100., here.y + here.h * 0.4, 300., 1000., false),
            Some(Spot::Row(0))
        );
    }

    #[test]
    fn a_row_folds_whole() {
        let p = parts(&["here", "clock"]);
        let p = put(&p, &p[1].id, Spot::Beside { row: 0, cell: 1 });
        let f = fold(&p, &p[1].id);
        assert!(f.iter().all(|x| x.folded));
        assert!(fold(&f, &p[0].id).iter().all(|x| !x.folded));
    }

    #[test]
    fn a_broken_list_is_tidied() {
        let mut p = parts(&["clock", "here", "friends", "events", "voice", "chats"]);
        for x in p.iter_mut() {
            x.beside = true;
        }
        p[2].wide = f64::NAN;
        p[3].size = -4.;
        let t = tidy(p);
        assert!(!t[0].beside);
        assert!(rows(&t).iter().all(|r| r.cells.len() <= MAX_CELLS));
        assert!((rows(&t).iter().map(|r| r.size).sum::<f64>() - 100.).abs() < 1e-6);
        assert!(t.iter().all(|x| x.wide.is_finite() && x.wide > 0.));
    }
}

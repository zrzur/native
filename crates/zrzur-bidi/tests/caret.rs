//! Carets, visual movement, hit-testing and selection.

// One atom is a one-element slice of ranges on purpose.
#![allow(clippy::single_range_in_vec_init)]

use std::ops::Range;

use zrzur_bidi::{
    Affinity, BaseDirection, Caret, Direction, LayoutOptions, Line, Movement, ParagraphLayout,
    PositionedCluster, layout_paragraph, next_boundary, prev_boundary,
};

fn chars(s: &str, _: Range<usize>) -> f32 {
    s.chars().count() as f32
}

fn lay(text: &str, base: BaseDirection, max_width: f32) -> ParagraphLayout {
    layout_paragraph(
        text,
        &LayoutOptions {
            base,
            max_width,
            atoms: &[],
        },
        chars,
    )
}

fn positions(text: &str, line: &Line) -> Vec<PositionedCluster> {
    line.cluster_positions(text, chars)
}

const MIXED: &[&str] = &[
    "abc عربي",
    "مرحبا hello",
    "Hello مرحبا world",
    "عندي 25 كتاب و ٣ أقلام",
    "قال (مرحبا (hello) يا) انتهى",
    "تمام، رح نلعب Valorant بعدين Minecraft 🎮",
    "مرحبا  ",
    "x",
];

#[test]
fn positions_tile_the_line() {
    for text in MIXED {
        let line = &lay(text, BaseDirection::default(), f32::INFINITY).lines[0];
        let pos = positions(text, line);
        assert_eq!(pos.len(), line.clusters.len());
        for pair in pos.windows(2) {
            assert!((pair[0].right - pair[1].left).abs() < 1e-3, "{text}");
        }
        for p in &pos {
            assert!((p.right - p.left - 1.0).abs() < 1e-3, "{text}: {p:?}");
        }
        let start = if line.direction.is_rtl() {
            -line.trailing_whitespace_width
        } else {
            0.0
        };
        assert!((pos[0].left - start).abs() < 1e-3);
    }
}

#[test]
fn moving_right_then_left_visits_every_stop_once() {
    for text in MIXED {
        for base in [
            BaseDirection::Fixed(Direction::Ltr),
            BaseDirection::Fixed(Direction::Rtl),
        ] {
            let line = &lay(text, base, f32::INFINITY).lines[0];
            let pos = positions(text, line);
            let n = line.clusters.len();
            let mut caret = line.hit_test(f32::NEG_INFINITY, &pos);
            assert_eq!(line.caret_visual_index(caret), 0, "{text}");
            for k in 1..=n {
                caret = line
                    .move_right(caret)
                    .unwrap_or_else(|| panic!("{text}: stuck at {k}"));
                assert_eq!(line.caret_visual_index(caret), k, "{text}");
                assert!((line.caret_x(caret, &pos) - pos[k - 1].right).abs() < 1e-3);
            }
            assert_eq!(line.move_right(caret), None);
            for k in (0..n).rev() {
                caret = line.move_left(caret).unwrap();
                assert_eq!(line.caret_visual_index(caret), k, "{text}");
            }
            assert_eq!(line.move_left(caret), None);
        }
    }
}

#[test]
fn caret_after_typing_sits_after_the_last_letter() {
    // RTL line "مرحبا hello": visual "hello" (0..5) then the Arabic (5..11).
    let text = "مرحبا hello";
    let line = &lay(text, BaseDirection::default(), f32::INFINITY).lines[0];
    let pos = positions(text, line);
    // Logical start: the right edge.
    assert_eq!(line.caret_x(Caret::downstream(0), &pos), 11.0);
    // After typing "hello": right after the "o".
    assert_eq!(line.caret_x(Caret::upstream(text.len()), &pos), 5.0);
    // After the Arabic word and space (offset of "h"): two places.
    let h = text.find('h').unwrap();
    assert_eq!(line.caret_x(Caret::upstream(h), &pos), 5.0); // after the space
    assert_eq!(line.caret_x(Caret::downstream(h), &pos), 0.0); // before the "h"
}

#[test]
fn caret_in_an_ltr_line_with_arabic() {
    let text = "abc عربي";
    let line = &lay(text, BaseDirection::default(), f32::INFINITY).lines[0];
    let pos = positions(text, line);
    let arabic = text.find('ع').unwrap();
    // Typed the Arabic word: caret at its visual left end, after the space.
    assert_eq!(line.caret_x(Caret::upstream(text.len()), &pos), 4.0);
    // Before the Arabic word, sticking to it: its right end.
    assert_eq!(line.caret_x(Caret::downstream(arabic), &pos), 8.0);
    // Before it, sticking to the space: after the space.
    assert_eq!(line.caret_x(Caret::upstream(arabic), &pos), 4.0);
}

#[test]
fn hit_test_round_trips_every_boundary() {
    for text in MIXED {
        let line = &lay(text, BaseDirection::default(), f32::INFINITY).lines[0];
        let pos = positions(text, line);
        for (v, p) in pos.iter().enumerate() {
            let left = line.hit_test(p.left + 0.1, &pos);
            assert_eq!(line.caret_visual_index(left), v, "{text}");
            let right = line.hit_test(p.right - 0.1, &pos);
            assert_eq!(line.caret_visual_index(right), v + 1, "{text}");
        }
        let end = line.hit_test(1e9, &pos);
        assert_eq!(line.caret_visual_index(end), pos.len());
    }
}

#[test]
fn hit_test_on_arabic_picks_logical_offsets() {
    let text = "مرحبا";
    let line = &lay(text, BaseDirection::default(), f32::INFINITY).lines[0];
    let pos = positions(text, line);
    // Click on the right half of the rightmost letter: logical start.
    assert_eq!(line.hit_test(4.9, &pos), Caret::downstream(0));
    // Click on the left half of the leftmost letter: logical end.
    assert_eq!(line.hit_test(0.1, &pos), Caret::upstream(text.len()));
    // Between the first and second letter (x = 4).
    let second = 'م'.len_utf8();
    assert_eq!(line.caret_visual_index(line.hit_test(3.6, &pos)), 4);
    assert_eq!(line.hit_test(3.6, &pos).offset, second);
}

#[test]
fn selection_across_directions_gives_several_spans() {
    let text = "مرحبا hello";
    let line = &lay(text, BaseDirection::default(), f32::INFINITY).lines[0];
    let pos = positions(text, line);
    // Logical: the last two Arabic letters, the space, and "he".
    let start = "مرح".len();
    let end = text.find('h').unwrap() + 2;
    let spans = line.selection_spans(start..end, &pos);
    // "he" at 0..2, the Arabic part at the left of the Arabic word (5..8).
    assert_eq!(spans, vec![0.0..2.0, 5.0..8.0]);
    // A plain one-direction selection is one span.
    assert_eq!(line.selection_spans(0..text.len(), &pos), vec![0.0..11.0]);
}

#[test]
fn soft_wrap_offset_belongs_to_both_lines_by_affinity() {
    let text = "مرحبا hello world";
    let layout = lay(text, BaseDirection::default(), 6.0);
    assert_eq!(layout.lines.len(), 3);
    let wrap = layout.lines[1].range.start;
    assert_eq!(layout.lines[0].range.end, wrap);
    assert_eq!(layout.line_index(Caret::upstream(wrap)), 0);
    assert_eq!(layout.line_index(Caret::downstream(wrap)), 1);
    assert_eq!(layout.line_index(Caret::downstream(0)), 0);
    assert_eq!(layout.line_index(Caret::upstream(text.len())), 2);
}

#[test]
fn moving_across_lines() {
    let text = "مرحبا\nhello";
    let layout = lay(text, BaseDirection::default(), f32::INFINITY);
    // At the logical start of the RTL line (its right edge), Right goes back
    // (nowhere: first line), Left walks the line.
    let start = Caret::downstream(0);
    assert_eq!(layout.move_visually(start, Movement::Right), start);
    // Logical end of the RTL line is its left edge: Left moves to line 2.
    let end = Caret::upstream("مرحبا".len());
    assert_eq!(
        layout.move_visually(end, Movement::Left),
        Caret::downstream("مرحبا\n".len())
    );
    // From the start of "hello", Left goes to the end of the Arabic line.
    let hello = Caret::downstream("مرحبا\n".len());
    assert_eq!(
        layout.move_visually(hello, Movement::Left),
        Caret::upstream("مرحبا".len())
    );
    // Walking Left through the whole Arabic line reaches its end.
    let mut c = start;
    for _ in 0..5 {
        c = layout.move_visually(c, Movement::Left);
    }
    assert_eq!(c, end);
}

#[test]
fn home_and_end_are_logical() {
    let text = "hello مرحبا";
    let layout = lay(text, BaseDirection::default(), f32::INFINITY);
    let c = Caret::downstream(3);
    assert_eq!(layout.line_start(c), Caret::downstream(0));
    assert_eq!(layout.line_end(c), Caret::upstream(text.len()));
}

#[test]
fn empty_line_caret() {
    let layout = lay(
        "",
        BaseDirection::Auto {
            fallback: Direction::Rtl,
        },
        10.0,
    );
    let line = &layout.lines[0];
    let pos = positions("", line);
    let c = line.hit_test(3.0, &pos);
    assert_eq!(c, Caret::downstream(0));
    assert_eq!(line.caret_x(c, &pos), 0.0);
    assert_eq!(line.move_left(c), None);
    assert_eq!(line.aligned_x(10.0), 10.0);
}

#[test]
fn atom_is_one_caret_stop() {
    let text = "hi @Ahmad ok";
    let atoms = [3..9];
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms: &atoms,
            ..Default::default()
        },
        chars,
    );
    let line = &layout.lines[0];
    let after_space = Caret::upstream(3);
    let next = line.move_right(after_space).unwrap();
    assert_eq!(next, Caret::upstream(9));
    let pos = positions(text, line);
    let atom = pos.iter().find(|p| p.range == (3..9)).unwrap();
    assert_eq!((atom.left, atom.right), (3.0, 9.0));
}

#[test]
fn logical_boundaries_respect_clusters_and_atoms() {
    let family = "👨\u{200D}👩\u{200D}👧";
    let text = format!("a{family}b");
    assert_eq!(next_boundary(&text, &[], 1), 1 + family.len());
    assert_eq!(prev_boundary(&text, &[], 1 + family.len()), 1);

    let text = "مَرْحَبًا";
    let after_first = next_boundary(text, &[], 0);
    assert_eq!(&text[..after_first], "مَ");
    assert_eq!(prev_boundary(text, &[], after_first), 0);

    let text = "a\r\nb";
    assert_eq!(next_boundary(text, &[], 1), 3);
    assert_eq!(prev_boundary(text, &[], 3), 1);

    let text = "hi @Ahmad ok";
    let atoms = [3..9];
    assert_eq!(next_boundary(text, &atoms, 3), 9);
    assert_eq!(next_boundary(text, &atoms, 5), 9);
    assert_eq!(prev_boundary(text, &atoms, 9), 3);
    assert_eq!(prev_boundary(text, &atoms, 10), 9);
    assert_eq!(next_boundary(text, &atoms, text.len()), text.len());
    assert_eq!(prev_boundary(text, &atoms, 0), 0);
}

#[test]
fn affinity_default_is_downstream() {
    assert_eq!(Affinity::default(), Affinity::Downstream);
}

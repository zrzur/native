//! Line breaking and visual reordering.

// One atom is a one-element slice of ranges on purpose.
#![allow(clippy::single_range_in_vec_init)]

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;
use zrzur_bidi::{
    BaseDirection, Direction, LayoutOptions, Line, ParagraphLayout, layout_paragraph,
};

use Direction::{Ltr, Rtl};

/// One unit per character; bidi controls are zero width.
fn chars(s: &str, _: Range<usize>) -> f32 {
    s.chars()
        .filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{2066}'..='\u{2069}'))
        .count() as f32
}

/// One unit per grapheme cluster.
fn graphemes(s: &str, _: Range<usize>) -> f32 {
    s.graphemes(true).count() as f32
}

fn auto() -> BaseDirection {
    BaseDirection::Auto { fallback: Ltr }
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

/// Runs in visual order as (text, is_rtl), trailing whitespace left out.
fn runs<'a>(text: &'a str, line: &Line) -> Vec<(&'a str, bool)> {
    line.runs
        .iter()
        .filter(|r| !r.is_trailing_whitespace)
        .map(|r| (&text[r.range.clone()], r.is_rtl))
        .collect()
}

fn line_texts<'a>(text: &'a str, layout: &ParagraphLayout) -> Vec<&'a str> {
    layout
        .lines
        .iter()
        .map(|l| &text[l.range.clone()])
        .collect()
}

/// Structural checks that hold for every layout.
fn check_invariants(text: &str, layout: &ParagraphLayout) {
    assert!(!layout.lines.is_empty());
    for line in &layout.lines {
        // Runs tile the line: every byte once, positions left to right.
        let mut covered: Vec<Range<usize>> = line.runs.iter().map(|r| r.range.clone()).collect();
        covered.sort_by_key(|r| r.start);
        let mut at = line.range.start;
        for r in &covered {
            assert_eq!(
                r.start,
                at,
                "runs leave a gap in {:?}",
                &text[line.range.clone()]
            );
            at = r.end;
        }
        assert_eq!(at, line.range.end);
        for pair in line.runs.windows(2) {
            assert!((pair[0].right() - pair[1].x).abs() < 1e-3);
        }
        // Content starts at x = 0 and spans `width`.
        let content: Vec<_> = line
            .runs
            .iter()
            .filter(|r| !r.is_trailing_whitespace)
            .collect();
        if let (Some(first), Some(last)) = (content.first(), content.last()) {
            assert!(first.x.abs() < 1e-3, "content starts at {}", first.x);
            assert!((last.right() - line.width).abs() < 1e-3);
        }
        // Clusters: every one once, grouped by run, in visual order.
        let mut logical: Vec<usize> = line.clusters.iter().map(|c| c.logical_index).collect();
        logical.sort();
        assert_eq!(logical, (0..line.clusters.len()).collect::<Vec<_>>());
        for c in &line.clusters {
            let run = &line.runs[c.run];
            assert!(run.range.start <= c.range.start && c.range.end <= run.range.end);
            assert_eq!(run.is_rtl, c.is_rtl);
        }
    }
}

#[test]
fn rtl_paragraph_with_a_latin_word() {
    let text = "مرحبا Quran";
    let layout = lay(text, auto(), f32::INFINITY);
    check_invariants(text, &layout);
    let line = &layout.lines[0];
    assert_eq!(line.direction, Rtl);
    assert_eq!(runs(text, line), vec![("Quran", false), ("مرحبا ", true)]);
    assert_eq!(line.runs[0].level, 2);
    assert_eq!(line.width, 11.0);
}

#[test]
fn ltr_paragraph_with_an_arabic_word() {
    let text = "Hello مرحبا world";
    let layout = lay(text, auto(), f32::INFINITY);
    check_invariants(text, &layout);
    let line = &layout.lines[0];
    assert_eq!(line.direction, Ltr);
    assert_eq!(
        runs(text, line),
        vec![("Hello ", false), ("مرحبا", true), (" world", false)]
    );
    assert_eq!(line.runs[1].x, 6.0);
}

#[test]
fn fixed_direction_overrides_the_content() {
    let text = "Hello مرحبا";
    let layout = lay(text, BaseDirection::Fixed(Rtl), f32::INFINITY);
    let line = &layout.lines[0];
    assert_eq!(line.direction, Rtl);
    // Base RTL: the Arabic word is the logical end, so the visual left; the
    // space between L and R takes the embedding direction.
    assert_eq!(runs(text, line), vec![(" مرحبا", true), ("Hello", false)]);
}

#[test]
fn european_numbers_in_arabic_read_left_to_right() {
    let text = "عندي 25 كتاب";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(
        runs(text, line),
        vec![(" كتاب", true), ("25", false), ("عندي ", true)]
    );
    assert_eq!(line.runs[1].level, 2);
}

#[test]
fn arabic_indic_numbers_in_arabic() {
    let text = "عندي ٢٥ كتاب";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(
        runs(text, line),
        vec![(" كتاب", true), ("٢٥", false), ("عندي ", true)]
    );
}

#[test]
fn version_number_and_latin_in_arabic() {
    let text = "شو رأيكم بالتحديث الجديد 26.5؟ الـ E2EE شغال تمام";
    let layout = lay(text, auto(), f32::INFINITY);
    check_invariants(text, &layout);
    let line = &layout.lines[0];
    assert_eq!(
        runs(text, line),
        vec![
            (" شغال تمام", true),
            ("E2EE", false),
            ("؟ الـ ", true),
            ("26.5", false),
            ("شو رأيكم بالتحديث الجديد ", true),
        ]
    );
}

#[test]
fn numbers_in_latin_inside_arabic_stay_with_the_latin() {
    let text = "رقم الغرفة 4471 والباسورد zrzur2026";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(
        runs(text, line),
        vec![
            ("zrzur2026", false),
            (" والباسورد ", true),
            ("4471", false),
            ("رقم الغرفة ", true),
        ]
    );
}

#[test]
fn arabic_in_parentheses_inside_english() {
    // N0: the brackets take the embedding direction (LTR) from the context.
    let text = "He said (مرحبا) ok";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(
        runs(text, line),
        vec![("He said (", false), ("مرحبا", true), (") ok", false)]
    );
}

#[test]
fn nested_parentheses_in_arabic() {
    let text = "قال (مرحبا (hello) يا) انتهى";
    let layout = lay(text, auto(), f32::INFINITY);
    check_invariants(text, &layout);
    let line = &layout.lines[0];
    // Every bracket sits in a right-to-left run (the shaper mirrors it),
    // only "hello" is left to right.
    assert_eq!(
        runs(text, line),
        vec![
            (") يا) انتهى", true),
            ("hello", false),
            ("قال (مرحبا (", true)
        ]
    );
}

#[test]
fn latin_in_parentheses_in_an_rtl_paragraph_is_one_run() {
    let text = "abc (def) ghi";
    let line = &lay(text, BaseDirection::Fixed(Rtl), f32::INFINITY).lines[0];
    assert_eq!(runs(text, line), vec![("abc (def) ghi", false)]);
    assert_eq!(line.runs[0].level, 2);
}

#[test]
fn brackets_around_latin_in_arabic_follow_the_arabic_context() {
    // N0 c: the pair encloses L, but the context before it is R (the
    // embedding direction), so the brackets are R and the shaper mirrors
    // them: on screen "هنا (Push to Talk) اكتب".
    let text = "اكتب (Push to Talk) هنا";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(
        runs(text, line),
        vec![(") هنا", true), ("Push to Talk", false), ("اكتب (", true)]
    );
}

/// The paragraph that broke in the GPUI spike (2026-12-14): wrapped, the
/// Latin words must sit at the left end of their RTL lines.
const SPIKE: &str = "النص الطويل لازم يلتف بشكل صحيح على عدة أسطر بدون ما يتقطع الحرف العربي أو تنقلب الكلمات الإنجليزية مثل Screen Share أو Push to Talk في نص الجملة.";

#[test]
fn spike_paragraph_screen_ends_the_first_line_on_the_left() {
    let upto_screen = SPIKE[..SPIKE.find("Screen").unwrap() + "Screen".len()]
        .chars()
        .count();
    let layout = lay(SPIKE, auto(), upto_screen as f32);
    check_invariants(SPIKE, &layout);
    let first = &layout.lines[0];
    assert_eq!(first.direction, Rtl);
    assert!(SPIKE[first.range.clone()].ends_with("Screen "));
    let r = runs(SPIKE, first);
    // "Screen" is the visual left end, the start of the sentence the right.
    assert_eq!(r[0], ("Screen", false));
    assert_eq!(
        first
            .runs
            .iter()
            .find(|r| !r.is_trailing_whitespace)
            .unwrap()
            .x,
        0.0
    );
    assert!(r.last().unwrap().0.starts_with("النص"));
    assert_eq!(r.len(), 2);
    // The trailing space hangs to the left of the content.
    let space = &first.runs[0];
    assert!(space.is_trailing_whitespace);
    assert_eq!(space.x, -1.0);
    assert_eq!(first.width, upto_screen as f32);

    let second = &layout.lines[1];
    assert_eq!(second.direction, Rtl);
    let r = runs(SPIKE, second);
    assert_eq!(r.last().unwrap(), &("Share", false));
    assert!(r.iter().any(|&(t, rtl)| t == "Push to Talk" && !rtl));
}

#[test]
fn spike_paragraph_push_to_talk_split_across_lines() {
    let upto_push = SPIKE[..SPIKE.find("Push").unwrap() + "Push".len()]
        .chars()
        .count();
    let layout = lay(SPIKE, auto(), upto_push as f32);
    check_invariants(SPIKE, &layout);
    let first = &layout.lines[0];
    assert!(SPIKE[first.range.clone()].ends_with("Push "));
    let r = runs(SPIKE, first);
    assert_eq!(r[0], ("Push", false));
    let second = &layout.lines[1];
    let r = runs(SPIKE, second);
    // The next line starts logically with "to Talk": its right end.
    assert_eq!(r.last().unwrap(), &("to Talk", false));
    assert_eq!(r[0].0, " في نص الجملة.");
    assert!(r[0].1);
}

#[test]
fn spike_paragraph_every_width() {
    let total = SPIKE.chars().count();
    for width in 8..=total + 2 {
        let layout = lay(SPIKE, auto(), width as f32);
        check_invariants(SPIKE, &layout);
        // Lines tile the text and fit.
        let joined: String = line_texts(SPIKE, &layout).concat();
        assert_eq!(joined, SPIKE);
        for line in &layout.lines {
            assert_eq!(line.direction, Rtl);
            assert!(line.width <= width as f32, "width {width}: {}", line.width);
            // The logical start of every line is its visual right end and
            // its logical end the visual left end: what the spike got wrong
            // ("Screen" at the right start of the line instead of the left).
            let content: Vec<_> = line
                .runs
                .iter()
                .filter(|r| !r.is_trailing_whitespace)
                .collect();
            let rightmost = content.last().unwrap();
            let leftmost = content.first().unwrap();
            assert_eq!(rightmost.range.start, line.range.start, "width {width}");
            assert_eq!(
                leftmost.range.end, line.trailing_whitespace.start,
                "width {width}"
            );
            // Inside the first and last runs, the first and last clusters
            // sit at the outer edges.
            let first_cluster = line.clusters.iter().find(|c| c.logical_index == 0).unwrap();
            let last_content = line
                .clusters
                .iter()
                .filter(|c| c.range.end <= line.trailing_whitespace.start)
                .max_by_key(|c| c.logical_index)
                .unwrap();
            if rightmost.is_rtl {
                assert_eq!(
                    line.clusters
                        .iter()
                        .rposition(|c| !line.runs[c.run].is_trailing_whitespace),
                    line.clusters.iter().position(|c| c == first_cluster)
                );
            }
            if leftmost.is_rtl {
                assert_eq!(
                    line.clusters
                        .iter()
                        .position(|c| !line.runs[c.run].is_trailing_whitespace),
                    line.clusters.iter().position(|c| c == last_content)
                );
            }
        }
        if width >= total {
            assert_eq!(layout.lines.len(), 1);
        }
    }
}

#[test]
fn ltr_paragraph_wrapping_keeps_arabic_runs_in_place() {
    let text = "The new voice overlay قائمة الأصدقاء works in Arabic too";
    for width in 6..60 {
        let layout = lay(text, auto(), width as f32);
        check_invariants(text, &layout);
        assert_eq!(line_texts(text, &layout).concat(), text);
        for line in &layout.lines {
            assert_eq!(line.direction, Ltr);
            assert!(line.width <= width as f32);
            // LTR line: logical start at the left.
            if let Some(first) = line.clusters.first()
                && !line.clusters[0].is_rtl
            {
                assert_eq!(first.range.start, line.range.start);
            }
        }
    }
}

#[test]
fn trailing_whitespace_hangs_per_l1() {
    let text = "abc عربي  ";
    let line = &lay(text, BaseDirection::Fixed(Ltr), f32::INFINITY).lines[0];
    let last = line.runs.last().unwrap();
    assert!(last.is_trailing_whitespace);
    assert_eq!(last.level, 0);
    assert_eq!(&text[last.range.clone()], "  ");
    assert_eq!(line.width, 8.0);
    assert_eq!(line.trailing_whitespace_width, 2.0);
    assert_eq!(last.x, 8.0);

    let text = "مرحبا hello  ";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    let first = &line.runs[0];
    assert!(first.is_trailing_whitespace);
    assert_eq!(first.level, 1);
    assert_eq!(first.x, -2.0);
    assert_eq!(runs(text, line), vec![("hello", false), ("مرحبا ", true)]);
    assert_eq!(line.aligned_x(20.0), 9.0);
}

#[test]
fn whitespace_between_runs_is_not_trailing() {
    let text = "hello مرحبا world";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert!(line.runs.iter().all(|r| !r.is_trailing_whitespace));
    assert!(line.trailing_whitespace.is_empty());
}

#[test]
fn emoji_are_neutral_and_never_split() {
    let text = "تمام، رح نلعب Valorant بعدين Minecraft 🎮";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(
        runs(text, line),
        vec![
            (" 🎮", true),
            ("Minecraft", false),
            (" بعدين ", true),
            ("Valorant", false),
            ("تمام، رح نلعب ", true),
        ]
    );

    let text = "ok 👍";
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert_eq!(runs(text, line), vec![("ok 👍", false)]);

    // A ZWJ family is one cluster, even when a run of them must break.
    let family = "👨\u{200D}👩\u{200D}👧";
    let text = family.repeat(5);
    let layout = layout_paragraph(
        &text,
        &LayoutOptions {
            max_width: 2.0,
            ..Default::default()
        },
        graphemes,
    );
    assert_eq!(layout.lines.len(), 3);
    for line in &layout.lines {
        assert!(
            text[line.range.clone()]
                .graphemes(true)
                .all(|g| g == family)
        );
        assert!(
            line.clusters
                .iter()
                .all(|c| &text[c.range.clone()] == family)
        );
    }
}

#[test]
fn a_long_word_breaks_between_clusters() {
    let text = "انظر https://zrzur.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let layout = lay(text, auto(), 10.0);
    check_invariants(text, &layout);
    assert_eq!(line_texts(text, &layout).concat(), text);
    for line in &layout.lines {
        assert!(line.width <= 10.0, "{:?}", &text[line.range.clone()]);
    }
}

#[test]
fn arabic_with_harakat_keeps_marks_on_their_letter() {
    let text = "مَرْحَبًا بِكُمْ";
    let layout = lay(text, auto(), 3.0);
    check_invariants(text, &layout);
    for line in &layout.lines {
        for c in &line.clusters {
            // A cluster never starts with a combining mark.
            let first = text[c.range.clone()].chars().next().unwrap();
            assert!(!('\u{064B}'..='\u{0652}').contains(&first));
        }
    }
}

#[test]
fn hard_lines_take_their_own_direction() {
    let text = "مرحبا\nhello\r\n123\n";
    let layout = lay(text, auto(), f32::INFINITY);
    check_invariants(text, &layout);
    assert_eq!(line_texts(text, &layout), vec!["مرحبا", "hello", "123", ""]);
    let dirs: Vec<_> = layout.lines.iter().map(|l| l.direction).collect();
    // A line without a letter, and the empty last one, follow the text.
    assert_eq!(dirs, vec![Rtl, Ltr, Rtl, Rtl]);
    let hard: Vec<_> = layout.lines.iter().map(|l| l.hard_break).collect();
    assert_eq!(hard, vec![true, true, true, false]);

    let layout = lay("", BaseDirection::Auto { fallback: Rtl }, 10.0);
    assert_eq!(layout.lines.len(), 1);
    assert!(layout.lines[0].is_empty());
    assert_eq!(layout.lines[0].direction, Rtl);
}

#[test]
fn soft_wrapped_lines_of_one_hard_line_share_its_direction() {
    // Second line has only Latin, but it is the same paragraph: RTL.
    let text = "مرحبا hello world";
    let layout = lay(text, auto(), 6.0);
    assert_eq!(line_texts(text, &layout), vec!["مرحبا ", "hello ", "world"]);
    assert!(layout.lines.iter().all(|l| l.direction == Rtl));
    assert!(!layout.lines[0].hard_break);
    assert_eq!(layout.lines[1].aligned_x(10.0), 5.0);
}

#[test]
fn forced_line_separator() {
    let text = "abc\u{2028}def\u{2028}";
    let layout = lay(text, auto(), f32::INFINITY);
    check_invariants(text, &layout);
    assert_eq!(
        line_texts(text, &layout),
        vec!["abc\u{2028}", "def\u{2028}", ""]
    );
    assert!(layout.lines[0].hard_break);
    assert_eq!(layout.lines[0].width, 3.0);
}

#[test]
fn atoms_are_neutral_whole_runs() {
    let text = "مرحبا @Ahmad كيفك";
    let mention = 11..17;
    assert_eq!(&text[mention.clone()], "@Ahmad");
    let atoms = [mention.clone()];
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms: &atoms,
            ..Default::default()
        },
        chars,
    );
    check_invariants(text, &layout);
    let line = &layout.lines[0];
    let atom = line.runs.iter().find(|r| r.atom == Some(0)).unwrap();
    assert_eq!(atom.range, mention);
    // Neutral between two Arabic words: RTL level, in sentence order.
    assert!(atom.is_rtl);
    assert_eq!(atom.level, 1);
    assert_eq!(
        line.clusters.iter().filter(|c| c.range == mention).count(),
        1
    );
    assert_eq!(
        runs(text, line),
        vec![(" كيفك", true), ("@Ahmad", true), ("مرحبا ", true)]
    );

    // Without the atom, "Ahmad" is a Latin run.
    let line = &lay(text, auto(), f32::INFINITY).lines[0];
    assert!(runs(text, line).contains(&("Ahmad", false)));
}

#[test]
fn an_arabic_mention_does_not_turn_an_english_line() {
    let text = "@أحمد hello there";
    let atoms = [0..text.find(' ').unwrap()];
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms: &atoms,
            ..Default::default()
        },
        chars,
    );
    let line = &layout.lines[0];
    assert_eq!(line.direction, Ltr);
    assert_eq!(line.runs[0].atom, Some(0));
    assert!(!line.runs[0].is_rtl);
    assert_eq!(line.runs[0].x, 0.0);
}

#[test]
fn atoms_are_never_split_across_lines() {
    let text = "hi <@01HZX ABC> there";
    let atoms = [3..15];
    for width in 1..25 {
        let layout = layout_paragraph(
            text,
            &LayoutOptions {
                max_width: width as f32,
                atoms: &atoms,
                ..Default::default()
            },
            chars,
        );
        check_invariants(text, &layout);
        assert!(
            layout
                .lines
                .iter()
                .any(|l| l.range.start <= 3 && 15 <= l.range.end),
            "width {width}: {:?}",
            line_texts(text, &layout)
        );
    }
}

#[test]
fn invalid_atoms_are_ignored() {
    let text = "مرحبا";
    #[allow(clippy::reversed_empty_ranges)]
    let atoms = [1..3, 0..20, 4..2];
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms: &atoms,
            ..Default::default()
        },
        chars,
    );
    assert!(layout.atoms.is_empty());
    check_invariants(text, &layout);
}

#[test]
fn bidi_controls_in_the_text_are_respected() {
    // An isolated Latin name inside Arabic, as `isolate` produces it.
    let text = format!(
        "أرسله {}Bob_99{} عبر البوت",
        zrzur_bidi::FSI,
        zrzur_bidi::PDI
    );
    let layout = lay(&text, auto(), f32::INFINITY);
    check_invariants(&text, &layout);
    let r = runs(&text, &layout.lines[0]);
    assert!(r.iter().any(|(t, rtl)| t.contains("Bob_99") && !rtl));
}

#[test]
fn measurer_receives_matching_slices_and_ranges() {
    let text = "سلام hello عليكم 123";
    let mut calls = 0;
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            max_width: 7.0,
            ..Default::default()
        },
        |s: &str, r: Range<usize>| {
            calls += 1;
            assert_eq!(s, &text[r]);
            s.chars().count() as f32
        },
    );
    assert!(calls > 0);
    assert!(layout.width() <= 7.0);
}

/// (lane regress) Custom emoji are atoms: one neutral, like the web's
/// `<img>` (U+FFFC) inside one `dir="auto"` paragraph.
fn atom_runs(text: &str, atoms: &[Range<usize>]) -> (Direction, Vec<(String, bool)>) {
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms,
            ..Default::default()
        },
        chars,
    );
    check_invariants(text, &layout);
    let line = &layout.lines[0];
    (
        line.direction,
        runs(text, line)
            .into_iter()
            .map(|(s, rtl)| (s.to_owned(), rtl))
            .collect(),
    )
}

fn atoms_of(text: &str) -> Vec<Range<usize>> {
    text.match_indices(":e:")
        .map(|(i, s)| i..i + s.len())
        .collect()
}

#[test]
fn emoji_between_arabic_words_reads_with_them() {
    // English paragraph, Arabic words around the emoji: one RTL run, the
    // emoji inside it (web: "regress: عالم ◇ مرحبا").
    let text = "regress: مرحبا :e: عالم";
    let (dir, r) = atom_runs(text, &atoms_of(text));
    assert_eq!(dir, Ltr);
    assert_eq!(
        r,
        vec![
            ("regress: ".into(), false),
            (" عالم".into(), true),
            (":e:".into(), true),
            ("مرحبا ".into(), true),
        ]
    );
}

#[test]
fn emoji_at_start_middle_end_and_doubled() {
    // Arabic paragraph, emoji first: the emoji is at the right (start).
    let text = ":e: مرحبا hello";
    let (dir, r) = atom_runs(text, &atoms_of(text));
    assert_eq!(dir, Rtl);
    assert_eq!(r.last().unwrap(), &(":e:".to_owned(), true));
    assert!(r.contains(&("hello".to_owned(), false)));

    // Emoji at the end of an Arabic paragraph: leftmost.
    let text = "مرحبا يا عالم :e:";
    let (_, r) = atom_runs(text, &atoms_of(text));
    assert_eq!(r.first().unwrap(), &(":e:".to_owned(), true));

    // Emoji at the end of an English paragraph after Arabic: the neutral
    // takes the paragraph's direction (LTR), rightmost.
    let text = "hello مرحبا :e:";
    let (_, r) = atom_runs(text, &atoms_of(text));
    assert_eq!(r.last().unwrap(), &(":e:".to_owned(), false));

    // Two emoji in a row between Arabic words: both RTL, in reverse
    // logical order (the second one is to the left).
    let text = "مرحبا :e::e: عالم";
    let atoms = atoms_of(text);
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms: &atoms,
            ..Default::default()
        },
        chars,
    );
    let line = &layout.lines[0];
    let first = line.runs.iter().find(|r| r.atom == Some(0)).unwrap();
    let second = line.runs.iter().find(|r| r.atom == Some(1)).unwrap();
    assert!(first.is_rtl && second.is_rtl);
    assert!(second.x < first.x);

    // Two emoji in a row inside English: left to right.
    let text = "hi :e::e: there";
    let atoms = atoms_of(text);
    let layout = layout_paragraph(
        text,
        &LayoutOptions {
            atoms: &atoms,
            ..Default::default()
        },
        chars,
    );
    let line = &layout.lines[0];
    let first = line.runs.iter().find(|r| r.atom == Some(0)).unwrap();
    let second = line.runs.iter().find(|r| r.atom == Some(1)).unwrap();
    assert!(first.x < second.x);
}

/// The words of a line measured one by one add up to more than the line
/// (kerning, rounding). A box as wide as its text still holds it in one line.
#[test]
fn a_line_that_fits_as_a_whole_keeps_its_last_word() {
    let text = "come in: Living room";
    // 10 a letter, and half a unit more for every piece measured
    let measure = |s: &str, _: std::ops::Range<usize>| s.chars().count() as f32 * 10.0 + 0.5;
    let lines = |max_width: f32| {
        let options = LayoutOptions {
            base: BaseDirection::Auto {
                fallback: Direction::Rtl,
            },
            max_width,
            atoms: &[],
        };
        layout_paragraph(text, &options, measure).lines.len()
    };
    assert_eq!(lines(200.5), 1);
    assert_eq!(lines(190.0), 2);
}

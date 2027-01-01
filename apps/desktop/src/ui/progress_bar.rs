//! A real progress bar for bot cards, design C (Maher 2026-12-18): a row of
//! 14 rounded segments, filled ones in the card's colour, with the current
//! time at the start and the total at the end.
//!
//! - Music bots write their bar as text (`▬▬▬🔘▬▬▬▬`, `━━━●───`, `▰▰▱▱▱`),
//!   often in inline code, with `0:44 / 3:39` on the same or the next line.
//!   [`classify`] finds those lines; the text renderer draws the bar instead.
//! - A bot can also send a live `progress` field (proposal 0050,
//!   `zrzur_core::embed_progress`): the bar moves by itself, redrawn once
//!   a second while it is on screen, no message edits.
//!
//! (Maher 2026-12-18, replacing "bars are never reversed") The bar starts
//! on the interface's side like everything else: in English the current
//! time is on the left and the fill grows to the right; in Arabic the
//! current time is on the right and the fill grows to the left, the total
//! on the left. The times themselves stay readable digits (`0:44`).

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, App, FontFeatures, Hsla, IntoElement, ParentElement, Styled, div, px};

use crate::theme::Palette;

/// Segments in the bar.
pub const SEGMENTS: usize = 14;
const SEGMENT_HEIGHT: f32 = 6.;
const SEGMENT_GAP: f32 = 3.;
const TIME_GAP: f32 = 8.;
/// The narrowest a segment gets (a small card widens for the bar, so the
/// segments stay pills, not dots).
const SEGMENT_MIN: f32 = 14.;

// ------------------------------------------------------------- detection

/// The bar's track characters.
const TRACK: &[char] = &[
    '▬', '━', '─', '=', '▭', '■', '□', '▰', '▱', '═', '—', '▂', '█', '░', '▒', '▓', '-',
];
/// The position markers.
const MARKERS: &[char] = &[
    '🔘', '●', '○', '⚪', '⚫', '◉', '⬤', '◯', '◎', '⦿', '▶', '►', '◆', '♦', '⏺', '🔵', '🔴', '🟢',
    '🟣', '|',
];
/// Filled / unfilled pairs (a bar without a marker). A line all of one kind
/// is a divider or a pattern, not a bar (`─────`, `-----`, `■■■■■`).
const PAIRS: &[(char, char)] = &[
    ('▰', '▱'),
    ('■', '□'),
    ('█', '░'),
    ('▓', '░'),
    ('█', '▒'),
    ('━', '─'),
    ('▬', '▭'),
    ('=', '-'),
    ('═', '─'),
];
/// What may stand beside a bar on its line: brackets, separators, the
/// player's own icons.
const DECOR: &[char] = &[
    '[', ']', '(', ')', '|', '/', '•', '·', '`', '⏸', '⏯', '⏵', '⏹', '⏭', '⏮', '🔊', '🔉', '🔈',
    '🔇', '\u{FE0F}', '\u{200B}', '\u{2068}', '\u{2069}', '\u{200E}', '\u{200F}', ':',
];

/// A bar found in a bot's text.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBar {
    /// 0..=1
    pub ratio: f32,
    /// `("0:44", "3:39")` when the line or its neighbour says so
    pub times: Option<(String, String)>,
}

/// What each line of a block becomes.
#[derive(Debug, Clone, PartialEq)]
pub enum LineKind {
    /// drawn as written
    Text,
    /// drawn as the bar
    Bar(TextBar),
    /// the times line that went into a bar beside it
    Consumed,
}

fn is_marker(c: char) -> bool {
    MARKERS.contains(&c)
}
fn is_track(c: char) -> bool {
    TRACK.contains(&c)
}

/// `m:ss`, `mm:ss`, `h:mm:ss`; seconds.
fn time_secs(s: &str) -> Option<u64> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 2 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    // minutes and seconds after the first part are two digits
    if parts[1..].iter().any(|p| p.len() != 2) {
        return None;
    }
    let n: Vec<u64> = parts.iter().map(|p| p.parse().unwrap_or(0)).collect();
    if n[1..].iter().any(|x| *x >= 60) {
        return None;
    }
    Some(n.iter().fold(0, |acc, x| acc * 60 + x))
}

/// The times in a line: exactly two `m:ss`, and nothing else but the
/// separators and brackets (`0:44 / 3:39`, `[0:44/3:39]`, `00:44 | 03:39`).
/// Returns the pair and what is left of the line.
fn take_times(line: &str) -> Option<((String, String), String)> {
    let is_time_char = |c: char| c.is_ascii_digit() || c == ':';
    let mut times = Vec::new();
    let mut rest = String::new();
    let mut cur = String::new();
    for c in line.chars().chain(std::iter::once(' ')) {
        if is_time_char(c) {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            if cur.contains(':') && time_secs(&cur).is_some() {
                times.push(std::mem::take(&mut cur));
            } else {
                rest.push_str(&std::mem::take(&mut cur));
            }
        }
        rest.push(c);
    }
    if times.len() != 2 {
        return None;
    }
    let total = time_secs(&times[1])?;
    let current = time_secs(&times[0])?;
    if total == 0 || current > total {
        return None;
    }
    Some(((times.remove(0), times.remove(0)), rest))
}

/// A line that is only a time pair.
fn times_line(line: &str) -> Option<(String, String)> {
    let (t, rest) = take_times(line)?;
    rest.chars()
        .all(|c| c.is_whitespace() || DECOR.contains(&c))
        .then_some(t)
}

/// Reads a bar line; `None` for anything else.
pub fn parse_bar(line: &str) -> Option<TextBar> {
    let line = line.trim();
    if line.chars().count() < 5 {
        return None;
    }
    let (times, rest) = match take_times(line) {
        Some((t, rest)) => (Some(t), rest),
        None => (None, line.to_owned()),
    };
    // the longest run of track and marker characters
    let chars: Vec<char> = rest.chars().filter(|c| *c != '\u{FE0F}').collect();
    let (mut best, mut start) = ((0usize, 0usize), None::<usize>);
    for (i, c) in chars
        .iter()
        .enumerate()
        .chain(std::iter::once((chars.len(), &' ')))
    {
        let inside = i < chars.len() && (is_track(*c) || is_marker(*c));
        match (inside, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if i - s > best.1 - best.0 {
                    best = (s, i);
                }
                start = None;
            }
            _ => {}
        }
    }
    let run = &chars[best.0..best.1];
    // the rest of the line: only spaces, brackets and the player's icons
    // (a leading ▶ before a space is an icon, not the marker)
    let outside = chars[..best.0].iter().chain(&chars[best.1..]);
    if !outside
        .clone()
        .all(|c| c.is_whitespace() || DECOR.contains(c) || matches!(c, '▶' | '►'))
    {
        return None;
    }
    let tracks = run.iter().filter(|c| is_track(**c)).count();
    if tracks < 4 {
        return None;
    }
    let markers: Vec<usize> = run
        .iter()
        .enumerate()
        .filter(|(_, c)| is_marker(**c))
        .map(|(i, _)| i)
        .collect();
    let ratio = match markers.as_slice() {
        // one marker: where it stands among the positions
        [at] => {
            // `|` alone is a marker only inside a run of track characters
            if run[*at] == '|' && (*at == 0 || *at == run.len() - 1) {
                return None;
            }
            *at as f32 / (run.len() - 1) as f32
        }
        [] => {
            // filled and unfilled characters of one pair, nothing else
            let (filled, _) = PAIRS
                .iter()
                .find(|(f, u)| run.iter().all(|c| c == f || c == u))?;
            let n = run.iter().filter(|c| *c == filled).count();
            if n == 0 || n == run.len() {
                return None;
            }
            // a plain ASCII bar wants its brackets, or to be long
            if *filled == '=' && run.len() < 8 {
                return None;
            }
            // filled first, then unfilled: a bar, not a pattern
            if run.iter().skip_while(|c| *c == filled).any(|c| c == filled) {
                return None;
            }
            n as f32 / run.len() as f32
        }
        _ => return None,
    };
    // the times say it best when there are two
    let ratio = match &times {
        Some((c, t)) => match (time_secs(c), time_secs(t)) {
            (Some(c), Some(t)) if t > 0 => c as f32 / t as f32,
            _ => ratio,
        },
        None => ratio,
    };
    Some(TextBar {
        ratio: ratio.clamp(0., 1.),
        times,
    })
}

/// Sorts a block's lines: `None` for a line that is not plain text (a
/// mention, a link, a picture) and never takes part. A bar's times come
/// from its own line, else the next line, else the line before it (one
/// empty line between is fine).
pub fn classify(lines: &[Option<String>]) -> Vec<LineKind> {
    let mut out: Vec<LineKind> = vec![LineKind::Text; lines.len()];
    let text = |i: usize| lines.get(i).and_then(|l| l.as_deref());
    let empty = |i: usize| text(i).is_some_and(|l| l.trim().is_empty());
    for i in 0..lines.len() {
        if out[i] != LineKind::Text {
            continue;
        }
        let Some(mut bar) = text(i).and_then(parse_bar) else {
            continue;
        };
        if bar.times.is_none() {
            let near = |j: usize| text(j).and_then(times_line);
            let after = [i + 1, i + 2]
                .into_iter()
                .find(|&j| j < lines.len() && !empty(j))
                .filter(|&j| j == i + 1 || empty(i + 1));
            let before = [i.checked_sub(1), i.checked_sub(2)]
                .into_iter()
                .flatten()
                .find(|&j| !empty(j))
                .filter(|&j| j + 1 == i || (i >= 1 && empty(i - 1)))
                .filter(|&j| out[j] == LineKind::Text);
            if let Some((j, t)) = after
                .and_then(|j| near(j).map(|t| (j, t)))
                .or_else(|| before.and_then(|j| near(j).map(|t| (j, t))))
            {
                if let (Some(c), Some(total)) = (time_secs(&t.0), time_secs(&t.1)) {
                    bar.ratio = (c as f32 / total as f32).clamp(0., 1.);
                }
                bar.times = Some(t);
                out[j] = LineKind::Consumed;
            }
        }
        out[i] = LineKind::Bar(bar);
    }
    out
}

/// `m:ss` / `h:mm:ss` of a time in milliseconds.
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// How many of the 14 segments are filled.
pub fn filled(ratio: f32) -> usize {
    ((ratio.clamp(0., 1.) * SEGMENTS as f32).round() as usize).min(SEGMENTS)
}

// ----------------------------------------------------------- the colour

thread_local! {
    /// The card's colour (its stripe) while its text is drawn.
    static ACCENT: Cell<Option<Hsla>> = const { Cell::new(None) };
    /// The card has a live bar: its text bars are left out (a bot may send
    /// both, the text one for older apps).
    static LIVE: Cell<bool> = const { Cell::new(false) };
}

/// Draws a card's text with its colour (and whether a live bar replaces
/// its text bars).
pub fn with_card<R>(accent: Option<Hsla>, live: bool, f: impl FnOnce() -> R) -> R {
    let before = (
        ACCENT.with(|a| a.replace(accent)),
        LIVE.with(|l| l.replace(live)),
    );
    let out = f();
    ACCENT.with(|a| a.set(before.0));
    LIVE.with(|l| l.set(before.1));
    out
}

/// Text bars are drawn (not left out for a live one).
pub fn text_bars_shown() -> bool {
    !LIVE.with(|l| l.get())
}

fn accent(p: &Palette) -> Hsla {
    ACCENT.with(|a| a.get()).unwrap_or(p.accent)
}

// ------------------------------------------------------------- drawing

/// The segments from left to right: filled or not. The fill grows from
/// the start side: the left in English, the right in Arabic.
pub fn segments_left_to_right(ratio: f32, rtl: bool) -> Vec<bool> {
    let on = filled(ratio);
    (0..SEGMENTS)
        .map(|i| if rtl { i >= SEGMENTS - on } else { i < on })
        .collect()
}

/// The times from left to right: the current one on the start side.
pub fn times_left_to_right<T>(current: T, total: T, rtl: bool) -> (T, T) {
    if rtl {
        (total, current)
    } else {
        (current, total)
    }
}

/// Design C: the times (if any) around 14 rounded segments, starting on
/// the `rtl` side (the interface's, [`crate::ui::embeds::message_rtl`]).
pub fn bar(
    p: &Palette,
    ratio: f32,
    times: Option<(String, String)>,
    paused: bool,
    rtl: bool,
) -> AnyElement {
    let fill = accent(p);
    let fill = if paused { fill.opacity(0.5) } else { fill };
    // a real surface of the theme, a step above the card
    let track = p.slate2;
    // its full width where there is room, smaller in a narrow chat (the card
    // ran off the side of a call's chat)
    let segments = div()
        .w(px(
            SEGMENTS as f32 * SEGMENT_MIN + (SEGMENTS - 1) as f32 * SEGMENT_GAP
        ))
        .flex_grow(1.)
        .flex_shrink(1.)
        .min_w(px(SEGMENTS as f32 * SEGMENT_GAP * 2.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SEGMENT_GAP))
        .children(segments_left_to_right(ratio, rtl).into_iter().map(|on| {
            div()
                .flex_1()
                .h(px(SEGMENT_HEIGHT))
                .rounded(px(SEGMENT_HEIGHT / 2.))
                .bg(if on { fill } else { track })
        }));
    let k = crate::ui::embeds::scale_now();
    let time = |t: String, colour: Hsla| {
        div()
            .flex_none()
            .text_size(px(12. * k))
            .line_height(px(16. * k))
            .text_color(colour)
            .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
            .child(t)
    };
    let (current_colour, total_colour) = (
        if paused { p.fg_muted } else { p.fg_secondary },
        p.fg_secondary,
    );
    // laid out left to right in the order the interface reads: mirrored in Arabic
    let mut row = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(TIME_GAP))
        .py(px(2.));
    match times {
        Some((c, t)) => {
            let (left, right) =
                times_left_to_right(time(c, current_colour), time(t, total_colour), rtl);
            row = row.child(left).child(segments).child(right);
        }
        None => row = row.child(segments),
    }
    row.into_any_element()
}

/// A text bar (or nothing, when the card's live bar replaces it), starting
/// on the `rtl` side.
pub fn text_bar(p: &Palette, b: &TextBar, rtl: bool) -> Option<AnyElement> {
    text_bars_shown().then(|| bar(p, b.ratio, b.times.clone(), false, rtl))
}

// ------------------------------------------------------------- live bar

thread_local! {
    /// A redraw is already on its way.
    static TICK: Cell<bool> = const { Cell::new(false) };
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// A live bar where it stands now; while it moves, a redraw comes at the
/// next whole second, asked for only when the bar is painted (on screen).
pub fn live(p: &Palette, progress: zrzur_core::embed_progress::Progress, rtl: bool) -> AnyElement {
    let now = now_ms();
    let at = progress.at(now);
    let el = bar(
        p,
        at.ratio(),
        Some((clock(at.elapsed_ms), clock(at.duration_ms))),
        at.paused,
        rtl,
    );
    if !at.running() {
        return el;
    }
    let wait = 1000 - (now - progress.started_at).rem_euclid(1000) as u64 + 5;
    div()
        .w_full()
        .relative()
        .child(el)
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |_, _, _, cx: &mut App| schedule_tick(wait, cx),
            )
            .absolute()
            .size_0(),
        )
        .into_any_element()
}

fn schedule_tick(wait_ms: u64, cx: &mut App) {
    if TICK.with(|t| t.replace(true)) {
        return;
    }
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(wait_ms.clamp(50, 1005)))
            .await;
        TICK.with(|t| t.set(false));
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar_at(line: &str) -> Option<f32> {
        parse_bar(line).map(|b| (b.ratio * 100.).round() / 100.)
    }
    fn lines(text: &str) -> Vec<Option<String>> {
        text.lines().map(|l| Some(l.to_owned())).collect()
    }

    #[test]
    fn real_bot_bars() {
        // Melzo, Jockie, FredBoat and friends
        assert_eq!(bar_at("▬▬▬▬🔘▬▬▬▬▬▬"), Some(0.4));
        assert_eq!(bar_at("▬▬●▬▬▬▬"), Some(0.33));
        assert_eq!(bar_at("🔘▬▬▬▬▬▬▬▬▬"), Some(0.));
        assert_eq!(bar_at("▬▬▬▬▬▬▬▬▬🔘"), Some(1.));
        assert_eq!(bar_at("━━━━━━●──────────"), Some(0.38));
        assert_eq!(bar_at("▶ ▬▬▬🔘▬▬▬▬▬▬"), Some(0.33));
        assert_eq!(bar_at("⚪▬▬▬▬▬▬▬▬▬"), Some(0.));
        assert_eq!(bar_at("▬▬▬⚪️▬▬▬▬▬▬"), Some(0.33));
        assert_eq!(bar_at("──────◯──────"), Some(0.5));
        assert_eq!(bar_at("▰▰▰▱▱▱▱▱▱▱"), Some(0.3));
        assert_eq!(bar_at("■■■■■□□□□□"), Some(0.5));
        assert_eq!(bar_at("████░░░░░░"), Some(0.4));
        assert_eq!(bar_at("━━━━━━━━──"), Some(0.8));
        assert_eq!(bar_at("[=====-----]"), Some(0.5));
        assert_eq!(bar_at("[▬▬▬▬🔘▬▬▬▬▬▬]"), Some(0.4));
        assert_eq!(bar_at("────|──────"), Some(0.4));
    }

    #[test]
    fn times_on_the_same_line() {
        let b = parse_bar("▬▬▬▬🔘▬▬▬▬▬▬ 0:44 / 3:39").unwrap();
        assert_eq!(b.times, Some(("0:44".into(), "3:39".into())));
        // the times decide the ratio: 44 of 219 seconds
        assert!((b.ratio - 44. / 219.).abs() < 1e-4);
        let b = parse_bar("`0:44` ▬▬▬▬🔘▬▬▬▬▬▬ `3:39`").unwrap();
        assert_eq!(b.times, Some(("0:44".into(), "3:39".into())));
        let b = parse_bar("▬▬▬🔘▬▬▬▬▬▬ [00:44/03:39]").unwrap();
        assert_eq!(b.times, Some(("00:44".into(), "03:39".into())));
        let b = parse_bar("⏸ ━━━━●───── 1:02:03 | 2:00:00").unwrap();
        assert_eq!(b.times, Some(("1:02:03".into(), "2:00:00".into())));
    }

    #[test]
    fn times_on_the_next_or_previous_line() {
        let k = classify(&lines("▬▬●▬▬▬▬▬▬▬▬\n0:44 / 3:39"));
        assert!(
            matches!(&k[0], LineKind::Bar(b) if b.times == Some(("0:44".into(), "3:39".into())))
        );
        assert_eq!(k[1], LineKind::Consumed);
        let k = classify(&lines("[0:44/3:39]\n▬▬●▬▬▬▬▬▬▬▬"));
        assert_eq!(k[0], LineKind::Consumed);
        assert!(matches!(&k[1], LineKind::Bar(b) if b.times.is_some()));
        // one empty line between
        let k = classify(&lines("▬▬●▬▬▬▬▬▬▬▬\n\n0:44 / 3:39"));
        assert!(matches!(&k[0], LineKind::Bar(b) if b.times.is_some()));
        assert_eq!(k[1], LineKind::Text);
        assert_eq!(k[2], LineKind::Consumed);
        // not two lines away with words between
        let k = classify(&lines("▬▬●▬▬▬▬▬▬▬▬\nRequested by Maher\n0:44 / 3:39"));
        assert!(matches!(&k[0], LineKind::Bar(b) if b.times.is_none()));
        assert_eq!(k[2], LineKind::Text);
    }

    #[test]
    fn arabic_around_the_bar() {
        let k = classify(&lines(
            "يعمل الآن: سيف عامر\n▬▬▬🔘▬▬▬▬▬▬\n0:44 / 3:39\nطلب من ماهر",
        ));
        assert_eq!(k[0], LineKind::Text);
        assert!(matches!(&k[1], LineKind::Bar(_)));
        assert_eq!(k[2], LineKind::Consumed);
        assert_eq!(k[3], LineKind::Text);
        // Arabic words on the bar's own line: not a bar
        assert_eq!(parse_bar("التقدم ▬▬▬🔘▬▬▬▬▬▬"), None);
    }

    #[test]
    fn no_false_bars() {
        for line in [
            "●",
            "● online",
            "──",
            "────",
            "─────────────",
            "-----",
            "==========",
            "▬▬▬▬▬▬▬▬",
            "━━━━━━━━━━",
            "Hello world",
            "0:44 / 3:39",
            "a ▬▬▬🔘▬▬▬ b",
            "●●●●●",
            "▬▬🔘▬▬🔘▬▬",
            "▰▱▰▱▰▱▰▱",
            "▱▱▱▱▱▱▱▱",
            "■■■■■",
            "□□□□□ todo",
            "|-----",
            "-----|",
            "Score: 3:2 ▬",
            "[==-]",
            "",
        ] {
            assert_eq!(parse_bar(line), None, "{line:?}");
        }
        // a lone times line stays text when no bar is near
        assert_eq!(classify(&lines("0:44 / 3:39")), vec![LineKind::Text]);
        // lines that are not plain text never take part
        assert_eq!(
            classify(&[None, Some("0:44 / 3:39".into())]),
            vec![LineKind::Text, LineKind::Text]
        );
    }

    #[test]
    fn clock_and_segments() {
        assert_eq!(clock(44_000), "0:44");
        assert_eq!(clock(219_000), "3:39");
        assert_eq!(clock(3_723_000), "1:02:03");
        assert_eq!(filled(0.), 0);
        assert_eq!(filled(1.), 14);
        assert_eq!(filled(44. / 219.), 3);
        assert_eq!(filled(0.5), 7);
    }

    #[test]
    fn mirrored_in_arabic() {
        // English: current time on the left, the fill grows to the right
        let ltr = segments_left_to_right(0.25, false);
        assert_eq!(ltr.len(), SEGMENTS);
        assert!(ltr[0] && ltr[3] && !ltr[4] && !ltr[SEGMENTS - 1]);
        assert_eq!(times_left_to_right("0:44", "3:39", false), ("0:44", "3:39"));
        // Arabic: current time on the right, the fill grows to the left
        let rtl = segments_left_to_right(0.25, true);
        assert_eq!(rtl.iter().filter(|x| **x).count(), 4);
        assert!(!rtl[0] && !rtl[SEGMENTS - 5] && rtl[SEGMENTS - 4] && rtl[SEGMENTS - 1]);
        assert_eq!(times_left_to_right("0:44", "3:39", true), ("3:39", "0:44"));
        // the mirror of each other, empty and full alike
        for r in [0., 0.1, 0.5, 0.93, 1.] {
            let mut l = segments_left_to_right(r, false);
            l.reverse();
            assert_eq!(l, segments_left_to_right(r, true), "{r}");
        }
    }
}

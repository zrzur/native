//! Frame timing of the conversation, for scrolling work. Off unless
//! `ZRZUR_PERF_SCROLL` is set; then once a second while the chat draws it
//! logs `[perf] chat frames` with the frame count, the average and worst
//! time from the chat view's render to the end of its prepaint, and how
//! many message rows were rendered per frame and what they cost.
//! Costs one atomic load per call when off.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ZRZUR_PERF_SCROLL").is_some())
}

#[derive(Default)]
struct Stats {
    frame_start: Option<Instant>,
    rows: u32,
    row_time: Duration,
    // the second being summed
    since: Option<Instant>,
    frames: u32,
    total: Duration,
    worst: Duration,
    rows_total: u32,
    row_time_total: Duration,
    // the whole window's draw (root render to the end of its prepaint)
    win_start: Option<Instant>,
    win_frames: u32,
    win_total: Duration,
    win_worst: Duration,
}

thread_local! {
    static STATS: RefCell<Stats> = RefCell::new(Stats::default());
}

/// The chat view starts drawing.
pub fn frame_start() {
    if !on() {
        return;
    }
    STATS.with_borrow_mut(|s| {
        s.frame_start = Some(Instant::now());
        s.rows = 0;
        s.row_time = Duration::ZERO;
    });
}

/// The window's root view starts drawing.
pub fn window_start() {
    if !on() {
        return;
    }
    STATS.with_borrow_mut(|s| s.win_start = Some(Instant::now()));
}

/// The window's last element: its prepaint ends the window's frame.
pub fn window_probe() -> Option<gpui::AnyElement> {
    use gpui::{IntoElement, Styled};
    if !on() {
        return None;
    }
    Some(
        gpui::canvas(
            |_, _, _| {
                STATS.with_borrow_mut(|s| {
                    if let Some(start) = s.win_start.take() {
                        let took = start.elapsed();
                        s.win_frames += 1;
                        s.win_total += took;
                        s.win_worst = s.win_worst.max(took);
                    }
                })
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
        .into_any_element(),
    )
}

/// Times one row's render (the list's render callback).
pub fn row<T>(f: impl FnOnce() -> T) -> T {
    if !on() {
        return f();
    }
    let at = Instant::now();
    let out = f();
    let took = at.elapsed();
    STATS.with_borrow_mut(|s| {
        s.rows += 1;
        s.row_time += took;
    });
    out
}

/// An empty element placed after the list: its prepaint ends the frame.
pub fn probe() -> Option<gpui::AnyElement> {
    use gpui::{IntoElement, Styled};
    if !on() {
        return None;
    }
    Some(
        gpui::canvas(|_, _, _| frame_end(), |_, _, _, _| {})
            .absolute()
            .size_0()
            .into_any_element(),
    )
}

fn frame_end() {
    STATS.with_borrow_mut(|s| {
        let Some(start) = s.frame_start.take() else { return };
        let took = start.elapsed();
        s.frames += 1;
        s.total += took;
        s.worst = s.worst.max(took);
        s.rows_total += s.rows;
        s.row_time_total += s.row_time;
        let since = *s.since.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_secs(1) {
            let n = s.frames.max(1);
            log::warn!(
                "[perf] window frames {} avg {:.1} ms worst {:.1} ms; chat frames {} avg {:.1} ms worst {:.1} ms rows/frame {:.1} row ms/frame {:.1}",
                s.win_frames,
                s.win_total.as_secs_f64() * 1000. / s.win_frames.max(1) as f64,
                s.win_worst.as_secs_f64() * 1000.,
                s.frames,
                s.total.as_secs_f64() * 1000. / n as f64,
                s.worst.as_secs_f64() * 1000.,
                s.rows_total as f64 / n as f64,
                s.row_time_total.as_secs_f64() * 1000. / n as f64,
            );
            *s = Stats::default();
        }
    });
}

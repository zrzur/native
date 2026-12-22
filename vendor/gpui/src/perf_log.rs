//! (Zrzur) Development aid, off unless `ZRZUR_PERF_FRAMES` is set: one line
//! per drawn frame (`[frame] <at> draw <ms> (tree, paint) present <ms>`) and
//! per input event, with times since the first line, so a script can tell how
//! long a click or a page takes to reach the screen. Not in release builds.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::Instant;

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    cfg!(debug_assertions) && *ON.get_or_init(|| std::env::var_os("ZRZUR_PERF_FRAMES").is_some())
}

/// Milliseconds since the first use.
pub fn at() -> f64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.
}

/// A line of the log, with its time (nothing when off).
pub fn line(text: impl FnOnce() -> String) {
    if on() {
        log::warn!("[mark] {:.1} {}", at(), text());
    }
}

#[derive(Default)]
struct Frame {
    start: f64,
    paint: f64,
    end: f64,
}

thread_local! {
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
}

pub(crate) fn draw_start() {
    if on() {
        FRAME.with_borrow_mut(|f| *f = Frame { start: at(), ..Default::default() });
    }
}

pub(crate) fn paint_start() {
    if on() {
        FRAME.with_borrow_mut(|f| f.paint = at());
    }
}

pub(crate) fn draw_end(views: usize) {
    if on() {
        FRAME.with_borrow_mut(|f| {
            f.end = at();
            log::warn!(
                "[frame] {:.1} draw {:.2} tree {:.2} paint {:.2} dirty {views}",
                f.start,
                f.end - f.start,
                f.paint - f.start,
                f.end - f.paint
            );
        });
    }
}

pub(crate) fn presented(since: f64) {
    if on() {
        log::warn!("[present] {:.1} took {:.2}", at(), at() - since);
    }
}

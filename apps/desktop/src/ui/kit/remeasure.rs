//! One more drawing after a part measured itself (0058).
//!
//! GPUI drops `window.refresh()` while the window is drawing, and a
//! measuring canvas runs exactly then: the part kept its old size until
//! something else drew the window. [`redraw`] asks for the next frame.
//!
//! Two parts that measure into one place would answer each other for ever,
//! a frame at a time. After a short burst the next redraw waits a moment, so
//! a mistake like that costs a few drawings a second, not a whole core, and
//! the last size of a long resize is still drawn.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{App, Window, WindowId};

/// Redraws in a row before the next one waits
const BURST: u32 = 8;
/// A pause this long ends the row
const PAUSE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
struct Row {
    last: Instant,
    count: u32,
    waiting: bool,
}

thread_local! {
    static ROWS: RefCell<HashMap<WindowId, Row>> = RefCell::new(HashMap::new());
}

#[derive(Debug, PartialEq)]
enum Next {
    Frame,
    Later,
    /// one is on its way already
    Nothing,
}

fn next(row: Option<Row>, now: Instant) -> (Row, Next) {
    let mut r = row.unwrap_or(Row {
        last: now,
        count: 0,
        waiting: false,
    });
    if r.waiting {
        return (r, Next::Nothing);
    }
    if now.duration_since(r.last) >= PAUSE {
        r.count = 0;
    }
    r.last = now;
    r.count += 1;
    if r.count > BURST {
        r.waiting = true;
        return (r, Next::Later);
    }
    (r, Next::Frame)
}

/// Draw this window once more: what was just measured changes how it looks.
pub fn redraw(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let id = handle.window_id();
    let what = ROWS.with(|m| {
        let mut m = m.borrow_mut();
        let (row, what) = next(m.get(&id).copied(), Instant::now());
        m.insert(id, row);
        what
    });
    match what {
        Next::Nothing => {}
        Next::Frame => window.on_next_frame(|w, _| w.refresh()),
        Next::Later => cx
            .spawn(async move |cx| {
                cx.background_executor().timer(PAUSE).await;
                ROWS.with(|m| m.borrow_mut().remove(&id));
                // closed meanwhile: nothing to draw
                let _ = cx.update(|cx| handle.update(cx, |_, window, _| window.refresh()));
            })
            .detach(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_that_never_settles_does_not_draw_every_frame() {
        let start = Instant::now();
        let mut row = None;
        let mut frames = 0;
        for i in 0..60 {
            let (r, what) = next(row, start + Duration::from_millis(16 * i));
            row = Some(r);
            match what {
                Next::Frame => frames += 1,
                Next::Later => assert_eq!(frames, BURST),
                Next::Nothing => {}
            }
        }
        assert_eq!(frames, BURST);
    }

    #[test]
    fn sizes_that_change_now_and_then_draw_at_once() {
        let start = Instant::now();
        let mut row = None;
        for i in 0..40 {
            let (r, what) = next(row, start + PAUSE * i);
            row = Some(r);
            assert_eq!(what, Next::Frame);
        }
    }
}

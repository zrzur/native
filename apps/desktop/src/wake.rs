//! Wakes for timers that only matter while something is going on.
//!
//! A typing notice or a slowmode wait needs a redraw once a second; with
//! neither, the views that show them sleep instead of waking every second for
//! nothing (27.0.1, idle CPU and memory). They wait on [`typing_or_wait`] and
//! [`started`] tells them something began.

use std::cell::RefCell;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

thread_local! {
    static LISTENERS: RefCell<Vec<UnboundedSender<()>>> = const { RefCell::new(Vec::new()) };
}

/// A receiver that gets a message whenever a typing notice or a slowmode
/// wait starts. Dropping it unsubscribes.
pub fn typing_or_wait() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    LISTENERS.with(|l| l.borrow_mut().push(tx));
    rx
}

/// Something that needs the once-a-second redraw began.
pub fn started() {
    LISTENERS.with(|l| l.borrow_mut().retain(|tx| tx.unbounded_send(()).is_ok()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listeners_hear_a_start_and_gone_ones_are_dropped() {
        let mut a = typing_or_wait();
        let b = typing_or_wait();
        drop(b);
        started();
        assert!(matches!(a.try_next(), Ok(Some(()))));
        assert_eq!(LISTENERS.with(|l| l.borrow().len()), 1);
    }
}

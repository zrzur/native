//! (Zrzur) Drawing with the processor instead of the graphics card, chosen by
//! the app while it runs. The card's driver keeps about 50 MB for a program
//! that draws with it, and the card is the game's: a small voice window needs
//! neither. On Windows the renderer makes its devices again when the choice
//! changes (the way it does after a lost device); elsewhere it does nothing.

use std::sync::atomic::{AtomicBool, Ordering};

static WANTED: AtomicBool = AtomicBool::new(false);

/// Draw with the processor (`true`) or the graphics card (`false`, the
/// start). Taken at the next frame.
pub fn set_processor_drawing(on: bool) {
    WANTED.store(on, Ordering::Release);
}

/// What the app asked for last
pub fn processor_drawing() -> bool {
    WANTED.load(Ordering::Acquire)
}

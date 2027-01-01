//! The start and end side of the interface: right and left in Arabic.
//! Boxes with a limited width, one-sided spaces and filled bars do not turn
//! by themselves; these say it once instead of a pair of `.when(is_rtl())`.
use gpui::{Length, Pixels, Styled};

use super::is_rtl;

pub trait Side: Styled + Sized {
    /// Children of a column stand on the start side
    fn items_on_start(self) -> Self {
        if is_rtl() {
            self.items_end()
        } else {
            self.items_start()
        }
    }
    /// This child of a column stands on the start side
    fn self_on_start(self) -> Self {
        if is_rtl() {
            self.self_end()
        } else {
            self.self_start()
        }
    }
    /// A row or the track of a bar: its first child begins at the start side
    fn from_start(self) -> Self {
        if is_rtl() {
            self.flex().flex_row_reverse()
        } else {
            self.flex()
        }
    }
    fn space_start(self, by: Pixels) -> Self {
        if is_rtl() { self.mr(by) } else { self.ml(by) }
    }
    fn at_start_edge(self, by: impl Into<Length> + Clone + std::fmt::Debug) -> Self {
        if is_rtl() {
            self.right(by)
        } else {
            self.left(by)
        }
    }
    fn at_end_edge(self, by: impl Into<Length> + Clone + std::fmt::Debug) -> Self {
        if is_rtl() {
            self.left(by)
        } else {
            self.right(by)
        }
    }
    /// The line and space of a quote
    fn quote_line(self, space: Pixels) -> Self {
        if is_rtl() {
            self.pr(space).border_r_2()
        } else {
            self.pl(space).border_l_2()
        }
    }
}
impl<T: Styled> Side for T {}

/// The side every line of a person's own words starts on, for
/// [`crate::ui::bidi_text::BidiText::align`]: the interface's, whatever
/// language they wrote in
pub fn of_text() -> Option<zrzur_bidi::Direction> {
    Some(if is_rtl() {
        zrzur_bidi::Direction::Rtl
    } else {
        zrzur_bidi::Direction::Ltr
    })
}

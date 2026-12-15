//! (lane setx) One door for text direction, app-wide.
//!
//! GPUI wraps a paragraph in reading order but shapes every line with a
//! left-to-right base. In Arabic that put the full stop at the left end,
//! a Latin brand ("Zrzur Voice") at the wrong end of its sentence, and
//! dates ("14 ديسمبر 2026") in the wrong order. The web gets this from
//! `dir="rtl"` on the page and `dir="auto"` on user text.
//!
//! - [`says`]: a sentence of the interface (a translation). In Arabic it
//!   reads right to left: one script only, it keeps the cheap string (with
//!   RIGHT-TO-LEFT MARKs at both ends, so truncation still works); mixed
//!   with Latin words, it is laid out by [`BidiText`] with a right-to-left
//!   base. In the other languages it is drawn as it is, unless it is
//!   Arabic text (then it reads right to left as well).
//! - [`auto`]: text people wrote (names, descriptions, topics): its own
//!   first strong letter picks the direction, like `dir="auto"`.
//! - [`line`]: the string form of [`says`] for one-line places that take a
//!   string (dates, titles in a `truncate()`): RLMs only.

use gpui::{AnyElement, ElementId, IntoElement, SharedString};
use zrzur_bidi::{BaseDirection, Direction, first_strong_direction};

use super::bidi_text::BidiText;
use super::is_rtl;

const RLM: char = '\u{200F}';

/// A stable id from the text, so the laid-out lines are kept between frames.
fn id_of(s: &str) -> ElementId {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    ElementId::NamedInteger("dir-text".into(), h.finish())
}

/// Letters of both directions in one text.
fn mixed(s: &str) -> bool {
    has_rtl(s) && zrzur_bidi::has_letter_of(s, Direction::Ltr)
}

fn has_rtl(s: &str) -> bool {
    zrzur_bidi::has_letter_of(s, Direction::Rtl)
}

/// RLMs around a text that reads right to left; anything else unchanged.
pub fn line(s: impl AsRef<str>) -> SharedString {
    let s = s.as_ref();
    if s.is_empty() || s.starts_with(RLM) {
        return SharedString::from(s.to_owned());
    }
    let rtl = match first_strong_direction(s) {
        Some(d) => d.is_rtl() || (is_rtl() && has_rtl(s)),
        // numbers and times alone: joined into ranges ("14:00–15:00"),
        // marks around each piece would swap them
        None => false,
    };
    if rtl { format!("{RLM}{s}{RLM}").into() } else { SharedString::from(s.to_owned()) }
}

/// One line people wrote (a topic, a status), still a string: RLMs only
/// when its first strong letter is right to left, like `dir="auto"`.
pub fn auto_line(s: impl AsRef<str>) -> SharedString {
    let s = s.as_ref();
    if first_strong_direction(s).is_some_and(|d| d.is_rtl()) && !s.starts_with(RLM) {
        format!("{RLM}{s}{RLM}").into()
    } else {
        SharedString::from(s.to_owned())
    }
}

/// A sentence of the interface, in the interface's direction.
pub fn says(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if is_rtl() && mixed(s) {
        return BidiText::new(id_of(s), s.to_owned()).base(BaseDirection::Fixed(Direction::Rtl)).into_any_element();
    }
    line(s).into_any_element()
}

/// Text people wrote: the direction of its own first strong letter.
pub fn auto(s: impl AsRef<str>) -> AnyElement {
    let s = s.as_ref();
    if !has_rtl(s) {
        return SharedString::from(s.to_owned()).into_any_element();
    }
    if !mixed(s) && !s.contains('\n') {
        return line(s).into_any_element();
    }
    let fallback = if is_rtl() { Direction::Rtl } else { Direction::Ltr };
    BidiText::new(id_of(s), s.to_owned()).base(BaseDirection::Auto { fallback }).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_needs_both() {
        assert!(mixed("الدردشة في Zrzur Voice"));
        assert!(!mixed("مرحبا 2026."));
        assert!(!mixed("Hello."));
    }
}

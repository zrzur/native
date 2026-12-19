//! zrzur-bidi: right-to-left text for the native client, as pure logic.
//!
//! GPUI has no paragraph direction (zed issue #31102): it wraps the logical
//! string and lays every visual line out left to right, so a wrapped mixed
//! Arabic/Latin paragraph puts a Latin word at the wrong end of a line. This
//! crate does the parts GPUI lacks, without depending on it:
//!
//! - [`direction_of`], [`first_strong_direction`], [`block_direction`] and
//!   [`isolate`]: direction from content, exactly as the web client decides
//!   it (`textDirection`, `rehypeBlockDirection`, `isolate`).
//! - [`layout_paragraph`]: breaks a paragraph into lines at UAX #14
//!   opportunities with widths from a caller's measurer, then reorders every
//!   line with UAX #9 into visual [`Run`]s that the UI paints left to right.
//! - Carets: [`Caret`] with [`Affinity`], visual movement, hit-testing and
//!   selection spans per [`Line`], and grapheme/atom-aware
//!   [`next_boundary`]/[`prev_boundary`] for Delete and Backspace.
//!
//! All offsets are byte offsets into the paragraph text.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod caret;
mod direction;
mod layout;

pub use caret::{Affinity, Caret, Movement, PositionedCluster, next_boundary, prev_boundary};
pub use direction::{
    Direction, FSI, LRI, PDI, RLI, block_direction, direction_of, first_strong_direction,
    has_letter_of, is_rtl_letter, isolate, isolated_for_shaping,
};
pub use layout::{
    BaseDirection, Cluster, LayoutOptions, Line, ParagraphLayout, Run, command_bidi_info,
    command_slashes, layout_paragraph,
};

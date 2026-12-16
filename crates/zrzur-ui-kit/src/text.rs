//! `components/design/Text.tsx`: the `typography` scale (class × size) and
//! `<Text>`. rem is 16px as in the browser.

use gpui::{App, Div, FontWeight, Hsla, ParentElement, SharedString, Styled, div, px};

use super::weight;

/// `typography({ class, size })`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Typo {
    DisplayLarge,
    DisplayMedium,
    DisplaySmall,
    HeadlineLarge,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    #[default]
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
    /// `_messages`: 400 at the message size (15 by default)
    Messages,
    /// `_status`: 400, 12px
    Status,
}

/// (font size, line height, letter spacing, weight) in px.
pub fn metrics(t: Typo) -> (f32, f32, f32, u16) {
    use Typo::*;
    match t {
        DisplayLarge => (57., 64., 0., 400),
        DisplayMedium => (45., 52., 0., 400),
        DisplaySmall => (36., 44., 0., 400),
        HeadlineLarge => (32., 40., 0., 400),
        HeadlineMedium => (28., 36., 0., 400),
        HeadlineSmall => (24., 32., 0., 400),
        TitleLarge => (22., 28., 0., 550),
        TitleMedium => (16., 24., 0.15, 550),
        TitleSmall => (14., 20., 0.1, 550),
        BodyLarge => (16., 24., 0.15, 400),
        BodyMedium => (15., 22.4, 0.16, 400),
        BodySmall => (12., 16., 0.4, 400),
        LabelLarge => (14., 20., 0.1, 500),
        LabelMedium => (12., 16., 0.5, 500),
        LabelSmall => (11., 14., 0.5, 500),
        Messages => (15., 22.4, 0.16, 400),
        Status => (12., 16., 0.4, 400),
    }
}

/// Apply a typography class to an element.
pub fn apply<E: Styled>(e: E, t: Typo) -> E {
    let (size, line, _spacing, w) = metrics(t);
    e.text_size(px(size))
        .line_height(px(line))
        .font_weight(weight(w))
}

/// `<Text class size>`: a span of text in the given colour.
pub fn text(t: Typo, s: impl Into<SharedString>, color: Hsla) -> Div {
    apply(div(), t).text_color(color).child(s.into())
}

/// `<Text>` in the primary text colour.
pub fn body(s: impl Into<SharedString>, cx: &App) -> Div {
    text(Typo::BodyMedium, s, super::tokens(cx).fg_primary)
}

pub const SEMIBOLD_550: FontWeight = FontWeight(550.);

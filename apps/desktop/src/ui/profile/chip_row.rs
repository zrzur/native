//! `ProfileChipRow`: chips on one row, never a second one. What does not
//! fit folds behind "+N more" on that same row, which opens the rest in
//! place (the row then wraps). Links and roles both draw through this.

use std::rc::Rc;

use gpui::{
    App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

/// `GAP`
pub const GAP: f32 = 8.;
/// `MORE_WIDTH`: room the +N more chip takes in any language
const MORE_WIDTH: f32 = 80.;

/// How a chip row is laid out: the room it has, whether it is open, and
/// what "+N more" does
#[derive(Clone)]
pub struct Fit {
    pub room: f32,
    pub open: bool,
    pub on_more: Rc<dyn Fn(&mut App)>,
}

/// `measure`: how many chips stay on the row, or `None` when all fit
pub fn fits(widths: &[f32], room: f32) -> Option<usize> {
    let total = widths.iter().map(|w| w + GAP).sum::<f32>() - GAP;
    if widths.is_empty() || total <= room {
        return None;
    }
    let (mut used, mut count) = (0., 0);
    for w in widths {
        if used + w + GAP + MORE_WIDTH > room {
            break;
        }
        used += w + GAP;
        count += 1;
    }
    Some(count.max(1))
}

/// The width of a chip's words at 12 px
pub fn text_width(window: &Window, text: &str, weight: FontWeight) -> f32 {
    let mut font = window.text_style().font();
    font.weight = weight;
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.replace('\n', " ")),
        px(12.),
        &[run],
        None,
    );
    f32::from(line.width)
}

/// The "+N more" chip
pub fn more(id: &'static str, hidden: usize, on_more: Rc<dyn Fn(&mut App)>) -> gpui::AnyElement {
    super::sections::chip()
        .id(id)
        .cursor_pointer()
        .hover(|d| d.bg(super::tone::nav_hover()))
        .on_click(move |_, _, cx| on_more(cx))
        .child(div().child(crate::ui::dir_text::says_line(crate::ui::tf(
            "+{0} more",
            &[zrzur_i18n::Arg::Int(hidden as i64)],
        ))))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_what_does_not_fit() {
        assert_eq!(fits(&[50., 50.], 200.), None);
        assert_eq!(fits(&[100., 100., 100.], 300.), Some(2)); // 100+8+100+8 and the 80 "+N more" fit 300
        assert_eq!(fits(&[60., 60., 60., 60., 60.], 300.), Some(3));
        assert_eq!(fits(&[400.], 300.), Some(1));
    }
}

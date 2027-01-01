//! (G-043) "Couldn't load messages." with "Try again", as the web's
//! `Messages.tsx` `LoadFailure`: in the list where older messages failed to
//! load, and floating above the message box when the first page failed
//! (the list kept its grey placeholders and nothing said why).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder, px,
};
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::chat::tokens;
use crate::ui::kit::{Button, ButtonSize, ButtonVariant};

/// Which page failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// the first page (the channel shows nothing yet)
    Initial,
    /// a page of older messages
    Older,
}

thread_local! {
    static FAILED: std::cell::RefCell<HashMap<String, Side>> = Default::default();
}

/// A page of `channel` failed to load.
pub fn set(channel: &str, side: Side) {
    FAILED.with(|f| f.borrow_mut().insert(channel.to_owned(), side));
}

/// A page of `channel` arrived (or a retry starts).
pub fn clear(channel: &str) {
    FAILED.with(|f| f.borrow_mut().remove(channel));
}

/// The failed page of `channel`, if any.
pub fn get(channel: &str) -> Option<Side> {
    FAILED.with(|f| f.borrow().get(channel).copied())
}

/// `controller.retry()`: the failed page again.
pub fn retry(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let Some(side) = get(channel) else { return };
    clear(channel);
    let channel = channel.to_owned();
    state.update(cx, |s, cx| {
        match side {
            Side::Initial => s.load_messages(channel, cx),
            Side::Older => s.load_older(channel, cx),
        }
        cx.notify();
    });
}

/// `LoadFailure`: the words and "Try again", centred and wrapping, 13/20;
/// `floating` above the message box on the popover surface.
pub fn element(state: &Entity<AppState>, channel: &str, floating: bool) -> AnyElement {
    let (st, ch) = (state.clone(), channel.to_owned());
    crate::ui::kit::hrow()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .min_h(px(56.))
        .py(px(8.))
        .px(px(16.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(crate::ui::frame::tok::fg_secondary())
        .when(floating, |d| {
            d.mx(px(16.))
                .mb(px(12.))
                .rounded(px(10.))
                .text_color(crate::ui::frame::tok::fg_primary())
                .bg(tokens::popover_bg())
                .border_1()
                .border_color(tokens::popover_border())
        })
        .child(div().child(t("Couldn't load messages.").into_owned()))
        .child(
            Button::new(SharedString::from(format!("history-retry:{channel}")))
                .label(t("Try again").into_owned())
                .variant(ButtonVariant::Text)
                .size(ButtonSize::Sm)
                .on_click(move |_, _, cx| retry(&st, &ch, cx)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_kept_until_cleared() {
        assert_eq!(get("c1"), None);
        set("c1", Side::Older);
        assert_eq!(get("c1"), Some(Side::Older));
        set("c1", Side::Initial);
        assert_eq!(get("c1"), Some(Side::Initial));
        clear("c1");
        assert_eq!(get("c1"), None);
    }
}

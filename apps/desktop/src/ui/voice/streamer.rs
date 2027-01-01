//! Streamer mode's sign: an eye in the title bar, beside the window's own
//! buttons. Only there while the mode is on (Maher 2026-12-24): crossed out
//! in the accent colour, and pressing it turns the mode off. Its tooltip says whether viewers
//! see this window now (`ui/stream_privacy.rs`).

use gpui::prelude::*;
use gpui::{AnyElement, Window};
use zrzur_i18n::t;

use super::tok;
use crate::ui::stream_privacy::{self as privacy, Sign, Viewers};
use crate::ui::voice_switch::{Action, hint};

/// Is streamer mode on now?
pub fn on() -> bool {
    crate::logic::stores().lock().settings.streamer_mode()
}

pub fn button(window: &Window) -> AnyElement {
    let on = on();
    let (says, colour) = match privacy::sign(window) {
        _ if !on => (
            if privacy::choice().viewers == Viewers::Nothing {
                t("Streamer mode: hide Zrzur from viewers")
            } else {
                t("Streamer mode: viewers do not see what is private")
            },
            tok::fg_secondary(),
        ),
        Sign::Out => (
            t("Viewers do not see this window. Press to turn streamer mode off."),
            tok::accent(),
        ),
        Sign::Seen => (
            t("Viewers see this page. Private pages stay hidden. Press to turn streamer mode off."),
            tok::accent(),
        ),
        Sign::Bare => (
            t(
                "This window cannot be hidden here: viewers see its pages. Press to turn streamer mode off.",
            ),
            tok::status_warning(),
        ),
    };
    crate::ui::frame::title_tool(
        "title-streamer",
        if on { "eye-slash" } else { "eye" },
        colour,
        if on { colour } else { tok::fg_primary() },
    )
    .tooltip(crate::ui::kit::tooltip::tooltip(hint(
        says.into_owned(),
        Action::Hide,
    )))
    .on_click(|_, _, cx| privacy::toggle(cx))
    .into_any_element()
}

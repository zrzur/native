//! Streamer mode's sign: an eye in the title bar, beside the window's own
//! buttons, always in the same place so nothing moves. Crossed out in the
//! accent colour while the mode is on; pressing it turns the mode on or off
//! (Maher 2026-12-23: it covers nothing). Its tooltip says whether viewers
//! see this window now (`ui/stream_privacy.rs`).

use gpui::prelude::*;
use gpui::{AnyElement, Window, px};
use zrzur_i18n::t;

use super::tok;
use crate::ui::frame::icon;
use crate::ui::stream_privacy::{self as privacy, Sign};
use crate::ui::voice_switch::{Action, hint};

/// Is streamer mode on now?
pub fn on() -> bool {
    crate::logic::stores().lock().settings.streamer_mode()
}

pub fn button(window: &Window) -> AnyElement {
    let on = on();
    let (says, colour) = match privacy::sign(window) {
        _ if !on => (t("Streamer mode: viewers do not see what is private"), tok::fg_secondary()),
        Sign::Out => (t("Viewers do not see this window. Press to turn streamer mode off."), tok::accent()),
        Sign::Seen => (t("Viewers see this page. Private pages stay hidden. Press to turn streamer mode off."), tok::accent()),
        Sign::Bare => (t("This window cannot be hidden here: viewers see its pages. Press to turn streamer mode off."), tok::status_warning()),
    };
    crate::ui::kit::hrow()
        .id("title-streamer")
        .flex_none()
        .size(px(26.))
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(colour)
        .hover(move |d| d.bg(tok::nav_hover()).text_color(if on { colour } else { tok::fg_primary() }))
        .active(|d| d.opacity(0.85))
        .child(icon(if on { "eye-slash" } else { "eye" }, 16.))
        .tooltip(crate::ui::kit::tooltip::tooltip(hint(says.into_owned(), Action::Hide)))
        .on_click(|_, _, cx| privacy::toggle(cx))
        .into_any_element()
}

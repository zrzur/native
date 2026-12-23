//! The small sign at the top while streamer mode is on (the web's
//! `components/app/interface/StreamerIndicator.tsx`). Pressing it turns the
//! mode off. It sits above every layer (dialogs and settings too): the sign
//! must always be seen.

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, deferred, div,
    px,
};
use zrzur_i18n::t;

use super::{icon, tok};

/// Is streamer mode on now?
pub fn on() -> bool {
    crate::logic::stores().lock().settings.streamer_mode()
}

/// The pill, or nothing while the mode is off. Put it last in the window
/// root (it draws above everything).
pub fn render(_cx: &App) -> Option<AnyElement> {
    on().then(|| pill(t("Streamer mode").into_owned(), t("Streamer mode is on. Press to turn it off.").into_owned(), tok::accent()))
}

/// [`render`], saying whether viewers see this window now
/// (ui/stream_privacy.rs). It names nothing private: viewers may read it.
pub fn render_in(window: &Window) -> Option<AnyElement> {
    use crate::ui::stream_privacy::{Sign, sign};
    if !on() {
        return None;
    }
    let (text, line, colour) = match sign(window) {
        Sign::Out => (t("Hidden from viewers"), t("Viewers do not see this window. Press to turn streamer mode off."), tok::accent()),
        Sign::Seen => (t("Streamer mode"), t("Viewers see this page. Private pages stay hidden. Press to turn streamer mode off."), tok::accent()),
        Sign::Bare => (t("Streamer mode: names only"), t("This window cannot be hidden here: viewers see its pages. Press to turn streamer mode off."), tok::status_warning()),
    };
    Some(pill(text.into_owned(), line.into_owned(), colour))
}

fn pill(text: String, label: String, colour: gpui::Hsla) -> AnyElement {
    let pill = crate::ui::kit::hrow()
        .id("streamer-indicator")
        .min_h(px(32.))
        .px(px(12.))
        .gap(px(8.))
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(colour)
        .bg(tok::bg_raised())
        .text_color(tok::fg_primary())
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .shadow_md()
        .child(icon("eye-slash", 16., colour))
        .child(text)
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(|_, _, cx| {
            if on() {
                crate::ui::stream_privacy::toggle(cx);
            }
        });
    // fixed at the top, centred, the same in both directions
    deferred(div().absolute().top(px(4.)).left_0().right_0().flex().justify_center().child(pill))
        .with_priority(2000)
        .into_any_element()
}

//! The small sign at the top while streamer mode is on (the web's
//! `components/app/interface/StreamerIndicator.tsx`). Pressing it turns the
//! mode off. It sits above every layer (dialogs and settings too): the sign
//! must always be seen.

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, deferred, div,
    px,
};
use gpui_component::{h_flex};
use zrzur_i18n::t;

use super::{icon, tok};

/// Is streamer mode on now?
pub fn on() -> bool {
    crate::logic::stores().lock().settings.streamer_mode()
}

/// The pill, or nothing while the mode is off. Put it last in the window
/// root (it draws above everything).
pub fn render(_cx: &App) -> Option<AnyElement> {
    if !on() {
        return None;
    }
    let label = t("Streamer mode is on. Press to turn it off.").into_owned();
    let pill = h_flex()
        .id("streamer-indicator")
        .min_h(px(32.))
        .px(px(12.))
        .gap(px(8.))
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(tok::accent())
        .bg(tok::bg_raised())
        .text_color(tok::fg_primary())
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .shadow_md()
        .child(icon("eye-slash", 16., tok::accent()))
        .child(t("Streamer mode").into_owned())
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(|_, _, cx| {
            crate::logic::stores().lock().update("settings", |s| s.settings.set_streamer_mode(false));
            cx.refresh_windows();
        });
    // fixed at the top, centred, the same in both directions
    Some(
        deferred(div().absolute().top(px(4.)).left_0().right_0().flex().justify_center().child(pill))
            .with_priority(2000)
            .into_any_element(),
    )
}

//! Notifications, ported from the web's
//! `settings/user/notifications/Notifications.tsx` (Alerts; as the desktop
//! app: no push row, the desktop wording) and `notifications/Sounds.tsx`
//! (Alert sounds: [icon] [label] … [preview] [switch]).

use gpui::{StatefulInteractiveElement, Context, IntoElement, ParentElement, Render, SharedString, Window};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Variant, row, row_button, section, toggle};
use crate::ui::colors;

pub struct NotificationsPage;

impl NotificationsPage {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for NotificationsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let on = crate::notify::enabled();
        let page = cx.entity();
        let page2 = cx.entity();
        let alerts = section(t("Alerts"))
            .row(
                row("nt-desktop", t("Desktop notifications"))
                    .icon(L::Bell)
                    .description(t("Show notifications while the app is open or in the background."))
                    .on_click(move |_, cx| {
                        crate::notify::set_enabled(!crate::notify::enabled());
                        page.update(cx, |_, cx| cx.notify());
                    })
                    .control(toggle(&p, "nt-desktop-t", on, move |v, _, cx| {
                        crate::notify::set_enabled(v);
                        page2.update(cx, |_, cx| cx.notify());
                    })),
            )
            .row(
                row("nt-test", t("Test notification")).icon(L::Send).description(t("Send one to this device now.")).control(
                    row_button(&p, "nt-test-send", t("Send"), Variant::Tonal)
                        .on_click(|_, _, _| crate::notify::show("Zrzur".into(), t("Test notification sent.").into_owned())),
                ),
            );
        parts::page().child(alerts.render(&p))
    }
}

/// `Sounds`: the alert sounds in three sections. Sounds are not played by
/// the native client yet: the switches show the web's defaults (on).
pub fn sounds(p: &crate::theme::Palette) -> gpui::Div {
    let entry = |key: &'static str, icon: L, label: &str| {
        row(SharedString::from(format!("snd-{key}")), t(label))
            .icon(icon)
            .secondary(parts::toolbar_button(p, SharedString::from(format!("snd-{key}-play")), L::Play, 16.))
            .control(toggle(p, SharedString::from(format!("snd-{key}-t")), true, |_, _, _| {}))
    };
    parts::page()
        .child(section(t("Message sounds")).row(entry("message", L::MessageCircleMore, "Message received")).render(p))
        .child(
            section(t("Voice and call sounds"))
                .row(entry("mute", L::MicOff, "Mute"))
                .row(entry("unmute", L::Mic, "Unmute"))
                .row(entry("deafen", L::HeadphoneOff, "Deafen"))
                .row(entry("undeafen", L::Headphones, "Undeafen"))
                .row(entry("join", L::UserPlus, "User joined call"))
                .row(entry("leave", L::UserMinus, "User left call"))
                .render(p),
        )
        .child(
            section(t("Stream sounds"))
                .row(entry("stream-start", L::MonitorUp, "Stream started"))
                .row(entry("stream-end", L::Monitor, "Stream ended"))
                .render(p),
        )
}

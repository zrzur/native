//! Notifications, ported from the web's
//! `settings/user/notifications/Notifications.tsx` (Alerts; as the desktop
//! app: no push row, the desktop wording) and `notifications/Sounds.tsx`
//! (Alert sounds: [icon] [label] … [preview] [switch]).

use gpui::{
    Context, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Window,
};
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
                    .description(t(
                        "Show notifications while the app is open or in the background.",
                    ))
                    .on_click(move |_, cx| {
                        crate::notify::set_enabled(!crate::notify::enabled());
                        page.update(cx, |_, cx| cx.notify());
                    })
                    .control(toggle(&p, "nt-desktop-t", on, move |v, _, cx| {
                        crate::notify::set_enabled(v);
                        page2.update(cx, |_, cx| cx.notify());
                    })),
            )
            .row({
                // (privacy lane) off: a notification says only who wrote
                let content = crate::notify::show_content();
                let (pg, pg2) = (cx.entity(), cx.entity());
                row("nt-content", t("Message content"))
                    .icon(L::MessageSquareText)
                    .description(t("Shows what the message says. Off, only who wrote."))
                    .on_click(move |_, cx| {
                        crate::notify::set_show_content(!crate::notify::show_content());
                        pg.update(cx, |_, cx| cx.notify());
                    })
                    .control(toggle(&p, "nt-content-t", content, move |v, _, cx| {
                        crate::notify::set_show_content(v);
                        pg2.update(cx, |_, cx| cx.notify());
                    }))
            })
            .row(
                row("nt-test", t("Test notification"))
                    .icon(L::Send)
                    .description(t("Send one to this device now."))
                    .control(
                        row_button(&p, "nt-test-send", t("Send"), Variant::Tonal).on_click(
                            |_, _, _| {
                                crate::notify::show(
                                    "Zrzur".into(),
                                    t("Test notification sent.").into_owned(),
                                )
                            },
                        ),
                    ),
            );
        parts::page().child(alerts.render(&p))
    }
}

/// `Sounds`: the alert sounds in three sections, each switch the `sounds`
/// store (`logic/sounds.rs` never plays one switched off); the play button
/// is `preview` (plays even when off). (lane toggles)
pub fn sounds(p: &crate::theme::Palette) -> gpui::Div {
    use zrzur_logic::state::sounds::SoundKey;
    let entry = |key: &'static str, icon: L, label: &str| {
        let sound = match key {
            "message" => SoundKey::Message,
            "mute" => SoundKey::Mute,
            "unmute" => SoundKey::Unmute,
            "deafen" => SoundKey::Deafen,
            "undeafen" => SoundKey::Undeafen,
            "join" => SoundKey::UserJoinVoice,
            "leave" => SoundKey::UserLeaveVoice,
            "stream-start" => SoundKey::StreamStart,
            _ => SoundKey::StreamEnd,
        };
        let on = crate::logic::stores().lock().sounds.enabled(sound);
        let flip = move |cx: &mut gpui::App| {
            crate::logic::stores().lock().update("sounds", |s| {
                s.sounds.toggle(sound);
            });
            cx.refresh_windows();
        };
        row(SharedString::from(format!("snd-{key}")), t(label))
            .icon(icon)
            .on_click(move |_, cx| flip(cx))
            .secondary(
                parts::toolbar_button(
                    p,
                    SharedString::from(format!("snd-{key}-play")),
                    L::Play,
                    16.,
                )
                .tooltip({
                    // `previewLabel`
                    let tip = zrzur_i18n::t_args(
                        "Preview: {0}",
                        &[("0", crate::ui::arg(t(label).into_owned()))],
                    );
                    move |w, cx| crate::ui::kit::tooltip::tooltip(tip.clone())(w, cx)
                })
                .on_click(move |_, _, cx| {
                    crate::logic::sounds::preview(sound, cx);
                }),
            )
            .control(toggle(
                p,
                SharedString::from(format!("snd-{key}-t")),
                on,
                move |_, _, cx| flip(cx),
            ))
    };
    parts::page()
        .child(
            section(t("Message sounds"))
                .row(entry("message", L::MessageCircleMore, "Message received"))
                .render(p),
        )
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

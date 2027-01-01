//! (lane setx) Voice & Video → Screen share (`screen`), ported from the
//! web's `settings/user/voice/ScreenShareOptions.tsx`: the quality you
//! usually share in (what your account allows, from
//! `GET /billing/entitlements` like the native picker), what you share,
//! sound and "Ask every time". Saved in [`super::voice_prefs`].
//!
//! Native backend: the qualities are the native picker's own
//! (`zrzur_voice::screen::Limit::offered`); the choices are the picker's
//! saved ones (`voice_dialogs::screen_share_saved`), so the picker starts
//! with them, "Share sound" is the picker's "Share audio" (WASAPI process
//! loopback, `zrzur_voice::loopback`), and with "Ask every time" off the
//! share button starts sharing the main screen at once (`ui/voice/screen.rs`
//! `toggle`).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{Context, Entity, IntoElement, ParentElement, Render, Window};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;
use zrzur_voice::screen::Limit;

use super::parts::{self, row, section, select};
use super::setx_kit::tx;
use super::voice_prefs::{self, quality_name, resolve_quality};
use crate::state::AppState;
use crate::ui::colors;

pub struct ScreenSharePage {
    offered: Vec<Limit>,
}

impl ScreenSharePage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let api = state.read(cx).api.clone();
        cx.spawn(async move |this, cx| {
            let limit = crate::voice::share_limit(api).await;
            let _ = this.update(cx, |p, cx| {
                p.offered = limit.offered();
                cx.notify();
            });
        })
        .detach();
        crate::ui::modals::plus::ensure(&state, cx);
        Self {
            offered: Limit::BASIC.offered(),
        }
    }
}

/// `qualityName`: "1080p · 60 FPS" from a plan's limits.
fn plan_quality(limits: &Value) -> Option<String> {
    let h = limits
        .get("video_resolution")?
        .as_array()?
        .get(1)?
        .as_u64()?;
    let fps = limits
        .get("video_framerate")
        .and_then(Value::as_u64)
        .unwrap_or(30);
    Some(format!("{h}p · {fps} FPS"))
}

impl Render for ScreenSharePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let prefs = voice_prefs::get();
        let view = cx.entity().downgrade();
        let best = self.offered.first().map(|q| q.label()).unwrap_or_default();
        let shown =
            resolve_quality(&self.offered, &prefs.screen_share_quality).unwrap_or(Limit::BASIC);
        let plans = crate::ui::modals::plus::plans(cx)
            .and_then(|p| serde_json::to_value(p).ok())
            .unwrap_or(Value::Null);
        let free = plan_quality(&plans["free"]);
        let feather = plan_quality(&plans["plus"]);
        let description = if crate::ui::modals::plus::plus_active(cx) {
            tx("With Feather: up to {0}.", &[&best])
        } else if let (true, Some(f), Some(fe)) = (
            crate::ui::modals::plus::billing_available(cx),
            free.as_ref(),
            feather.as_ref(),
        ) && f != fe
        {
            tx("Up to {0}. With Feather: {1}.", &[f, fe])
        } else {
            tx("Up to {0}.", &[&best])
        };

        let offered = self.offered.clone();
        let quality = {
            let view = view.clone();
            select(
                &p,
                "ss-quality-s",
                shown.label(),
                280.,
                move |mut menu, _, _| {
                    for q in offered.iter().rev() {
                        let (name, v) = (quality_name(*q), view.clone());
                        menu = menu.item(SelectItem::new(q.label()).checked(*q == shown).on_click(
                            move |_, _, cx| {
                                let name = name.clone();
                                voice_prefs::update(|p| p.screen_share_quality = name);
                                let _ = v.update(cx, |_, cx| cx.notify());
                            },
                        ));
                    }
                    menu
                },
            )
        };
        let content_label = if prefs.screen_share_content == "detail" {
            t("Text and slides")
        } else {
            t("Video and games")
        };
        let current = prefs.screen_share_content.clone();
        let content = {
            let view = view.clone();
            select(
                &p,
                "ss-content-s",
                content_label,
                280.,
                move |mut menu, _, _| {
                    for (value, label) in [
                        ("detail", t("Text and slides")),
                        ("motion", t("Video and games")),
                    ] {
                        let v = view.clone();
                        menu = menu.item(
                            SelectItem::new(label.into_owned())
                                .checked(current == value)
                                .on_click(move |_, _, cx| {
                                    voice_prefs::update(|p| {
                                        p.screen_share_content = value.to_owned()
                                    });
                                    let _ = v.update(cx, |_, cx| cx.notify());
                                }),
                        );
                    }
                    menu
                },
            )
        };
        let flip = |f: fn(&mut voice_prefs::VoicePrefs)| {
            let view = view.clone();
            move |_: bool, _: &mut Window, cx: &mut gpui::App| {
                voice_prefs::update(f);
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        };
        let flip_row = |f: fn(&mut voice_prefs::VoicePrefs)| {
            let view = view.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                voice_prefs::update(f);
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        };
        let audio = |p: &mut voice_prefs::VoicePrefs| p.screen_share_audio = !p.screen_share_audio;
        let ask = |p: &mut voice_prefs::VoicePrefs| {
            p.screen_share_quality_ask = !p.screen_share_quality_ask
        };
        let sec = section("")
            .row(
                row("ss-quality", t("Stream quality"))
                    .icon(L::MonitorUp)
                    .description(description)
                    .control(quality),
            )
            .row(
                row("ss-content", t("What you usually share"))
                    .icon(L::Monitor)
                    .description(t("Sharper text, or smoother movement."))
                    .control(content),
            )
            .row(
                row("ss-audio", t("Share sound"))
                    .icon(L::Volume2)
                    .description(t("Others hear what plays on your computer."))
                    .on_click(flip_row(audio))
                    .control(parts::toggle(
                        &p,
                        "ss-audio-t",
                        prefs.screen_share_audio,
                        flip(audio),
                    )),
            )
            .row(
                row("ss-ask", t("Ask every time"))
                    .icon(L::CircleQuestionMark)
                    .description(t("Choose these before each share."))
                    .on_click(flip_row(ask))
                    .control(parts::toggle(
                        &p,
                        "ss-ask-t",
                        prefs.screen_share_quality_ask,
                        flip(ask),
                    )),
            );
        parts::page().child(sec.render(&p))
    }
}

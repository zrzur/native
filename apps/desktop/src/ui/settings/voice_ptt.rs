//! (lane setx) `settings/user/voice/PushToTalkOptions.tsx`: Input mode
//! (voice activity / push to talk) and, with push to talk, the key that is
//! held. The key is chosen on Keys in games ("Push to talk"); without one
//! there, the push-to-talk key of Keybinds is used, as the web's
//! `activeBinds` does. The microphone follows the mode through
//! [`super::voice_live`].

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{App, ParentElement, StatefulInteractiveElement, Styled, div, px};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Row, Variant, hrow, row, select};
use super::voice_prefs;
use crate::state::{AppState, SettingsTarget};
use crate::theme::Palette;

/// The Talking rows: Input mode, then the push-to-talk key or (voice
/// activity) the input sensitivity.
pub fn rows(p: &Palette, state: &gpui::Entity<AppState>, cx: &App) -> Vec<Row> {
    let prefs = voice_prefs::get();
    let ptt = prefs.input_mode == "ptt";
    let mode = row("vs-mode", t("Input mode"))
        .icon(L::Mic)
        .description(if ptt {
            t("Others hear you only while you hold the key.")
        } else {
            t("Your microphone sends whenever you speak.")
        })
        .control(select(
            p,
            "vs-mode-s",
            if ptt {
                t("Push to talk")
            } else {
                t("Voice activity")
            },
            280.,
            move |mut m, _, _| {
                for (value, label) in [("voice", t("Voice activity")), ("ptt", t("Push to talk"))] {
                    m = m.item(
                        SelectItem::new(label.into_owned())
                            .checked((value == "ptt") == ptt)
                            .on_click(move |_, _, cx| {
                                voice_prefs::update(|p| p.input_mode = value.into());
                                cx.refresh_windows();
                            }),
                    );
                }
                m
            },
        ));
    let mut out = vec![mode];
    if ptt {
        let key = super::voice_live::active_binds(&prefs, true)
            .into_iter()
            .find(|(a, _)| a == "talk")
            .map(|(_, b)| b);
        let shown = match &key {
            Some(b) => div()
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(parts::btn_border())
                .bg(p.card)
                .text_size(px(14.))
                .text_color(p.fg_primary)
                .child(
                    b.replace('+', " + ")
                        .replace("Key", "")
                        .replace("Digit", ""),
                ),
            None => div()
                .text_size(px(13.))
                .text_color(p.fg_muted)
                .child(t("No key").into_owned()),
        };
        let st = state.clone();
        out.push(
            row("vs-ptt-key", t("Push-to-talk key"))
                .icon(L::Keyboard)
                .control(hrow().items_center().gap(px(8.)).child(shown).child(
                    parts::button(p, "vs-ptt-change", t("Change key"), Variant::Tonal).on_click(
                        move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.open_settings(SettingsTarget::User("game-keys".into()), cx)
                            })
                        },
                    ),
                )),
        );
    } else {
        out.extend(super::voice_sensitivity::rows(p, cx, |cx: &mut App| {
            cx.refresh_windows()
        }));
    }
    out
}

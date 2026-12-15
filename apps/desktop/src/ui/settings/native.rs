//! Desktop, ported from the web's `settings/user/Native.tsx` with the rows
//! the native app can keep: Startup ("Open Zrzur when the computer
//! starts", `platform::autostart`), "More for the desktop app" (links to
//! the pages those settings live on) and About (the version).
//!
//! Left out until the native app has them (the web shows them only where
//! the desktop app supports them): "Start in the tray" and "Keep running
//! when the window is closed" (no tray icon yet), "Zrzur title bar" (the
//! native window always draws its own), the game overlay rows (no overlay),
//! "Spell check" and "Hardware acceleration" (GPUI has neither switch), and
//! the restart notice that only those two need.

use gpui::{Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, row, section, toggle};
use crate::state::{AppState, SettingsTarget};
use crate::ui::colors;

pub struct NativePage {
    state: Entity<AppState>,
    autostart: bool,
}

impl NativePage {
    pub fn new(state: Entity<AppState>, _cx: &mut Context<Self>) -> Self {
        Self { state, autostart: crate::platform::autostart::enabled() }
    }

    /// `toggleAutostart`: the switch shows what the system kept.
    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        self.autostart = crate::platform::autostart::set(!self.autostart);
        cx.notify();
    }

    fn go(&self, page: &'static str) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let st = self.state.clone();
        move |_, cx| st.update(cx, |s, cx| s.open_settings(SettingsTarget::User(page.into()), cx))
    }
}

impl Render for NativePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let page2 = cx.entity();
        let startup = section(t("Startup")).row(
            row("native-autostart", t("Open Zrzur when the computer starts"))
                .icon(L::Rocket)
                .description(t("Zrzur opens by itself after you sign in to your computer."))
                .on_click(move |_, cx| page.update(cx, |this, cx| this.toggle_autostart(cx)))
                .control(toggle(&p, "native-autostart-t", self.autostart, move |_, _, cx| {
                    page2.update(cx, |this, cx| this.toggle_autostart(cx))
                })),
        );
        let more = section(t("More for the desktop app"))
            .description(t("These live with the settings they belong to."))
            .row(
                row("native-game-keys", t("Keys in games"))
                    .icon(L::Keyboard)
                    .description(t("Mute, deafen and push to talk while a game is in front."))
                    .navigational()
                    .on_click(self.go("voice")),
            )
            .row(
                row("native-activity", t("Games and apps on this computer"))
                    .icon(L::Activity)
                    .description(t("Which games and apps Zrzur recognises and shares as your activity."))
                    .navigational()
                    .on_click(self.go("activity")),
            )
            .row(
                row("native-notifications", t("Desktop notifications"))
                    .icon(L::Bell)
                    .description(t("Notifications while Zrzur is open or in the tray."))
                    .navigational()
                    .on_click(self.go("notifications")),
            );
        // the version reads left to right in every language (`<bdi dir="ltr">`)
        let version = format!("{} \u{2066}{}\u{2069}", t("Version:"), env!("CARGO_PKG_VERSION"));
        let about = section(t("About")).row(row("native-about", t("Zrzur for Desktop")).icon(L::Monitor).description(version));
        parts::page()
            .child(startup.render(&p))
            .child(more.render(&p))
            .child(about.render(&p))
            .child(div().h_0())
    }
}

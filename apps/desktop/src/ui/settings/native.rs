//! Desktop, ported from the web's `settings/user/Native.tsx` (and the Tauri
//! app's settings behind it), each row backed by native code:
//! - the restart notice when the title bar changed (`desktop::relaunch`);
//! - Startup: "Open Zrzur when the computer starts" (`platform::autostart`),
//!   "Start in the tray" (`desktop::start_hidden`);
//! - Window: "Keep running when the window is closed" (`desktop::tray`
//!   hides the window on close), "Zrzur title bar" (main.rs picks the
//!   window's frame at start);
//! - Game overlay (`overlay::settings_rows`, Windows);
//! - "More for the desktop app" (links) and About (the version).
//!
//! - Typing and performance: "Spell check" (`ui/spellcheck.rs`, the
//!   Windows spell checker).
//!
//! Left out (the web shows it only where the desktop app supports it):
//! "Hardware acceleration" (GPUI always draws with Direct3D 11; there is no
//! software renderer to switch to).

use gpui::{Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement as _, Styled, Window, div};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Variant, row, section, toggle, untitled};
use crate::desktop::{self, DesktopConfig};
use crate::state::{AppState, SettingsTarget};
use crate::ui::colors;

pub struct NativePage {
    state: Entity<AppState>,
    autostart: bool,
    config: DesktopConfig,
}

impl NativePage {
    pub fn new(state: Entity<AppState>, _cx: &mut Context<Self>) -> Self {
        Self { state, autostart: crate::platform::autostart::enabled(), config: desktop::load() }
    }

    /// `toggleAutostart`: the switch shows what the system kept.
    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        self.autostart = crate::platform::autostart::set(!self.autostart);
        cx.notify();
    }

    /// `set()`: saved at once; the tray reads it at each close
    fn set(&mut self, f: impl FnOnce(&mut DesktopConfig), cx: &mut Context<Self>) {
        f(&mut self.config);
        desktop::save(&self.config);
        cx.notify();
    }

    fn go(&self, page: &'static str) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let st = self.state.clone();
        move |_, cx| st.update(cx, |s, cx| s.open_settings(SettingsTarget::User(page.into()), cx))
    }

    /// One setting with a switch (`SwitchRow`)
    fn switch(
        &self,
        p: &crate::theme::Palette,
        id: &'static str,
        icon: L,
        title: String,
        desc: String,
        on: bool,
        flip: fn(&mut DesktopConfig),
        cx: &mut Context<Self>,
    ) -> parts::Row {
        let page = cx.entity();
        let page2 = cx.entity();
        row(id, title)
            .icon(icon)
            .description(desc)
            .on_click(move |_, cx| page.update(cx, |this, cx| this.set(flip, cx)))
            .control(toggle(p, gpui::SharedString::from(format!("{id}-t")), on, move |_, _, cx| {
                page2.update(cx, |this, cx| this.set(flip, cx))
            }))
    }
}

impl Render for NativePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let page2 = cx.entity();

        // what the app started with: the title bar changes after a restart
        let needs_restart = self.config.custom_frame != desktop::started().custom_frame;
        let restart = untitled().row(
            row("native-restart", t("Restart Zrzur to apply your changes"))
                .icon(L::RotateCw)
                .description(t("The title bar and hardware acceleration change when Zrzur starts. A call you are in ends."))
                .control(parts::button(&p, "native-restart-b", t("Restart now"), Variant::Filled).on_click(|_, _, cx| desktop::relaunch(cx))),
        );

        let mut startup = section(t("Startup")).row(
            row("native-autostart", t("Open Zrzur when the computer starts"))
                .icon(L::Rocket)
                .description(t("Zrzur opens by itself after you sign in to your computer."))
                .on_click(move |_, cx| page.update(cx, |this, cx| this.toggle_autostart(cx)))
                .control(toggle(&p, "native-autostart-t", self.autostart, move |_, _, cx| {
                    page2.update(cx, |this, cx| this.toggle_autostart(cx))
                })),
        );
        if self.autostart {
            startup = startup.row(self.switch(
                &p,
                "native-start-tray",
                L::Minus,
                t("Start in the tray").into_owned(),
                t("Zrzur starts hidden. Open it from its icon next to the clock.").into_owned(),
                self.config.start_minimised_to_tray,
                |c| c.start_minimised_to_tray = !c.start_minimised_to_tray,
                cx,
            ));
        }
        let window = section(t("Window"))
            .row(self.switch(
                &p,
                "native-tray",
                L::Inbox,
                t("Keep running when the window is closed").into_owned(),
                t("Zrzur stays in the tray, so calls and notifications continue.").into_owned(),
                self.config.minimise_to_tray,
                |c| c.minimise_to_tray = !c.minimise_to_tray,
                cx,
            ))
            .row(self.switch(
                &p,
                "native-frame",
                L::AppWindow,
                t("Zrzur title bar").into_owned(),
                t("Zrzur draws its own title bar instead of the system's. Changes after a restart.").into_owned(),
                self.config.custom_frame,
                |c| c.custom_frame = !c.custom_frame,
                cx,
            ));

        // (lane select) the text fields' spell checker
        let typing = section(t("Typing and performance")).row(self.switch(
            &p,
            "native-spellcheck",
            L::CaseSensitive,
            t("Spell check").into_owned(),
            t("Marks misspelled words and suggests corrections as you type.").into_owned(),
            self.config.spellchecker,
            |c| {
                c.spellchecker = !c.spellchecker;
                crate::ui::spellcheck::set_enabled(c.spellchecker);
            },
            cx,
        ));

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
        // the game overlay's section (overlay/settings_rows.rs, Windows only)
        let overlay = crate::overlay::settings_rows::view(cx);
        let mut page = parts::page();
        if needs_restart {
            page = page.child(restart.render(&p));
        }
        page.child(startup.render(&p))
            .when_windows(|d| d.child(window.render(&p)))
            .children(overlay)
            .child(typing.render(&p))
            .child(more.render(&p))
            .child(about.render(&p))
            .child(div().h_0())
    }
}

/// The tray and the frame rows only where the native code exists (Windows)
trait WhenWindows: Sized {
    fn when_windows(self, f: impl FnOnce(Self) -> Self) -> Self {
        if cfg!(windows) { f(self) } else { self }
    }
}

impl WhenWindows for gpui::Div {}

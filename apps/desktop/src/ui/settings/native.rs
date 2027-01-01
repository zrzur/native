//! Desktop, ported from the web's `settings/user/Native.tsx` (and the Tauri
//! app's settings behind it), each row backed by native code:
//! - the restart notice when the title bar changed (`desktop::relaunch`);
//! - Startup: "Open Zrzur when the computer starts" (`platform::autostart`),
//!   "Start in the tray" (`desktop::start_hidden`);
//! - Window: "Keep running when the window is closed" (`desktop::tray`
//!   hides the window on close), "Zrzur title bar" (main.rs picks the
//!   window's frame at start);
//! - Game overlay (a page of its own, `overlay::settings_rows`, Windows);
//! - "More for the desktop app" (links) and About (the version).
//!
//! - Typing and performance: "Spell check" (`ui/spellcheck.rs`, the
//!   Windows spell checker).
//!
//! Left out (the web shows it only where the desktop app supports it):
//! "Hardware acceleration" (GPUI always draws with Direct3D 11; there is no
//! software renderer to switch to).

use gpui::{AppContext as _, prelude::FluentBuilder as _};
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement as _, Styled,
    Window, div,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{t, t_ctx};

use super::parts::{self, Variant, row, section, toggle, untitled};
use crate::desktop::{self, DesktopConfig};
use crate::state::{AppState, SettingsTarget};
use crate::ui::colors;
use crate::ui::voice_switch::Action;

pub struct NativePage {
    state: Entity<AppState>,
    autostart: bool,
    config: DesktopConfig,
    keys: Entity<super::voice_switch_rows::SwitchKeys>,
    /// what the account's activities take on this computer, once counted
    kept: Option<u64>,
}

impl NativePage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let keys = cx.new(|cx| {
            super::voice_switch_rows::SwitchKeys::new(&[Action::Switch, Action::Show], cx)
        });
        let page = Self {
            keys,
            state,
            autostart: crate::platform::autostart::enabled(),
            config: desktop::load(),
            kept: None,
        };
        page.count_kept(cx);
        page
    }

    /// Counted away from the app's own thread: it can be many files
    fn count_kept(&self, cx: &mut Context<Self>) {
        let Some(account) = self
            .state
            .read(cx)
            .open_account_key()
            .filter(|_| crate::ui::activity::supported())
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let size = cx
                .background_executor()
                .spawn(async move { crate::ui::activity::cache::size(&account) })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.kept = Some(size);
                cx.notify();
            });
        })
        .detach();
    }

    fn forget_kept(&mut self, cx: &mut Context<Self>) {
        if let Some(account) = self.state.read(cx).open_account_key() {
            crate::ui::activity::cache::forget_account(&account);
            self.kept = Some(0);
            cx.notify();
        }
    }

    /// `toggleAutostart`: the switch shows what the system kept.
    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        self.autostart = crate::platform::autostart::set(!self.autostart);
        cx.notify();
    }

    /// `set()`: saved at once; the tray reads it at each close
    fn set(&mut self, f: impl FnOnce(&mut DesktopConfig), cx: &mut Context<Self>) {
        // the voice window's keys and place are changed elsewhere meanwhile
        self.config = desktop::current();
        f(&mut self.config);
        desktop::keep(&self.config);
        // (lane toggles) what runs follows at once: a loop off is dropped
        apply(&self.config, cx);
        cx.notify();
    }

    /// (lane toggles) A native-only switch, `None` until its words are in
    /// every language (no English in an Arabic page).
    #[allow(clippy::too_many_arguments)]
    fn extra(
        &self,
        p: &crate::theme::Palette,
        id: &'static str,
        icon: L,
        (title, desc): (&'static str, &'static str),
        on: bool,
        flip: fn(&mut DesktopConfig),
        cx: &mut Context<Self>,
    ) -> Option<parts::Row> {
        has_strings(&[title, desc]).then(|| {
            self.switch(
                p,
                id,
                icon,
                t(title).into_owned(),
                t(desc).into_owned(),
                on,
                flip,
                cx,
            )
        })
    }

    fn go(&self, page: &'static str) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let st = self.state.clone();
        move |_, cx| {
            st.update(cx, |s, cx| {
                s.open_settings(SettingsTarget::User(page.into()), cx)
            })
        }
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
            .control(toggle(
                p,
                gpui::SharedString::from(format!("{id}-t")),
                on,
                move |_, _, cx| page2.update(cx, |this, cx| this.set(flip, cx)),
            ))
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

        // Zrzur Voice in this window (`ui/voice_mode.rs`): the page closes
        // and the small window shows at once
        let small = crate::ui::voice_mode::on();
        let flip = {
            let st = self.state.clone();
            move |window: &mut Window, cx: &mut gpui::App| {
                let st = st.clone();
                window.defer(cx, move |window, cx| {
                    crate::ui::voice_mode::set(!small, &st, window, cx)
                });
            }
        };
        // off by default: until it is on, no button, no arrow and no keys
        let wanted = crate::ui::voice_mode::wanted();
        let turn = {
            let page = cx.entity();
            move |cx: &mut gpui::App| {
                page.update(cx, |this, cx| {
                    this.set(|c| c.voice_tools = !c.voice_tools, cx)
                });
                let _ = crate::ui::voice_switch::listen();
                cx.refresh_windows();
            }
        };
        let turn2 = turn.clone();
        let mut voice_mode = untitled();
        if !small {
            voice_mode = voice_mode.row(
                row("native-voice-tools", t("Zrzur Voice"))
                    .icon(L::Headphones)
                    .description(t("Only your voice channels, your call and its chat, in a small window. Same account; a call goes on while you switch."))
                    .on_click(move |_, cx| turn(cx))
                    .control(toggle(&p, "native-voice-tools-t", wanted, move |_, _, cx| turn2(cx))),
            );
        }
        let voice_mode = voice_mode.rows(wanted.then(|| {
            row(
                "native-voice-mode",
                if small {
                    t("Zrzur Voice")
                } else {
                    t("Open Zrzur Voice")
                },
            )
            .icon(L::Headphones)
            .control(
                parts::row_button(
                    &p,
                    "native-voice-mode-b",
                    if small {
                        t("Whole app")
                    } else {
                        t_ctx("link", "Open")
                    },
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| flip(window, cx)),
            )
        }));
        let voice_mode = if wanted && crate::ui::voice_edge::SUPPORTED {
            use crate::ui::voice_edge::{self, Side};
            voice_mode.row(
                row("native-voice-edge", t("Arrow at the side of the screen"))
                    .icon(L::PanelRight)
                    .description(t("Zrzur Voice hides behind a small arrow, over your game too. Press it to open and again to hide; drag it to move it."))
                    .control(parts::segmented(
                        &p,
                        "native-voice-side",
                        &voice_edge::edge().side,
                        vec![
                            (Side::Left, t("Left side").into_owned().into(), None),
                            (Side::Top, t("Top side").into_owned().into(), None),
                            (Side::Bottom, t("Bottom side").into_owned().into(), None),
                            (Side::Right, t("Right side").into_owned().into(), None),
                        ],
                        move |side, window, cx| voice_edge::choose(side, window, cx),
                    )),
            )
        } else {
            voice_mode
        };

        let mut startup = section(t("Startup")).row(
            row("native-autostart", t("Open Zrzur when the computer starts"))
                .icon(L::Rocket)
                .description(t(
                    "Zrzur opens by itself after you sign in to your computer.",
                ))
                .on_click(move |_, cx| page.update(cx, |this, cx| this.toggle_autostart(cx)))
                .control(toggle(
                    &p,
                    "native-autostart-t",
                    self.autostart,
                    move |_, _, cx| page2.update(cx, |this, cx| this.toggle_autostart(cx)),
                )),
        );
        if self.autostart && crate::desktop::tray::SUPPORTED {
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
        // (lane xplat) the tray row where a tray exists (Windows, Linux), the
        // frame row on Windows only
        let mut window = section(t("Window"));
        if crate::desktop::tray::SUPPORTED {
            window = window.row(self.switch(
                &p,
                "native-tray",
                L::Inbox,
                t("Keep running when the window is closed").into_owned(),
                t("Zrzur stays in the tray, so calls and notifications continue.").into_owned(),
                self.config.minimise_to_tray,
                |c| c.minimise_to_tray = !c.minimise_to_tray,
                cx,
            ));
        }
        if cfg!(windows) {
            window = window.row(self.switch(
                &p,
                "native-frame",
                L::AppWindow,
                t("Zrzur title bar").into_owned(),
                t("Zrzur draws its own title bar instead of the system's. Changes after a restart.").into_owned(),
                self.config.custom_frame,
                |c| c.custom_frame = !c.custom_frame,
                cx,
            ));
        }
        // (lane toggles) native-only switches: shown once their words are in
        // all seven languages (`native-test/inv/toggles.md` lists them)
        let c = self.config.clone();
        let mut window = window;
        for r in [
            self.extra(
                &p,
                "native-remember",
                L::Maximize,
                NATIVE_STRINGS[0],
                c.remember_window,
                |c| c.remember_window = !c.remember_window,
                cx,
            ),
            self.extra(
                &p,
                "native-flash",
                L::Bell,
                NATIVE_STRINGS[1],
                c.taskbar_flash,
                |c| c.taskbar_flash = !c.taskbar_flash,
                cx,
            ),
            self.extra(
                &p,
                "native-badge",
                L::MessageCircleMore,
                NATIVE_STRINGS[2],
                c.taskbar_badge,
                |c| c.taskbar_badge = !c.taskbar_badge,
                cx,
            ),
        ]
        .into_iter()
        .flatten()
        {
            window = window.row(r);
        }
        // "Check for updates" (an existing msgid) and the crash notice
        let page_u = cx.entity();
        let page_u2 = cx.entity();
        let mut startup = startup.row(
            row("native-updates", t("Check for updates"))
                .icon(L::RotateCw)
                .on_click(move |_, cx| {
                    page_u.update(cx, |this, cx| {
                        this.set(|c| c.update_check = !c.update_check, cx)
                    })
                })
                .control(toggle(
                    &p,
                    "native-updates-t",
                    c.update_check,
                    move |_, _, cx| {
                        page_u2.update(cx, |this, cx| {
                            this.set(|c| c.update_check = !c.update_check, cx)
                        })
                    },
                )),
        );
        if let Some(r) = self.extra(
            &p,
            "native-crash",
            L::Bug,
            NATIVE_STRINGS[3],
            c.crash_notice,
            |c| c.crash_notice = !c.crash_notice,
            cx,
        ) {
            startup = startup.row(r);
        }
        // the crash monitor process (`platform/minidump.rs`), off by default
        startup = startup.row(self.switch(
            &p,
            "native-crash-dumps",
            L::FileText,
            t("Keep a crash report").into_owned(),
            t("A small helper process watches Zrzur and saves a report on this computer if it crashes. It uses some memory. Changes after a restart.").into_owned(),
            c.crash_dumps,
            |c| c.crash_dumps = !c.crash_dumps,
            cx,
        ));
        let status = self
            .extra(
                &p,
                "native-idle",
                L::Moon,
                NATIVE_STRINGS[4],
                c.auto_idle,
                |c| c.auto_idle = !c.auto_idle,
                cx,
            )
            .map(|r| section(t("Status")).row(r));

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
        let typing = match self.extra(
            &p,
            "native-game-mode",
            L::Gamepad2,
            NATIVE_STRINGS[5],
            c.game_mode,
            |c| c.game_mode = !c.game_mode,
            cx,
        ) {
            Some(r) => typing.row(r),
            None => typing,
        };
        // (lane toggles) the picker's "Most used" (existing msgid), off by
        // default; off also forgets the counts
        let typing = typing.row(
            row("native-most-used", t("Most used"))
                .icon(L::FaceSlightlySmiling)
                .on_click({
                    let page = cx.entity();
                    move |_, cx| page.update(cx, |this, cx| this.set(flip_most_used, cx))
                })
                .control(toggle(&p, "native-most-used-t", c.emoji_most_used, {
                    let page = cx.entity();
                    move |_, _, cx| page.update(cx, |this, cx| this.set(flip_most_used, cx))
                })),
        );

        // files of activities kept for the next start (`activity/cache.rs`)
        let kept = self.kept.map(|size| {
            let page = cx.entity();
            section(t("Activities")).row(
                row("native-activity-files", t("Files of activities"))
                    .icon(L::Gamepad2)
                    .description(t("Large activities keep files on this computer, so that they open faster the next time."))
                    .control(
                        crate::ui::kit::hrow()
                            .gap(gpui::px(12.))
                            .child(format!("\u{2066}{}\u{2069}", crate::ui::composer_files::human_size(size)))
                            .when(size > 0, |d| {
                                d.child(
                                    parts::row_button(&p, "native-activity-files-b", t("Delete"), Variant::Tonal)
                                        .on_click(move |_, _, cx| page.update(cx, |this, cx| this.forget_kept(cx))),
                                )
                            }),
                    ),
            )
        });

        let mut more = section(t("More for the desktop app"))
            .description(t("These live with the settings they belong to."));
        if crate::overlay::settings_rows::available() {
            more = more.row(
                row("native-overlay", t("Game overlay"))
                    .icon(L::Gamepad2)
                    .description(t("Who is in your call and new messages over your game. Press its key in a game for the call's controls and a chat."))
                    .navigational()
                    .on_click(self.go("overlay")),
            );
        }
        let more = more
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
                    .description(t(
                        "Which games and apps Zrzur recognises and shares as your activity.",
                    ))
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
        let version = format!(
            "{} \u{2066}{}\u{2069}",
            t("Version:"),
            crate::platform::identity::VERSION
        );
        let about = section(t("About")).row(
            row("native-about", t("Zrzur for Desktop"))
                .icon(L::Monitor)
                .description(version),
        );
        let mut page = parts::page();
        if needs_restart {
            page = page.child(restart.render(&p));
        }
        let page = page
            .child(voice_mode.render(&p))
            .when(wanted && crate::ui::voice_switch::SUPPORTED, |d| {
                d.child(self.keys.clone())
            });
        // Zrzur Voice: only what belongs to it
        if small {
            return page.child(div().h_0());
        }
        page.child(startup.render(&p))
            .child(window.render(&p))
            .children(status.map(|s| s.render(&p)))
            .child(typing.render(&p))
            .children(kept.map(|s| s.render(&p)))
            .child(more.render(&p))
            .child(about.render(&p))
            .child(div().h_0())
    }
}

/// (lane toggles) The words the native-only switches wait for (title,
/// description), in `native-test/inv/toggles.md` for Maher: remember the
/// window, taskbar flash, taskbar badge, crash notice, auto idle, game mode.
const NATIVE_STRINGS: [(&str, &str); 6] = [
    (
        "Open where it was",
        "The window opens at its last size and place.",
    ),
    (
        "Flash the taskbar button",
        "The button flashes when a notification comes while Zrzur is in the background.",
    ),
    (
        "Unread count on the taskbar",
        "A red badge with the number of unread conversations and mentions.",
    ),
    (
        "Notice after a crash",
        "The next start says so and offers to send the crash log. Nothing is sent without your click.",
    ),
    (
        "Idle when away",
        "After ten minutes without a key or the mouse, Online becomes Idle, and Online again when you are back.",
    ),
    (
        "Step aside for games",
        "While a full-screen game is in front, Zrzur runs at a lower priority. Calls keep going.",
    ),
];

/// "Most used" on or off; off forgets what was counted
fn flip_most_used(c: &mut DesktopConfig) {
    c.emoji_most_used = !c.emoji_most_used;
    if !c.emoji_most_used {
        crate::ui::emoji_prefs::forget_usage();
    }
}

/// Every language has its own words for these msgids
fn has_strings(keys: &[&str]) -> bool {
    zrzur_i18n::available().iter().all(|l| {
        keys.iter()
            .all(|k| zrzur_i18n::I18n::get(*l).is_translated(None, k))
    })
}

/// (lane toggles) The switches of this page applied to what runs now.
pub fn apply(c: &DesktopConfig, cx: &mut gpui::App) {
    crate::game_mode::set_enabled(c.game_mode, cx);
    crate::parity::idle::set_enabled(c.auto_idle, cx);
    crate::parity::taskbar::set_flash(c.taskbar_flash);
    crate::parity::taskbar::set_badge(c.taskbar_badge, cx);
    crate::parity::window_place::set_enabled(c.remember_window, cx);
    crate::platform::update::set_enabled(c.update_check, cx);
}

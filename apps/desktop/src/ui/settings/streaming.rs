//! Settings › Streamer mode: what a stream, a recording or a screen share
//! may show of Zrzur, and when (the rules: `ui/stream_privacy.rs`).

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Variant, row, row_button, section};
use super::voice_switch_rows::SwitchKeys;
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::stream_privacy::{self as privacy, Choice, Viewers};
use crate::ui::voice_switch::{self, Action};

pub struct StreamingPage {
    state: Entity<AppState>,
    keys: Entity<SwitchKeys>,
    /// the servers are listed
    servers: bool,
}

impl StreamingPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            keys: cx.new(|cx| SwitchKeys::new(&[Action::Hide], cx)),
            servers: false,
        }
    }
}

/// What the mode's switch does, by the choice below it
pub fn title() -> std::borrow::Cow<'static, str> {
    if privacy::choice().viewers == Viewers::Nothing && privacy::hides_all() {
        t("Hide Zrzur from viewers")
    } else {
        t("Hide what is private from viewers")
    }
}

/// A switch for one of the choices
fn switch(
    p: &crate::theme::Palette,
    id: &'static str,
    icon: L,
    title: &'static str,
    line: &'static str,
    on: bool,
    flip: fn(&mut Choice),
) -> parts::Row {
    row(id, t(title))
        .icon(icon)
        .description(t(line))
        .on_click(move |_, cx| privacy::change(flip, cx))
        .control(parts::toggle(
            p,
            gpui::SharedString::from(format!("{id}-t")),
            on,
            move |_, _, cx| privacy::change(flip, cx),
        ))
}

impl Render for StreamingPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let c = privacy::choice();
        let works = privacy::supported();
        let on = crate::ui::voice::streamer::on();
        // the shortcut inside Zrzur, left to right
        let combo = {
            use zrzur_logic::keybinds::key_labels::{combo_keys, combo_label};
            use zrzur_logic::keybinds::keymap::{Platform, ShortcutId, mac_of};
            let mac = mac_of(Platform::current());
            combo_label(
                &combo_keys(crate::logic::keys::keymap().combo(ShortcutId::ToggleStreamer)),
                mac,
            )
            .join(if mac { "" } else { "+" })
        };
        let shortcut = zrzur_i18n::t_args("Shortcut: <0>{0}</0>", &[("0", crate::ui::arg(combo))])
            .replace("<0>", "\u{2066}")
            .replace("</0>", "\u{2069}");

        let all = privacy::hides_all();
        let nothing = c.viewers == Viewers::Nothing && all;
        // the page's title says it already
        let mut mode = parts::untitled()
            .description(if works || nothing {
                t("For streams, recordings and screen shares. On your own screen nothing changes. A capture card or a camera in front of the screen still sees everything.")
            } else {
                t("This system cannot hide windows from a capture (Windows 10 version 2004 or newer can). So names and your email are covered on your screen too, and viewers see the pages you open.")
            })
            .row(
                row("st-on", title())
                    .icon(L::EyeOff)
                    .description(shortcut)
                    .on_click(|_, cx| privacy::toggle(cx))
                    .control(parts::toggle(&p, "st-on-t", on, |_, _, cx| privacy::toggle(cx))),
            );
        if works || all {
            mode = mode.row(
                row("st-viewers", t("What viewers see"))
                    .icon(L::Monitor)
                    .description(if nothing && works {
                        t("No page, menu, dialog or notification of Zrzur is in the picture, also when the whole screen is recorded. Viewers see what is behind it.")
                    } else if nothing {
                        t("Viewers see a black window where Zrzur is. For it to be gone completely, Windows 10 version 2004 or newer is needed.")
                    } else {
                        t("While something private is open, viewers see a plain card in its place.")
                    })
                    .control(parts::segmented(
                        &p,
                        "st-viewers-s",
                        &c.viewers,
                        vec![
                            (Viewers::Nothing, t("Nothing of Zrzur").into_owned().into(), None),
                            (Viewers::Pages, t("No private pages").into_owned().into(), None),
                        ],
                        |to, _, cx| privacy::change(|c| c.viewers = to, cx),
                    )),
            );
        }

        if nothing {
            mode = mode
                .row(switch(
                    &p,
                    "st-taskbar",
                    L::AppWindow,
                    "Hide the taskbar button too",
                    "Its count is hidden either way. Open Zrzur from its icon beside the clock meanwhile.",
                    c.taskbar,
                    |c| c.taskbar = !c.taskbar,
                ))
                .row(
                    row("st-sound", t("Sound is not hidden"))
                        .icon(L::Volume2)
                        .description(t("A program that records the computer's sound also records calls and sounds of Zrzur. Choose only the game's sound there.")),
                );
        }

        // ---- what is private (nothing to choose when all of it is hidden)
        let private = (works && !nothing).then(|| {
            let s = self.state.read(cx);
            let all: Vec<(String, String)> = s
                .store
                .ordered_servers()
                .iter()
                .map(|sv| (sv.id.clone(), sv.name.clone()))
                .collect();
            let names: Vec<&str> = all
                .iter()
                .filter(|(id, _)| c.servers.contains(id))
                .map(|(_, n)| n.as_str())
                .collect();
            let chosen = if names.is_empty() {
                t("None chosen").into_owned()
            } else {
                names
                    .iter()
                    .map(|n| format!("\u{2068}{n}\u{2069}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            };
            let me = cx.entity();
            let mut sec = section(t("What counts as private"))
                .row(
                    row("st-talks", t("Private conversations and friends"))
                        .icon(L::MessageSquareText)
                        .description(t(
                            "Messages, groups, calls, and every list that shows them.",
                        ))
                        .control(parts::status(&p, t("Always"), None)),
                )
                .row(switch(
                    &p,
                    "st-names",
                    L::Users,
                    "Unread people in the server bar, and tabs",
                    "Hidden beside a server too, as long as they show who wrote to you.",
                    c.names,
                    |c| c.names = !c.names,
                ))
                .row(switch(
                    &p,
                    "st-inbox",
                    L::AtSign,
                    "Mentions, saved messages and reminders",
                    "While they are on the screen.",
                    c.inbox,
                    |c| c.inbox = !c.inbox,
                ))
                .row(switch(
                    &p,
                    "st-details",
                    L::UserCog,
                    "Settings and account",
                    "Your email, devices, invites, payments and notes about people.",
                    c.details,
                    |c| c.details = !c.details,
                ));
            if !all.is_empty() {
                sec = sec.row(
                    row("st-servers", t("Servers"))
                        .icon(L::House)
                        .description(chosen)
                        .control(
                            row_button(
                                &p,
                                "st-servers-b",
                                if self.servers { t("Done") } else { t("Choose") },
                                Variant::Tonal,
                            )
                            .on_click(move |_, _, cx| {
                                me.update(cx, |this, cx| {
                                    this.servers = !this.servers;
                                    cx.notify();
                                })
                            }),
                        ),
                );
            }
            if self.servers {
                for (id, name) in all {
                    let picked = c.servers.contains(&id);
                    let key = gpui::SharedString::from(format!("st-server-{id}"));
                    let flip = move |cx: &mut gpui::App| {
                        privacy::change(
                            |c| {
                                if c.servers.contains(&id) {
                                    c.servers.retain(|s| *s != id);
                                } else {
                                    c.servers.push(id.clone());
                                }
                            },
                            cx,
                        )
                    };
                    let f2 = flip.clone();
                    sec = sec.row(
                        row(key.clone(), name)
                            .on_click(move |_, cx| flip(cx))
                            .control(parts::toggle(
                                &p,
                                gpui::SharedString::from(format!("{key}-t")),
                                picked,
                                move |_, _, cx| f2(cx),
                            )),
                    );
                }
            }
            sec
        });

        let mut when = section(t("Turns on by itself"))
            .description(t("Goes off again after, unless you turned it on yourself."))
            .row(
                row("st-share", t("While sharing your screen"))
                    .icon(L::MonitorUp)
                    .on_click(|_, cx| privacy::toggle_on_share(cx))
                    .control(parts::toggle(
                        &p,
                        "st-share-t",
                        privacy::on_share(),
                        |_, _, cx| privacy::toggle_on_share(cx),
                    )),
            );
        if cfg!(windows) {
            when = when.row(switch(
                &p,
                "st-programs",
                L::Video,
                "While a streaming program is open",
                "OBS, Streamlabs, XSplit, vMix, PRISM or TikTok LIVE Studio. It takes up to five seconds to notice.",
                c.programs,
                |c| c.programs = !c.programs,
            ));
        }

        let notices = section(t("Notifications")).row(if nothing {
            row("st-quiet", t("No notifications on the screen"))
                .icon(L::Bell)
                .description(t("Viewers would see them, so there are none meanwhile."))
                .control(parts::status(&p, t("Always"), None))
        } else {
            switch(
                &p,
                "st-quiet",
                L::Bell,
                "No notifications on the screen",
                "Off: they appear, and private ones do not say who wrote or what.",
                c.quiet,
                |c| c.quiet = !c.quiet,
            )
        });

        parts::page()
            .child(mode.render(&p))
            .when(voice_switch::SUPPORTED, |d| d.child(self.keys.clone()))
            .children(private.map(|s| s.render(&p)))
            .child(when.render(&p))
            .child(notices.render(&p))
            .child(div().h_0())
    }
}

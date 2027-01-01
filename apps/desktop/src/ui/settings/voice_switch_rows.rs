//! Settings › Desktop and › Streamer mode: the keys of `ui/voice_switch.rs`, each with its
//! number of presses. Chosen by pressing it, as in Keys in games.

use gpui::prelude::*;
use gpui::{Context, FocusHandle, KeyDownEvent, Window, div, px};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section};
use super::voice_keys::{code_of, key_caps};
use crate::ui::colors;
use crate::ui::voice_switch::{self, Action, Keys, Presses};

#[derive(Clone, Copy, PartialEq)]
enum Problem {
    /// typing or everyday keys
    Needed,
    /// another program has it
    Taken,
}

pub struct SwitchKeys {
    /// the ones this page chooses
    actions: &'static [Action],
    recording: Option<Action>,
    problem: Option<(Action, Problem)>,
    focus: FocusHandle,
}

fn change(f: impl FnOnce(&mut Keys)) -> Vec<String> {
    let mut c = crate::desktop::current();
    f(&mut c.voice_keys);
    crate::desktop::keep(&c);
    voice_switch::listen()
}

impl SwitchKeys {
    pub fn new(actions: &'static [Action], cx: &mut Context<Self>) -> Self {
        // the page left while choosing: the keys work again
        cx.on_release(|this, _| {
            if this.recording.is_some() {
                voice_switch::listen();
            }
        })
        .detach();
        Self {
            actions,
            recording: None,
            problem: None,
            focus: cx.focus_handle(),
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        voice_switch::listen();
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.recording else { return };
        cx.stop_propagation();
        let (key, m) = (ev.keystroke.key.as_str(), &ev.keystroke.modifiers);
        if key == "escape" {
            self.problem = None;
            return self.stop(cx);
        }
        if ev.is_held
            || matches!(
                key,
                "control" | "alt" | "shift" | "platform" | "cmd" | "super" | "fn"
            )
        {
            return;
        }
        let Some(code) = code_of(key)
            .filter(|c| !m.platform && voice_switch::allowed(c, m.control, m.alt, m.shift))
        else {
            self.problem = Some((action, Problem::Needed));
            return cx.notify();
        };
        let mods = [(m.control, "Ctrl"), (m.alt, "Alt"), (m.shift, "Shift")];
        let key = mods
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, n)| n.to_owned())
            .chain([code])
            .collect::<Vec<_>>()
            .join("+");
        let before = crate::desktop::current().voice_keys;
        let times = before.free_times(action, &key, before.get(action).map_or(1, |p| p.times));
        let refused = change(|k| {
            k.set(
                action,
                Some(Presses {
                    key: key.clone(),
                    times,
                }),
            )
        });
        self.problem = None;
        if refused.contains(&key) {
            change(|k| *k = before);
            voice_switch::pause();
            self.problem = Some((action, Problem::Taken));
            return cx.notify();
        }
        self.recording = None;
        cx.notify();
    }

    fn rows(
        &self,
        mut sec: parts::Section,
        action: Action,
        keys: &Keys,
        cx: &mut Context<Self>,
    ) -> parts::Section {
        let p = colors(cx);
        let (id, title, line, icon) = match action {
            Action::Switch => (
                "vs-switch",
                t("Switch between Zrzur and Zrzur Voice"),
                t("From anywhere, in a game too."),
                L::RefreshCw,
            ),
            Action::Show => (
                "vs-show",
                t("Show or hide the voice window"),
                t("Over your game; press again and it goes to its arrow."),
                L::PanelRight,
            ),
            Action::Hide => (
                "vs-hide",
                t("Streamer mode on or off"),
                t("From anywhere, in a game too. You hear it switch."),
                L::EyeOff,
            ),
        };
        let recording = self.recording == Some(action);
        let chosen = keys.get(action);
        let text = match self.problem.filter(|(a, _)| *a == action && recording) {
            Some((_, Problem::Needed)) => t(
                "Other programs need that key. Press F1 to F12, or hold Alt or Ctrl+Shift with a key.",
            ),
            Some((_, Problem::Taken)) => {
                t("Another program already uses that key. Press another one.")
            }
            None if recording => t("Press the key you want. Esc cancels."),
            None => line,
        };
        let view = cx.entity();
        let v2 = view.clone();
        let controls = hrow()
            .flex_none()
            .gap(px(8.))
            .when(!recording, |d| {
                d.children(chosen.map(|c| key_caps(&p, &c.key)))
            })
            .child(
                parts::button(
                    &p,
                    gpui::SharedString::from(format!("{id}-set")),
                    if recording {
                        t("Cancel")
                    } else if chosen.is_some() {
                        t("Change")
                    } else {
                        t("Set a key")
                    },
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.problem = None;
                        if this.recording == Some(action) {
                            return this.stop(cx);
                        }
                        this.recording = Some(action);
                        voice_switch::pause();
                        this.focus.focus(window, cx);
                        cx.notify();
                    })
                }),
            )
            .when(chosen.is_some() && !recording, |d| {
                d.child(
                    parts::toolbar_button(
                        &p,
                        gpui::SharedString::from(format!("{id}-remove")),
                        L::X,
                        18.,
                    )
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Remove").into_owned()))
                    .on_click(move |_, _, cx| {
                        change(|k| k.set(action, None));
                        v2.update(cx, |_, cx| cx.notify());
                    }),
                )
            });
        sec = sec.row(
            row(id, title)
                .icon(icon)
                .description(text)
                .control(controls),
        );
        if let Some(c) = chosen.filter(|_| !recording) {
            let (key, v3) = (c.key.clone(), cx.entity());
            // a number the other action already has with this key is not offered
            let offer = [(1, t("One")), (2, t("Two")), (3, t("Three"))]
                .into_iter()
                .filter(|(n, _)| {
                    !keys.clash(
                        action,
                        &Presses {
                            key: key.clone(),
                            times: *n,
                        },
                    )
                })
                .map(|(n, l)| (n, l.into_owned().into(), None))
                .collect();
            sec = sec.row(
                row(
                    gpui::SharedString::from(format!("{id}-times")),
                    t("How many presses"),
                )
                .icon(L::Keyboard)
                .control(parts::segmented(
                    &p,
                    &format!("{id}-times-s"),
                    &c.times,
                    offer,
                    move |times, _, cx| {
                        change(|k| {
                            k.set(
                                action,
                                Some(Presses {
                                    key: key.clone(),
                                    times,
                                }),
                            )
                        });
                        v3.update(cx, |_, cx| cx.notify());
                    },
                )),
            );
        }
        sec
    }
}

impl Render for SwitchKeys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let keys = crate::desktop::current().voice_keys;
        let mut sec = section(t("Quick keys")).description(t("They work while a game is in front. The game itself no longer gets the key you choose."));
        for &action in self.actions {
            sec = self.rows(sec, action, &keys, cx);
        }
        div()
            .id("voice-switch-keys")
            .w_full()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .child(sec.render(&p))
    }
}

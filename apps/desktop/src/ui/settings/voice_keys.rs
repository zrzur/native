//! (lane setx) Voice & Video → Keys in games (`game-keys`), ported from the
//! web's `settings/user/voice/GameKeysOptions.tsx` with the bind rules of
//! `rtc/gameKeys.ts` (`formatBind`, `checkBind`: a key that types needs a
//! modifier, one key per action, Esc cancels) and `RELEASE_DELAYS`. Saved
//! in [`super::voice_prefs`] (`gameKeys`, `gameBinds`, `pttReleaseDelay`).
//!
//! Native backend: [`super::voice_live`] listens with a global keyboard and
//! mouse hook (`zrzur_voice::keys`) while you are in a call, and the test
//! below listens until it is stopped.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section, select};
use super::setx_kit::{start, tx};
use super::voice_prefs::{self, RELEASE_DELAYS};
use crate::state::AppState;
use crate::ui::colors;

const ACTIONS: [&str; 4] = ["talk", "mute", "toggleMute", "toggleDeafen"];

fn name(action: &str) -> String {
    match action {
        "talk" => t("Push to talk"),
        "mute" => t("Push to mute"),
        "toggleMute" => t("Mute or unmute"),
        _ => t("Deafen or undeafen"),
    }
    .into_owned()
}

fn line(action: &str) -> String {
    match action {
        "talk" => t("Others hear you while you hold it."),
        "mute" => t("Your microphone is off while you hold it."),
        "toggleMute" => t("One press mutes you, the next unmutes."),
        _ => t("One press turns the call's sound off, the next on."),
    }
    .into_owned()
}

fn icon(action: &str) -> L {
    match action {
        "talk" => L::Mic,
        "toggleDeafen" => L::Headphones,
        _ => L::MicOff,
    }
}

#[derive(Clone, PartialEq)]
enum Problem {
    Typing,
    Reserved,
    Clash(String),
}

/// A GPUI key as the web's `KeyboardEvent.code` ("KeyV", "Digit1", "F13",
/// "Space"…); `None` for a key that cannot be a bind.
pub(super) fn code_of(key: &str) -> Option<String> {
    let k = key.to_ascii_lowercase();
    Some(match k.as_str() {
        c if c.len() == 1 && c.as_bytes()[0].is_ascii_lowercase() => {
            format!("Key{}", c.to_ascii_uppercase())
        }
        c if c.len() == 1 && c.as_bytes()[0].is_ascii_digit() => format!("Digit{c}"),
        c if c.starts_with('f') && c[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => {
            c.to_ascii_uppercase()
        }
        "space" => "Space".into(),
        "tab" => "Tab".into(),
        "enter" => "Enter".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "insert" => "Insert".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "up" => "ArrowUp".into(),
        "down" => "ArrowDown".into(),
        "left" => "ArrowLeft".into(),
        "right" => "ArrowRight".into(),
        "`" => "Backquote".into(),
        "-" => "Minus".into(),
        "=" => "Equal".into(),
        "[" => "BracketLeft".into(),
        "]" => "BracketRight".into(),
        "\\" => "Backslash".into(),
        ";" => "Semicolon".into(),
        "'" => "Quote".into(),
        "," => "Comma".into(),
        "." => "Period".into(),
        "/" => "Slash".into(),
        _ => return None,
    })
}

/// `TYPING`: keys that type something are never a switch on their own.
fn types(code: &str) -> bool {
    code.starts_with("Key")
        || code.starts_with("Digit")
        || code.starts_with("Arrow")
        || matches!(
            code,
            "Space"
                | "Backquote"
                | "Minus"
                | "Equal"
                | "BracketLeft"
                | "BracketRight"
                | "Backslash"
                | "Semicolon"
                | "Quote"
                | "Comma"
                | "Period"
                | "Slash"
                | "CapsLock"
                | "Delete"
        )
}

/// `bindCaps`: the modifier names, then the key's name.
pub(super) fn caps(bind: &str) -> Vec<String> {
    let mut parts: Vec<String> = bind.split('+').map(str::to_owned).collect();
    if let Some(last) = parts.last_mut() {
        let shown = last
            .strip_prefix("Key")
            .or_else(|| last.strip_prefix("Digit"))
            .map(str::to_owned)
            .unwrap_or_else(|| last.replace("Arrow", ""));
        *last = shown;
    }
    parts
}

pub struct GameKeysPage {
    recording: Option<&'static str>,
    problem: Option<Problem>,
    focus: FocusHandle,
    _watch: Option<gpui::Task<()>>,
}

impl GameKeysPage {
    pub fn new(_state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        // leaving the page ends the test (`onCleanup(endTest)`)
        cx.on_release(|_, _| super::voice_live::set_testing(false))
            .detach();
        let mut this = Self {
            recording: None,
            problem: None,
            focus: cx.focus_handle(),
            _watch: None,
        };
        this.watch(cx);
        this
    }

    /// Redraw while the hook may change what it shows (test results,
    /// listening state), four times a second.
    fn watch(&mut self, cx: &mut Context<Self>) {
        self._watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.recording else { return };
        cx.stop_propagation();
        let key = ev.keystroke.key.as_str();
        if key == "escape" {
            self.recording = None;
            self.problem = None;
            cx.notify();
            return;
        }
        let m = &ev.keystroke.modifiers;
        if matches!(
            key,
            "control" | "alt" | "shift" | "platform" | "cmd" | "super" | "fn"
        ) {
            return;
        }
        let Some(code) = code_of(key) else {
            self.problem = Some(Problem::Reserved);
            cx.notify();
            return;
        };
        let modded = m.control || m.alt || m.shift || m.platform;
        if types(&code) && !modded {
            self.problem = Some(Problem::Typing);
            cx.notify();
            return;
        }
        self.record(action, code, m.control, m.alt, m.shift, m.platform, cx);
    }

    /// The middle and side mouse buttons (`Mouse3` … `Mouse5`).
    fn on_mouse(&mut self, code: &str, ev: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let Some(action) = self.recording else { return };
        cx.stop_propagation();
        let m = &ev.modifiers;
        self.record(
            action,
            code.to_owned(),
            m.control,
            m.alt,
            m.shift,
            m.platform,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        action: &'static str,
        code: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
        cx: &mut Context<Self>,
    ) {
        let mut parts = vec![];
        if ctrl {
            parts.push("Ctrl");
        }
        if alt {
            parts.push("Alt");
        }
        if shift {
            parts.push("Shift");
        }
        if meta {
            parts.push("Meta");
        }
        let bind = parts
            .into_iter()
            .map(str::to_owned)
            .chain([code])
            .collect::<Vec<_>>()
            .join("+");
        let prefs = voice_prefs::get();
        if let Some((other, _)) = prefs
            .game_binds
            .iter()
            .find(|(a, b)| a.as_str() != action && **b == bind)
        {
            self.problem = Some(Problem::Clash(other.clone()));
            cx.notify();
            return;
        }
        voice_prefs::update(|p| {
            p.game_binds.insert(action.to_owned(), bind);
        });
        self.recording = None;
        self.problem = None;
        cx.notify();
    }

    fn problem_text(&self) -> String {
        match &self.problem {
            None => t("Press a key, a combination or a mouse side button. Esc cancels.").into_owned(),
            Some(Problem::Reserved) => t("That key is needed elsewhere. Press another key, or Esc to cancel.").into_owned(),
            Some(Problem::Typing) => {
                t("A key that types would switch this while you write. Hold Ctrl, Alt or Shift with it, or press another key.").into_owned()
            }
            Some(Problem::Clash(other)) => {
                zrzur_i18n::t_args("{other} already uses that. Press another key, or Esc to cancel.", &[("other", crate::ui::arg(name(other)))])
            }
        }
    }
}

/// `Caps` / `Cap`: the key names as small key caps, left to right.
pub(super) fn key_caps(p: &crate::theme::Palette, bind: &str) -> AnyElement {
    let mut row = div().flex().flex_row().gap(px(4.));
    for c in caps(bind) {
        row = row.child(
            div()
                .min_w(px(24.))
                .h(px(24.))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .border_1()
                .border_color(parts::btn_border())
                .bg(p.field)
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .child(c),
        );
    }
    row.into_any_element()
}

impl Render for GameKeysPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let prefs = voice_prefs::get();
        let view = cx.entity().downgrade();
        let on = prefs.game_keys;

        let live = super::voice_live::status();
        let status = match (&live, on) {
            (Some(Err(_)), true) => t(
                "Zrzur could not start listening for keys on this computer. Your keys work while the Zrzur window is active.",
            ),
            (_, false) => t("Off. Your keys work only while the Zrzur window is active."),
            (Some(Ok(())), true) => t("Listening now: your keys work in every app."),
            _ => t("Ready. Zrzur listens only while you are in a call."),
        };
        let toggle_view = view.clone();
        let mut sec = section("")
            .description(t("Zrzur hears only the keys you choose here, also while a game is in front. Nothing is recorded or sent."))
            .row(
                row("gk-on", t("Keys work in games"))
                    .icon(L::Gamepad2)
                    .description_el(
                        v_flex()
                            .child(div().child(status.into_owned()))
                            .child(div().child(crate::ui::dir_text::says(t("For a game run as administrator, run Zrzur as administrator too.")))),
                    )
                    .control(parts::toggle(&p, "gk-on-t", on, move |_, _, cx| {
                        voice_prefs::update(|p| p.game_keys = !p.game_keys);
                        let _ = toggle_view.update(cx, |_, cx| cx.notify());
                    })),
            );
        for action in ACTIONS {
            let recording = self.recording == Some(action);
            let bind = prefs.game_binds.get(action).cloned();
            let shown: AnyElement = if recording {
                div()
                    .text_size(px(13.))
                    .text_color(p.fg_secondary)
                    .child(t("Press a key…").into_owned())
                    .into_any_element()
            } else if let Some(b) = &bind {
                key_caps(&p, b)
            } else {
                div()
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .child(t("No key").into_owned())
                    .into_any_element()
            };
            let (v1, v2) = (view.clone(), view.clone());
            let focus = self.focus.clone();
            let mut controls = hrow()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .map(crate::ui::kit::justify_row_end)
                .child(shown)
                .child(
                    parts::button(
                        &p,
                        SharedString::from(format!("gk-change-{action}")),
                        if recording {
                            t("Cancel")
                        } else {
                            t("Change key")
                        },
                        Variant::Tonal,
                    )
                    .when_off(!on)
                    .on_click(move |_, window, cx| {
                        if !on {
                            return;
                        }
                        let _ = v1.update(cx, |this, cx| {
                            this.problem = None;
                            this.recording = if this.recording == Some(action) {
                                None
                            } else {
                                Some(action)
                            };
                            cx.notify();
                        });
                        focus.focus(window, cx);
                    }),
                );
            if bind.is_some() && !recording {
                controls = controls.child(
                    parts::button(
                        &p,
                        SharedString::from(format!("gk-rm-{action}")),
                        t("Remove"),
                        Variant::Text,
                    )
                    .on_click(move |_, _, cx| {
                        voice_prefs::update(|p| {
                            p.game_binds.remove(action);
                        });
                        let _ = v2.update(cx, |_, cx| cx.notify());
                    }),
                );
            }
            sec = sec.row(
                row(SharedString::from(format!("gk-{action}")), name(action))
                    .icon(icon(action))
                    .description(if recording {
                        self.problem_text()
                    } else {
                        line(action)
                    })
                    .disabled(!on)
                    .control(controls),
            );
        }
        let delay = prefs.ptt_release_delay;
        let delay_label = |ms: u32| {
            if ms == 0 {
                t("None").into_owned()
            } else {
                tx("{0} s", &[&format!("{}", ms as f32 / 1000.)])
            }
        };
        let delay_view = view.clone();
        sec = sec.row(
            row("gk-delay", t("Release delay"))
                .icon(L::Hourglass)
                .description(t("Keeps the mic open a moment after you let go."))
                .control(select(
                    &p,
                    "gk-delay-s",
                    delay_label(delay),
                    280.,
                    move |mut menu, _, _| {
                        for ms in RELEASE_DELAYS {
                            let v = delay_view.clone();
                            menu = menu.item(
                                SelectItem::new(delay_label(ms))
                                    .checked(ms == delay)
                                    .on_click(move |_, _, cx| {
                                        voice_prefs::update(|p| p.ptt_release_delay = ms);
                                        let _ = v.update(cx, |_, cx| cx.notify());
                                    }),
                            );
                        }
                        menu
                    },
                )),
        );
        let testing = super::voice_live::testing();
        let test_desc = if testing {
            let ptt = prefs.input_mode == "ptt" || testing;
            let listed: Vec<(String, String)> = super::voice_live::active_binds(&prefs, ptt);
            let mut lines = v_flex()
                .gap(px(4.))
                .child(div().child(crate::ui::dir_text::says(t(
                    "Switch to your game or any other window, hold each key, then come back.",
                ))));
            for action in ACTIONS
                .iter()
                .filter(|a| listed.iter().any(|(x, _)| x == *a))
            {
                let heard = match super::voice_live::heard(action) {
                    Some(super::voice_live::Heard::Away) => t("Heard in another window"),
                    Some(super::voice_live::Heard::Here) => t("Heard in the Zrzur window only"),
                    None => t("Not heard yet"),
                };
                let good = super::voice_live::heard(action) == Some(super::voice_live::Heard::Away);
                lines = lines.child(
                    hrow()
                        .gap(px(8.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(name(action)))
                        .child(
                            div()
                                .text_color(if good { p.success } else { p.fg_muted })
                                .child(heard.into_owned()),
                        ),
                );
            }
            lines.into_any_element()
        } else {
            div()
                .child(crate::ui::dir_text::says(t(
                    "Checks your keys while another window is in front.",
                )))
                .into_any_element()
        };
        let test_view = view.clone();
        sec = sec.row(
            row("gk-test", t("Test your keys"))
                .icon(L::Keyboard) // (lane sweep) no check marks as row icons
                .description_el(test_desc)
                .disabled(!on)
                .control(
                    parts::button(
                        &p,
                        "gk-test-b",
                        if testing {
                            t("Stop test")
                        } else {
                            t("Start test")
                        },
                        Variant::Tonal,
                    )
                    .when_off(!on)
                    .on_click(move |_, _, cx| {
                        if !on {
                            return;
                        }
                        let next = !super::voice_live::testing();
                        super::voice_live::set_testing(next);
                        let _ = test_view.update(cx, |this, cx| {
                            if next {
                                this.watch(cx);
                            }
                            cx.notify();
                        });
                    }),
                ),
        );
        let _ = window;
        div()
            .id("game-keys")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .on_mouse_down(
                gpui::MouseButton::Middle,
                cx.listener(|this, ev, _, cx| this.on_mouse("Mouse3", ev, cx)),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, ev, _, cx| this.on_mouse("Mouse4", ev, cx)),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, ev, _, cx| this.on_mouse("Mouse5", ev, cx)),
            )
            .w_full()
            .child(parts::page().child(start(div()).child(sec.render(&p))))
    }
}

trait WhenOff {
    fn when_off(self, off: bool) -> Self;
}

impl WhenOff for gpui::Stateful<gpui::Div> {
    fn when_off(self, off: bool) -> Self {
        if off { self.opacity(0.5) } else { self }
    }
}

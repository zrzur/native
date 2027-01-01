//! The user settings pages the desktop app shows in the web's layout
//! before their feature is native. Each fn names the web file it ports.
//! Switches and choices here keep their state for the session only.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{
    self, Variant, hrow, row, row_button, section, segmented, slider, slider_value, text, toggle,
    untitled,
};
use crate::state::{AppState, SettingsTarget};
use crate::ui::colors;

pub struct StaticPage {
    state: Entity<AppState>,
    page: String,
    flags: HashMap<&'static str, bool>,
    choice: HashMap<&'static str, &'static str>,
    /// Keyboard shortcuts: the row being changed and where it stands
    /// (`ShortcutRow`'s phase); the key listener while recording.
    kb: Option<(ShortcutId, KbPhase)>,
    kb_listen: Option<gpui::Subscription>,
    controllers: Option<Entity<crate::controls::settings::Rows>>,
}

use zrzur_logic::keybinds::keymap::{Combo, ShortcutId};
use zrzur_logic::keybinds::keymap_rules::{Blocked, ComboCheck};

/// `Keybinds.tsx` `Phase` (without `idle`: no entry).
#[derive(Clone)]
enum KbPhase {
    Recording,
    Refused { combo: Combo, reason: Blocked },
    Confirm { combo: Combo, check: ComboCheck },
}

impl StaticPage {
    pub fn new(state: Entity<AppState>, page: String, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let flags = HashMap::from([("profile_effects", false), ("name_styles", false)]);
        let controllers =
            (page == "keybinds").then(|| cx.new(crate::controls::settings::Rows::new));
        Self {
            state,
            page,
            flags,
            choice: HashMap::new(),
            kb: None,
            kb_listen: None,
            controllers,
        }
    }

    /// A switch that keeps its state in this page.
    fn switch(&self, key: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let state = self.state.clone();
        // Save data lives in a global the chat reads (lane chatfx)
        // (lane toggles) the web's settings keys live in the settings store
        // (saved, synced like the web's), read by what they switch
        let stored = store_key(key);
        let on = if key == "save_data" {
            crate::ui::embeds::save_data(cx)
        } else if key == "high_contrast" {
            crate::ui::reading::high_contrast(cx)
        } else if let Some(k) = stored {
            crate::logic::stores()
                .lock()
                .settings
                .get_bool(k)
                .unwrap_or(false)
        } else {
            self.flags.get(key).copied().unwrap_or(false)
        };
        toggle(
            &p,
            SharedString::from(format!("sw-{key}")),
            on,
            move |v, _, cx| {
                if key == "save_data" {
                    crate::ui::embeds::set_save_data(v, cx);
                }
                if key == "high_contrast" {
                    let size =
                        crate::ui::reading::set_high_contrast(v, state.read(cx).text_size, cx);
                    state.update(cx, |s, cx| s.set_text_size(size, cx));
                    crate::ui::apply_theme(crate::ui::is_rtl(), size, cx);
                }
                if let Some(k) = stored {
                    crate::logic::stores().lock().update("settings", |s| {
                        s.settings.set_bool(k, v);
                    });
                    match key {
                        "name_styles" => crate::ui::profile::name_style::set_shown(v),
                        "profile_effects" => crate::ui::profile::looks::set_effects_shown(v),
                        // the tab bar comes or goes (ui/tabs)
                        "tabs" => crate::ui::tabs::dev(if v { "on" } else { "off" }, cx),
                        _ => {}
                    }
                    cx.refresh_windows();
                }
                page.update(cx, |this, cx| {
                    this.flags.insert(key, v);
                    cx.notify();
                })
            },
        )
    }

    fn pick(
        &self,
        key: &'static str,
        default: &'static str,
        options: Vec<(&'static str, &str)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let value = self.choice.get(key).copied().unwrap_or(default);
        segmented(
            &p,
            key,
            &value,
            options
                .into_iter()
                .map(|(v, l)| (v, SharedString::from(t(l).into_owned()), None))
                .collect(),
            move |v, _, cx| {
                page.update(cx, |this, cx| {
                    this.choice.insert(key, v);
                    cx.notify();
                })
            },
        )
    }

    fn go(&self, page: &'static str) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let st = self.state.clone();
        move |_, cx| {
            st.update(cx, |s, cx| {
                s.open_settings(SettingsTarget::User(page.into()), cx)
            })
        }
    }

    /// `Encryption.tsx`
    fn encryption(&self, p: &crate::theme::Palette) -> gpui::Div {
        parts::page().child(
            section(t("End-to-end encryption"))
                .description(t("Direct messages and groups can be end-to-end encrypted: only the people in the chat can read them, on devices they unlocked. Zrzur's servers keep only data they cannot read. Who talks to whom, and when, is still visible to the server."))
                .row(row("e2ee-off", t("Encryption is not available on this server.")).icon(L::Lock))
                .render(p),
        )
    }

    /// `Accessibility.tsx`
    fn accessibility(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let size = self.state.read(cx).text_size;
        let st = self.state.clone();
        parts::page()
            .child(
                section(t("Motion"))
                    .row(
                        row("ac-motion", t("Reduce motion"))
                            .icon(L::PersonStanding)
                            .description(format!(
                                "{} {}",
                                t("Swaps movement and zoom for short fades."),
                                if crate::ui::kit::motion::system_reduced() {
                                    t("Your device asks for less motion.")
                                } else {
                                    t("Your device allows full motion.")
                                }
                            ))
                            .control({
                                // `reduceMotion` in the kit's motion settings (ui/kit/motion.rs)
                                use crate::ui::kit::motion::{self, ReduceMotion};
                                let now = match motion::settings(cx).reduce {
                                    ReduceMotion::System => "system",
                                    ReduceMotion::On => "on",
                                    ReduceMotion::Off => "off",
                                };
                                segmented(
                                    &p,
                                    "reduce_motion",
                                    &now,
                                    vec![
                                        ("system", SharedString::from(t("Follow device").into_owned()), None),
                                        ("on", SharedString::from(t("Reduce").into_owned()), None),
                                        ("off", SharedString::from(t("Full").into_owned()), None),
                                    ],
                                    |v, _, cx| {
                                        let mut m = motion::settings(cx);
                                        m.reduce = match v {
                                            "on" => ReduceMotion::On,
                                            "off" => ReduceMotion::Off,
                                            _ => ReduceMotion::System,
                                        };
                                        motion::set_settings(m, cx);
                                    },
                                )
                            }),
                    )
                    .row(row("ac-anim", t("All animation settings")).icon(L::Sparkles).navigational().on_click(self.go("appearance")))
                    .render(&p),
            )
            .child(
                section(t("Reading"))
                    .row(row("ac-size", t("Message text size")).icon(L::CaseSensitive).control(
                        hrow()
                            .items_center()
                            .gap(px(12.))
                            .child(slider(&p, "ac-size-s", (size - 12.) / 8., 188., move |f, _, cx| {
                                let v = (12. + f * 8.).round();
                                st.update(cx, |s, cx| {
                                    if (s.text_size - v).abs() > 0.1 {
                                        s.set_text_size(v, cx)
                                    }
                                })
                            }))
                            .child(slider_value(&p, format!("{size:.0}px"))),
                    ))
                    .render(&p),
            )
            // (scrolling) the wheel's speed, smooth scrolling and the
            // scrollbars, on this device (ui/scrolling.rs)
            .child({
                use crate::ui::scrolling::{self, Bars, Speed};
                let now = scrolling::get();
                section(t("Scrolling"))
                    .row(
                        row("sc-speed", t("Scroll speed"))
                            .icon(L::ChevronsUpDown)
                            .description(t("How far one turn of the mouse wheel or a touchpad swipe moves."))
                            .control(segmented(
                                &p,
                                "scroll_speed",
                                &now.speed.key(),
                                vec![
                                    ("slower", SharedString::from(t("Slower").into_owned()), None),
                                    ("normal", SharedString::from(t("Normal").into_owned()), None),
                                    ("faster", SharedString::from(t("Faster").into_owned()), None),
                                ],
                                |v, _, cx| scrolling::set(scrolling::Scrolling { speed: Speed::from_key(v), ..scrolling::get() }, cx),
                            )),
                    )
                    .row(
                        row("sc-smooth", t("Smooth scrolling"))
                            .icon(L::Sparkles)
                            .description(t("Each turn of the wheel glides instead of jumping. Off while motion is reduced."))
                            .control(segmented(
                                &p,
                                "scroll_smooth",
                                &if now.smooth { "on" } else { "off" },
                                vec![
                                    ("on", SharedString::from(t("On").into_owned()), None),
                                    ("off", SharedString::from(t("Off").into_owned()), None),
                                ],
                                |v, _, cx| scrolling::set(scrolling::Scrolling { smooth: v == "on", ..scrolling::get() }, cx),
                            )),
                    )
                    .row(
                        row("sc-bars", t("Scrollbars"))
                            .icon(L::GripVertical)
                            .description(t("Drag one to move through a long chat. On hover, they show while you scroll or point at them."))
                            .control(segmented(
                                &p,
                                "scroll_bars",
                                &now.bars.key(),
                                vec![
                                    ("always", SharedString::from(t("Always").into_owned()), None),
                                    ("hover", SharedString::from(t("On hover").into_owned()), None),
                                    ("hidden", SharedString::from(t("Hidden").into_owned()), None),
                                ],
                                |v, _, cx| scrolling::set(scrolling::Scrolling { bars: Bars::from_key(v), ..scrolling::get() }, cx),
                            )),
                    )
                    .render(&p)
            })
            .child(
                section(t("Contrast"))
                    .row(
                        row("ac-contrast", t("High Contrast"))
                            .icon(L::SunMoon)
                            .description(t("Pure black and white with a bright accent, larger text, clear focus rings and underlined links, for low vision and bright screens."))
                            .control(self.switch("high_contrast", cx)),
                    )
                    .render(&p),
            )
    }

    /// `Keybinds.tsx`: the reference list with its keys.
    /// `Keybinds.tsx`: the rows of `crate::logic::keys::groups` with the
    /// keys in force (the person's own over the defaults); "Reset" clears
    /// the changed ones and binds the defaults again. A row with an id is a
    /// `ShortcutRow`: press its keys, then the new ones (see `kb_record`).
    /// `stop(next)`: end recording (the key listener goes) and show `next`.
    fn kb_stop(&mut self, next: Option<(ShortcutId, KbPhase)>, cx: &mut Context<Self>) {
        self.kb_listen = None;
        self.kb = next;
        cx.notify();
    }

    /// `record()`: the next key press is this shortcut's new combination;
    /// nothing else acts on it (`pauseShortcuts`, `stopPropagation`).
    fn kb_record(&mut self, id: ShortcutId, cx: &mut Context<Self>) {
        if matches!(self.kb, Some((r, KbPhase::Recording)) if r == id) {
            return self.kb_stop(None, cx);
        }
        let page = cx.entity().downgrade();
        self.kb_listen = Some(cx.intercept_keystrokes(move |ev, _, cx| {
            let k = ev.keystroke.clone();
            cx.stop_propagation();
            let _ = page.update(cx, |this, cx| this.kb_key(&k, cx));
        }));
        self.kb = Some((id, KbPhase::Recording));
        cx.notify();
    }

    /// `onKey`: read the press, check it, and save it or ask first.
    fn kb_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) {
        use zrzur_logic::keybinds::gpui_keys::key_like_from_gpui;
        use zrzur_logic::keybinds::keymap::{Platform, mac_of};
        use zrzur_logic::keybinds::keymap_rules::{
            CheckOptions, ReadCombo, check_combo, read_combo, set_combo,
        };
        let Some((id, KbPhase::Recording)) = self.kb.clone() else {
            return;
        };
        let m = &k.modifiers;
        let Some(like) = key_like_from_gpui(
            &k.key,
            k.key_char.as_deref(),
            m.control,
            m.alt,
            m.shift,
            m.platform,
            false,
        ) else {
            return;
        };
        let sys = Platform::current();
        match read_combo(&like, mac_of(sys)) {
            ReadCombo::Wait => {}
            ReadCombo::Cancel => self.kb_stop(None, cx),
            ReadCombo::Combo(combo) => {
                let map = crate::logic::keys::keymap();
                let ptt = crate::logic::stores()
                    .lock()
                    .keybinds
                    .ptt_key()
                    .map(str::to_owned);
                let check = check_combo(
                    id,
                    &combo,
                    &map,
                    sys,
                    CheckOptions {
                        ptt_key: ptt.as_deref(),
                        types_slash: like.key == "/",
                    },
                );
                if let Some(reason) = check.blocked {
                    self.kb_stop(Some((id, KbPhase::Refused { combo, reason })), cx);
                } else if check.clash.is_some() || check.warn.is_some() {
                    self.kb_stop(Some((id, KbPhase::Confirm { combo, check })), cx);
                } else {
                    kb_save(set_combo(&map, id, combo, sys), cx);
                    self.kb_stop(None, cx);
                }
            }
        }
    }

    /// `ShortcutRow`: the title, description and the note of the phase;
    /// the key caps are a button (recording shows "Press keys…" in the
    /// accent), with "reset to the default" beside a changed one.
    #[allow(clippy::too_many_arguments)]
    fn shortcut_row(
        &self,
        p: &crate::theme::Palette,
        (g, i): (usize, usize),
        id: ShortcutId,
        title: &'static str,
        description: Option<&'static str>,
        caps: gpui::AnyElement,
        cx: &mut Context<Self>,
    ) -> parts::Row {
        use zrzur_logic::keybinds::key_labels::{combo_keys, combo_label};
        use zrzur_logic::keybinds::keymap::{Platform, mac_of};
        use zrzur_logic::keybinds::keymap_rules::swap_shortcuts;
        let mac = mac_of(Platform::current());
        let label = |c: &Combo| combo_label(&combo_keys(c), mac).join(if mac { "" } else { "+" });
        let map = crate::logic::keys::keymap();
        let page = cx.entity();
        let phase = self
            .kb
            .as_ref()
            .filter(|(r, _)| *r == id)
            .map(|(_, ph)| ph.clone());
        let recording = matches!(phase, Some(KbPhase::Recording));
        let line = |s: String, color: gpui::Hsla| {
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(color)
                .child(s)
        };
        let mut notes = div().flex().flex_col().gap(px(4.));
        let mut any = false;
        if let Some(d) = description {
            notes = notes.child(t(d).into_owned());
            any = true;
        }
        // synced from a device where they differed: two shortcuts on the same keys
        if phase.is_none()
            && let Some(other) = map.conflicts.get(&id)
        {
            notes = notes.child(line(
                zrzur_i18n::t_args(
                    "Same keys as \u{201c}{0}\u{201d} on this device, so only one of them works. Choose other keys.",
                    &[("0", crate::ui::arg(kb_name(*other)))],
                ),
                p.danger,
            ));
            any = true;
        }
        match &phase {
            None => {}
            Some(KbPhase::Recording) => {
                notes = notes.child(line(
                    t("Press the new keys. Esc cancels.").into_owned(),
                    p.fg_primary,
                ));
                any = true;
            }
            Some(KbPhase::Refused { combo, reason }) => {
                let keys = label(combo);
                let add = if mac { "\u{2318}" } else { "Ctrl" };
                let msg = match reason {
                    Blocked::Browser => kb_note(
                        "Your browser keeps <0>{keys}</0> for itself. Choose other keys.",
                        &keys,
                        "",
                    ),
                    Blocked::System => kb_note(
                        "Your system keeps <0>{keys}</0> for itself. Choose other keys.",
                        &keys,
                        "",
                    ),
                    Blocked::Ptt => kb_note(
                        "<0>{keys}</0> is your push-to-talk key. Add {0} or choose another key.",
                        &keys,
                        add,
                    ),
                    Blocked::Typing => kb_note(
                        "<0>{keys}</0> is needed for typing. Add {0} or use an F key.",
                        &keys,
                        add,
                    ),
                };
                notes = notes.child(line(msg, p.danger));
                any = true;
            }
            Some(KbPhase::Confirm { combo, check }) => {
                let keys = label(combo);
                let mut col = div().flex().flex_col().gap(px(8.)).text_color(p.fg_primary);
                if let Some(other) = check.clash {
                    col = col.child(kb_note(
                        "<0>{keys}</0> is already used for \u{201c}{0}\u{201d}. Swap them?",
                        &keys,
                        &kb_name(other),
                    ));
                }
                if check.warn.is_some() {
                    col = col.child(kb_note(
                        "<0>{keys}</0> replaces a browser shortcut while Zrzur is open.",
                        &keys,
                        "",
                    ));
                }
                let (combo, check) = (combo.clone(), *check);
                let pg = page.clone();
                let yes = row_button(
                    p,
                    SharedString::from(format!("kb-yes-{g}-{i}")),
                    if check.clash.is_some() {
                        t("Swap")
                    } else {
                        t("Use anyway")
                    },
                    Variant::Filled,
                )
                .on_click(move |_, _, cx| {
                    // `confirm(current)`
                    let map = crate::logic::keys::keymap();
                    let sys = Platform::current();
                    let custom = match check.clash {
                        Some(other) => swap_shortcuts(&map, id, other, combo.clone(), sys),
                        None => zrzur_logic::keybinds::keymap_rules::set_combo(
                            &map,
                            id,
                            combo.clone(),
                            sys,
                        ),
                    };
                    kb_save(custom, cx);
                    pg.update(cx, |this, cx| this.kb_stop(None, cx));
                });
                let pg = page.clone();
                let no = row_button(
                    p,
                    SharedString::from(format!("kb-no-{g}-{i}")),
                    t("Cancel"),
                    Variant::Text,
                )
                .on_click(move |_, _, cx| pg.update(cx, |this, cx| this.kb_stop(None, cx)));
                col = col.child(hrow().gap(px(8.)).flex_wrap().child(yes).child(no));
                notes = notes.child(col);
                any = true;
            }
        }
        let accent = p.accent;
        let hover = p.fg_primary.opacity(0.07);
        let pg = page.clone();
        let button = div()
            .id(SharedString::from(format!("kb-keys-{g}-{i}")))
            .min_w(px(64.))
            .min_h(px(32.))
            .px(px(8.))
            .flex()
            .items_center()
            // its keys end where the fixed shortcuts' keys do
            .when_else(
                crate::ui::is_rtl(),
                |d| d.justify_start().ml(px(-9.)),
                |d| d.justify_end().mr(px(-9.)),
            )
            .rounded(px(8.))
            .border_1()
            .border_color(if recording {
                accent
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .on_click(move |_, _, cx| pg.update(cx, |this, cx| this.kb_record(id, cx)))
            .child(if recording {
                text(
                    t("Press keys…").into_owned(),
                    12.,
                    16.,
                    FontWeight::SEMIBOLD,
                    accent,
                )
                .into_any_element()
            } else {
                caps
            });
        let mut control = hrow().gap(px(4.)).items_center();
        if map.custom.contains(&id) {
            let pg = page.clone();
            control = control.child(
                parts::toolbar_button(
                    p,
                    SharedString::from(format!("kb-reset-{g}-{i}")),
                    L::RotateCcw,
                    16.,
                )
                .tooltip({
                    let tip = zrzur_i18n::t_args(
                        "Reset {0} to the default",
                        &[("0", crate::ui::arg(t(title).into_owned()))],
                    );
                    move |w, cx| crate::ui::kit::tooltip::tooltip(tip.clone())(w, cx)
                })
                .on_click(move |_, _, cx| {
                    // `resetShortcut`
                    let custom = zrzur_logic::keybinds::keymap_rules::reset_shortcut(
                        &crate::logic::keys::keymap(),
                        id,
                    );
                    kb_save(custom, cx);
                    pg.update(cx, |this, cx| this.kb_stop(None, cx));
                }),
            );
        }
        control = control.child(button);
        let mut r = row(SharedString::from(format!("kb-{g}-{i}")), t(title)).control(control);
        if any {
            r = r.description_el(notes);
        }
        r
    }

    fn keybinds(&self, cx: &mut Context<Self>) -> gpui::Div {
        use zrzur_logic::keybinds::key_labels::{combo_keys, combo_label};
        use zrzur_logic::keybinds::keymap::{Platform, mac_of};
        use zrzur_logic::keybinds::settings_list::KeyCap;
        let p = colors(cx);
        let mac = mac_of(Platform::current());
        let map = crate::logic::keys::keymap();
        let kbd = |k: &str| {
            div()
                .px(px(6.))
                .min_w(px(22.))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(crate::ui::kit::shape::field()))
                .bg(p.field)
                .border_1()
                .border_color(parts::field_border())
                .child(text(
                    k.to_owned(),
                    12.,
                    16.,
                    FontWeight::SEMIBOLD,
                    p.fg_secondary,
                ))
        };
        let keys = |combos: Vec<Vec<String>>| {
            let mut r = hrow().gap(px(8.)).items_center();
            for (i, combo) in combos.iter().enumerate() {
                if i > 0 {
                    r = r.child(text("/", 12., 16., FontWeight::NORMAL, p.fg_muted));
                }
                // `Keys`: always left to right (keys are not text)
                let mut c = div().flex().flex_row().gap(px(4.));
                for k in combo.iter() {
                    c = c.child(kbd(k));
                }
                r = r.child(c);
            }
            r
        };
        let page = cx.entity();
        let reset = untitled().row(
            row("kb-reset", t("Reset all shortcuts"))
                .icon(L::RotateCcw)
                .control(
                    row_button(&p, "kb-reset-b", t("Reset"), Variant::Tonal).on_click(
                        move |_, _, cx| {
                            // `resetAllShortcuts`
                            crate::logic::stores()
                                .lock()
                                .update("keybinds", |s| s.keybinds.custom.clear());
                            crate::logic::keys::rebind(cx);
                            page.update(cx, |_, cx| cx.notify());
                        },
                    ),
                ),
        );
        let mut out = parts::page()
            .child(reset.render(&p))
            .children(self.controllers.clone());
        for (g, group) in crate::logic::keys::groups(false).into_iter().enumerate() {
            let mut sec = section(t(group.title));
            for (i, r) in group.rows.into_iter().enumerate() {
                if let Some(id) = r.id {
                    let caps =
                        keys(vec![combo_label(&combo_keys(map.combo(id)), mac)]).into_any_element();
                    sec = sec.row(self.shortcut_row(
                        &p,
                        (g, i),
                        id,
                        r.title,
                        r.description,
                        caps,
                        cx,
                    ));
                    continue;
                }
                let combos: Vec<Vec<String>> = match r.id {
                    Some(id) => vec![combo_label(&combo_keys(map.combo(id)), mac)],
                    None => r
                        .keys
                        .iter()
                        .map(|combo| {
                            combo
                                .iter()
                                .map(|k| match k {
                                    KeyCap::Raw(s) => {
                                        combo_label(&[s.as_str()], mac).pop().unwrap_or_default()
                                    }
                                    KeyCap::Msgid(m) => t(m).into_owned(),
                                })
                                .collect()
                        })
                        .collect(),
                };
                let mut line = row(SharedString::from(format!("kb-{g}-{i}")), t(r.title))
                    .control(keys(combos));
                if let Some(d) = r.description {
                    line = line.description(t(d));
                }
                sec = sec.row(line);
            }
            out = out.child(sec.render(&p));
        }
        out
    }

    /// `SaveData.tsx`
    fn save_data(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let change = |id: &'static str, icon: L, s: &str| row(id, t(s)).icon(icon);
        parts::page()
            .child(
                untitled()
                    .description(t("For weak or metered internet."))
                    .row(
                        row("sd-on", t("On this device"))
                            .icon(L::CloudDownload)
                            .control(self.switch("save_data", cx)),
                    )
                    .render(&p),
            )
            .child(
                section(t("What changes while it is on"))
                    .row(change(
                        "sd-gif",
                        L::Film,
                        "GIFs and videos do not load or play until you tap them.",
                    ))
                    .row(change(
                        "sd-emoji",
                        L::FaceSlightlySmiling,
                        "Animated emoji show still.",
                    ))
                    .row(change(
                        "sd-camera",
                        L::Video,
                        "Your own camera is sent smaller.",
                    ))
                    .render(&p),
            )
    }

    /// `Advanced.tsx`
    fn advanced(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let setting =
            |key: &'static str, icon: L, title: &str, desc: &str, cx: &mut Context<Self>| {
                row(SharedString::from(format!("adv-{key}")), t(title))
                    .icon(icon)
                    .description(t(desc))
                    .control(self.switch(key, cx))
            };
        let display = section(t("Display"))
            .row(setting("compact_mode", L::List, "Compact mode", "Fit more messages on screen with tighter spacing.", cx))
            .row(setting(
                "profile_effects",
                L::Sparkles,
                "Show profile effects",
                "Effects, avatar decorations and nameplates people add to their profiles. Effects never play with reduced motion on.",
                cx,
            ))
            .row(setting(
                "name_styles",
                L::CaseSensitive,
                "Show name styles",
                "Fonts, colours and effects people chose for their names. Off shows every name plain.",
                cx,
            ));
        // (lane toggles) `Advanced.tsx` "Tabs", the desktop app's wording
        // (`isNative`): Ctrl, or ⌘ on a Mac
        let tabs_text = zrzur_i18n::t_args(
            "Keep several channels, conversations and servers open in tabs at the top. {mod}+click opens a place in a new tab, {mod}+T a new tab, Ctrl+Tab the next one and {mod}+1 to 9 a tab by its position. Saved on this device only.",
            &[(
                "mod",
                crate::ui::arg(if cfg!(target_os = "macos") {
                    "\u{2318}"
                } else {
                    "Ctrl"
                }),
            )],
        );
        let tabs = section(t("Tabs")).row(
            row("adv-tabs", t("Tabs"))
                .icon(L::AppWindow)
                .description(tabs_text)
                .control(self.switch("tabs", cx)),
        );
        let features = section(t("New features"))
            .row(setting(
                "video_tab",
                L::Play,
                "Video tab",
                "Watch a video or a live stream from YouTube, Kick, Twitch and 25 sites large, beside the chat. Adds “Watch large” under videos in messages.",
                cx,
            ))
            .row(setting(
                "own_window",
                L::AppWindow,
                "Open in a new window",
                "Open a channel or a tab in a window of its own, for a second screen beside a game.",
                cx,
            ));
        let dev = section(t("Developer tools")).row(setting(
            "copy_id",
            L::Copy,
            "Show “Copy ID” in context menus",
            "Copy the ID of a user, message, channel or server.",
            cx,
        ));
        // (release 27, B8) the crash log to the team, on a click only
        // (parity/crash_notice.rs `send`, the bug report channel)
        let crash_row = row("adv-crash-send", t("Send crash log")).icon(L::Bug);
        let crash_row = if crate::platform::crash::has_log() {
            let st = self.state.clone();
            crash_row
                .description(t("Sends the crash log with the app version and your system to the Zrzur team as a bug report. It holds no messages. Nothing is sent until you click."))
                .control(parts::button(&p, "adv-crash-send-b", t("Send"), Variant::Tonal).on_click(move |_, _, cx| crate::parity::crash_notice::send(&st, cx)))
        } else {
            crash_row.description(t("There is no crash log on this computer."))
        };
        let crash = section(t("Crash reports")).row(crash_row);
        parts::page()
            .child(display.render(&p))
            .child(tabs.render(&p))
            .child(features.render(&p))
            .child(crash.render(&p))
            .child(dev.render(&p))
    }

    /// `support/ContactSupport.tsx`
    fn support(&self, p: &crate::theme::Palette) -> gpui::Div {
        parts::page()
            .child(
                untitled()
                    .row(
                        row("sup-write", t("Write to support"))
                            .icon(L::Headset)
                            .description(t("Ask the Zrzur team about your account, payments, safety or anything else. We answer here."))
                            .navigational(),
                    )
                    .render(p),
            )
            .child(section(t("Your tickets")).row(row("sup-none", t("You haven't written to support yet.")).icon(L::Inbox)).render(p))
    }

    /// `Feedback.tsx`
    fn feedback(&self, p: &crate::theme::Palette) -> gpui::Div {
        parts::page().child(
            untitled()
                .row(
                    row("fb-bug", t("Report a bug"))
                        .icon(L::Bug)
                        .description(t("Send a bug or a private security report to the Zrzur team and follow its status. Verified reports earn Bug Hunter."))
                        .navigational()
                        // lane setx: the bug report form
                        .on_click(self.go("feedback/report")),
                )
                .row(
                    row("fb-idea", t("Suggest a feature or send feedback"))
                        .icon(L::MessageSquareText)
                        .description(t("Write to the Zrzur team. Your message is read by people and you get the answer in Contact support."))
                        .navigational()
                        // lane routes: Feedback.tsx starts the ticket on its topic
                        .on_click(self.go("support/new/feature")),
                )
                .render(p),
        )
    }

    /// `connections/Connections.tsx`: one section per service.
    fn connections(&self, p: &crate::theme::Palette) -> gpui::Div {
        let mut page = parts::page();
        for (name, icon) in [
            ("Steam", L::Gamepad2),
            // (lane icons) ServiceCards.tsx `ICONS`
            ("Twitch", L::Video),
            ("GitHub", L::Code),
            ("Battle.net", L::IdCardLanyard),
            ("Spotify", L::Music),
            ("Xbox", L::Gamepad2),
            ("PlayStation", L::Gamepad2),
            ("Bluesky", L::AtSign),
        ] {
            page = page.child(
                section(name)
                    .row(
                        row(
                            SharedString::from(format!("conn-{name}")),
                            crate::ui::tf(
                                "{0} can't be linked on this server yet.",
                                &[crate::ui::arg(name)],
                            ),
                        )
                        .icon(icon),
                    )
                    .render(p),
            );
        }
        page
    }

    /// Pages whose web content needs a feature the desktop app does not
    /// have yet: the web's empty state.
    fn empty(&self, p: &crate::theme::Palette, icon: L, title: &str) -> gpui::Div {
        parts::page().child(untitled().row(row("empty", t(title)).icon(icon)).render(p))
    }
}

impl Render for StaticPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        match self.page.as_str() {
            "encryption" => self.encryption(&p),
            "accessibility" => self.accessibility(cx),
            "keybinds" => self.keybinds(cx),
            "data" => self.save_data(cx),
            "advanced" => self.advanced(cx),
            "support" => self.support(&p),
            "feedback" | "reports" => self.feedback(&p),
            "connections" => self.connections(&p),
            "sounds" => super::notifications::sounds(&p),
            "activity" => self.empty(&p, L::Activity, "Not shared."),
            "connected-apps" => self.empty(&p, L::Bot, "No apps are connected to your account."),
            "server-profiles" => super::server_profiles::render(&self.state, &p, cx),
            "badges" => self.empty(
                &p,
                L::Award,
                "No badges yet. Each one below says how to earn it.",
            ),
            "stickers" => self.empty(&p, L::Sticker, "No stickers yet"),
            "camera" => self.empty(&p, L::Video, "Camera"),
            "screen" => self.empty(&p, L::MonitorUp, "Screen share"),
            "game-keys" => self.empty(&p, L::Keyboard, "Keys in games"),
            _ => div(),
        }
    }
}

/// (lane toggles) A switch of this page to its `Settings.ts` key.
fn store_key(key: &str) -> Option<&'static str> {
    Some(match key {
        "compact_mode" => "appearance:compact_mode",
        "profile_effects" => "appearance:profile_effects",
        "name_styles" => "appearance:name_styles",
        "tabs" => "advanced:tabs",
        "video_tab" => "advanced:video_tab",
        "own_window" => "advanced:own_window",
        "copy_id" => "advanced:copy_id",
        _ => return None,
    })
}

/// `save(store, custom)`: the new combinations into the keybinds store
/// (synced like the web's), then bound.
fn kb_save(custom: zrzur_logic::keybinds::keymap::CustomCombos, cx: &mut gpui::App) {
    let data = zrzur_logic::keybinds::keymap_rules::sync_data(&custom, None);
    crate::logic::stores()
        .lock()
        .update("keybinds", |s| s.keybinds.set_from_sync(&data));
    crate::logic::keys::rebind(cx);
}

/// A shortcut's title in the reader's language (`props.names[id]`).
fn kb_name(id: ShortcutId) -> String {
    crate::logic::keys::groups(false)
        .into_iter()
        .flat_map(|g| g.rows)
        .find(|r| r.id == Some(id))
        .map(|r| t(r.title).into_owned())
        .unwrap_or_else(|| id.as_str().to_owned())
}

/// A message with `<0>{keys}</0>` (`<bdi dir="ltr">`): the keys isolated
/// left to right inside the sentence.
fn kb_note(msgid: &str, keys: &str, other: &str) -> String {
    zrzur_i18n::t_args(
        msgid,
        &[("keys", crate::ui::arg(keys)), ("0", crate::ui::arg(other))],
    )
    .replace("<0>", "\u{2066}")
    .replace("</0>", "\u{2069}")
}

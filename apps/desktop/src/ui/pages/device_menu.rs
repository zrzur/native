//! (lane pagesx) `src/interface/navigation/channels/DeviceMenu.tsx` (with
//! `deviceChoices.ts`): the menu beside the microphone and headphones
//! buttons. Pick the device (a call changes over the same way voice
//! settings do it), the volume, and a way to the voice settings. The devices
//! are read again each time it opens.

use std::rc::Rc;

use gpui::{
    App, Entity, FontWeight, IntoElement, ParentElement, Pixels, Point, Styled, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;
use zrzur_voice::Settings;

use crate::state::{AppState, SettingsTarget};
use crate::ui::home_kit::{hrow, tok};
use crate::ui::menus::{self, Entry, Item, Menu};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Input,
    Output,
}

/// `cleanDeviceName`: without the USB ids Windows adds
/// ("Microphone (PD100X) (352f:010c)" → "Microphone (PD100X)")
pub fn clean_device_name(label: &str) -> String {
    let trimmed = label.trim_end();
    if let Some(open) = trimmed.rfind(" (")
        && trimmed.ends_with(')')
    {
        let inner = &trimmed[open + 2..trimmed.len() - 1];
        let hex4 = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_hexdigit());
        if let Some((a, b)) = inner.split_once(':')
            && hex4(a)
            && hex4(b)
        {
            return trimmed[..open].trim().to_owned();
        }
    }
    trimmed.trim().to_owned()
}

/// Opens the menu for one kind at `at` (the pointer, or the arrow button).
pub fn open(
    kind: DeviceKind,
    at: Point<Pixels>,
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) {
    crate::voice::refresh_devices(cx);
    let st = state.clone();
    let build: menus::Build = Rc::new(move |_, cx| build(kind, &st, cx));
    menus::open_at(at, Some(state), build, window, cx);
    // (lane fixJ) the chevron that opened it turns while it is open
    OPENED.with(|o| o.set(menus::open_serial(cx).map(|s| (kind, s))));
    menus::redraw_on_close();
}

thread_local! {
    static OPENED: std::cell::Cell<Option<(DeviceKind, u64)>> = const { std::cell::Cell::new(None) };
}

/// (lane fixJ) Whether this kind's menu is the one open now.
pub fn is_open(kind: DeviceKind, cx: &App) -> bool {
    OPENED
        .with(|o| o.get())
        .is_some_and(|(k, s)| k == kind && menus::open_serial(cx) == Some(s))
}

fn build(kind: DeviceKind, state: &Entity<AppState>, cx: &mut App) -> Menu {
    let input = kind == DeviceKind::Input;
    let v = crate::voice::get(cx);
    let vs = v.as_ref().map(|v| v.read(cx));
    let settings = vs.map(|v| v.settings().clone()).unwrap_or_default();
    let names = vs
        .map(|v| {
            if input {
                v.inputs.clone()
            } else {
                v.outputs.clone()
            }
        })
        .unwrap_or_default();
    let active = if input {
        settings.input.clone()
    } else {
        settings.output.clone()
    };
    let volume = if input {
        settings.input_volume
    } else {
        settings.output_volume
    };

    let mut entries: Vec<Entry> = vec![Entry::Custom(Rc::new(move |_, _| {
        // `Title`: 12/600 muted, upper case, 0.04em
        zrzur_ui_kit::start(div())
            .pt(px(6.))
            .px(px(10.))
            .pb(px(4.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_muted())
            .child(if input { t("Microphone") } else { t("Speaker") }.to_uppercase())
            .into_any_element()
    }))];
    // "default" first, then the others
    for name in std::iter::once(String::new()).chain(names.iter().cloned()) {
        let label = if name.is_empty() {
            t("Default").into_owned()
        } else {
            clean_device_name(&name)
        };
        let checked = name == active;
        let pick = name.clone();
        let mut item = Item::new(
            format!("device-{}-{name}", if input { "in" } else { "out" }),
            label,
        )
        .selected(checked)
        .on(move |_, cx| {
            if checked {
                return;
            }
            let pick = pick.clone();
            // in a call it changes there at once; otherwise the next call uses it
            crate::voice::update_settings(cx, move |s: &mut Settings| {
                if input {
                    s.input = pick;
                } else {
                    s.output = pick;
                }
            });
        });
        if checked {
            item = item.action("check");
        }
        entries.push(item.into());
    }
    if names.is_empty() {
        entries.push(Entry::Custom(Rc::new(|_, _| {
            div()
                .pt(px(4.))
                .px(px(10.))
                .pb(px(6.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(tok::fg_muted())
                .child(crate::ui::dir_text::says(t(
                    "Device names appear after you allow access once.",
                )))
                .into_any_element()
        })));
    }
    // the microphone's noise suppression, as Discord's "Input profile" (it was
    // only in Settings): the level now, its four choices beside it
    if input {
        entries.push(Entry::Divider);
        let current = settings.suppression;
        let levels = zrzur_voice::Suppression::ALL
            .into_iter()
            .map(|level| {
                let mut item = Item::new(
                    format!("device-ns-{level:?}"),
                    crate::ui::voice_settings::suppression_name(level),
                )
                .selected(level == current)
                .on(move |_, cx| {
                    crate::voice::update_settings(cx, move |s: &mut Settings| {
                        s.suppression = level
                    });
                });
                if level == current {
                    item = item.action("check");
                }
                item.into()
            })
            .collect();
        entries.push(Entry::Sub(
            Item::new("device-noise", t("Noise suppression").into_owned())
                .sub(crate::ui::voice_settings::suppression_name(current)),
            levels,
        ));
    }
    entries.push(Entry::Divider);
    // `SliderRow`: the label, then the slider (0..200 %, the desktop's range)
    entries.push(Entry::Custom(Rc::new(move |_, cx| {
        let p = crate::ui::colors(cx);
        zrzur_ui_kit::start(v_flex())
            .gap(px(6.))
            .pt(px(6.))
            .px(px(10.))
            .pb(px(8.))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tok::fg_secondary())
            .child(
                if input {
                    t("Input volume")
                } else {
                    t("Output volume")
                }
                .into_owned(),
            )
            .child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(crate::ui::settings::parts::slider(
                        &p,
                        if input {
                            "device-in-volume"
                        } else {
                            "device-out-volume"
                        },
                        volume / 2.,
                        212.,
                        move |f, _, cx| {
                            let v = (f * 20.).round() / 10.;
                            crate::voice::update_settings(cx, move |s: &mut Settings| {
                                if input {
                                    s.input_volume = v;
                                } else {
                                    s.output_volume = v;
                                }
                            });
                            menus::refresh(cx);
                        },
                    ))
                    .child(crate::ui::settings::parts::slider_value(
                        &p,
                        format!("{:.0}%", volume * 100.),
                    )),
            )
            .into_any_element()
    })));
    entries.push(Entry::Divider);
    let st = state.clone();
    entries.push(
        Item::new("device-voice-settings", t("Voice settings").into_owned())
            .icon("sliders-horizontal")
            .on(move |_, cx| {
                st.update(cx, |s, cx| {
                    s.open_settings(SettingsTarget::User("voice".into()), cx)
                })
            })
            .into(),
    );
    let mut menu = Menu::new(entries);
    menu.min_w = 300.;
    menu.max_w = Some(300.);
    // above the account card, as the web's floating menu over the dock
    menu.anchor = gpui::Anchor::BottomLeft;
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_names() {
        assert_eq!(
            clean_device_name("Microphone (PD100X) (352f:010c)"),
            "Microphone (PD100X)"
        );
        assert_eq!(
            clean_device_name("Speakers (Realtek)"),
            "Speakers (Realtek)"
        );
    }
}

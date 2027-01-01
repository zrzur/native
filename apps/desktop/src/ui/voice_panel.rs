//! The voice part of the account card while in a call (the web's
//! `AccountBar.tsx` `VoiceSection`: `VoicePanel`, `VoiceHead`,
//! `VoiceStatus` with `SignalBars`, `VoiceLocation`, the disconnect
//! `controlButton`, and `VoiceActions`). The mute and deafen buttons of
//! the call view live here too.

use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Disableable as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_voice::Signal;

use super::frame::{icon, tok};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::voice::{self, Phase, VoiceState};

/// The web's `SignalBars`: three rounded bars (40, 70, 100 %), green when
/// connected, amber while connecting, red when the connection is lost.
pub fn signal_bars(phase: Phase, signal: Option<Signal>, size: f32) -> impl IntoElement {
    let lost = phase == Phase::Connected && signal == Some(Signal::Lost);
    let color = match phase {
        Phase::Connected if lost => tok::danger(),
        Phase::Connected => tok::presence_online(),
        _ => tok::status_warning(),
    };
    let inner = size - size / 4.;
    let bars = move |pulse: Option<f32>| {
        crate::ui::kit::hrow()
            .flex_none()
            .size(px(size))
            .py(px(size / 8.))
            .items_end()
            .justify_center()
            .gap(px(size / 8.))
            .children(
                [0.4f32, 0.7, 1.]
                    .into_iter()
                    .enumerate()
                    .map(move |(i, h)| {
                        // connecting: zSignalPulse 1.2s ease-in-out, 1 → .35 → 1,
                        // each bar 150 ms behind the one before (lane motion)
                        let o = pulse.map(|t| {
                            const STOPS: [(f32, f32); 3] = [(0., 1.), (0.5, 0.35), (1., 1.)];
                            let p = (t - i as f32 * 150. / 1200.).rem_euclid(1.);
                            crate::ui::kit::presence::keyframes_eased(
                                &STOPS,
                                p,
                                crate::ui::kit::presence::Curve::EaseInOut,
                            )
                        });
                        div()
                            .w(px(size / 5.))
                            .h(px(inner * h))
                            .rounded_full()
                            .bg(color)
                            .when(lost && i > 0, |d| d.opacity(0.3))
                            .when_some(o, |d, o| d.opacity(o))
                    }),
            )
    };
    if !matches!(phase, Phase::Connecting | Phase::Reconnecting) {
        return bars(None).into_any_element();
    }
    crate::ui::kit::presence::looping(
        div().flex_none(),
        ("signal-pulse", size as usize),
        1200,
        crate::ui::kit::presence::Curve::Linear,
        0.,
        move |d, t| d.child(bars(Some(t))),
    )
}

/// `voiceAction`: a 32 px tile in the call's row of actions.
fn action(
    id: &'static str,
    glyph: &'static str,
    label: String,
    disabled: bool,
    pressed: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(8.))
        .text_color(if pressed {
            gpui::white()
        } else {
            tok::fg_secondary()
        })
        .bg(if pressed {
            tok::accent()
        } else {
            tok::fg_primary().opacity(0.07)
        })
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled && !pressed, |d| {
            d.cursor_pointer().hover(|d| {
                d.text_color(tok::fg_primary())
                    .bg(tok::fg_primary().opacity(0.12))
            })
        })
        .when(!disabled && pressed, |d| d.cursor_pointer())
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        // (lane fixJ) the icon rises on hover and gives in on a press
        .relative()
        .child(crate::ui::kit::alive::layer(
            id,
            crate::ui::kit::alive::Feel::lift(),
            move |pose| {
                icon(glyph, 20.)
                    .transform(pose.transformation())
                    .into_any_element()
            },
        ))
        .when(!disabled, |d| d.child(crate::ui::kit::alive::sensor(id)))
}

/// The voice section, or nothing when not in a call. Goes inside the
/// account card, above the account row.
pub fn render(state: &Entity<AppState>, cx: &App) -> Option<AnyElement> {
    let v = voice::get(cx)?;
    let vs = v.read(cx);
    let channel = vs.channel.clone()?;
    let sharing = vs.sharing();
    // (27.0.1) the share picker's listers are no longer made ahead for the
    // whole call: each holds a graphics device (tens of MB) for 10 minutes.
    // Hovering or pressing the share button still makes them (`prewarm`).
    let camera = vs.camera_on();
    let soundboard_open = vs.soundboard_open;
    let s = state.read(cx);
    let rtl = super::is_rtl();
    let controls_room = super::modals::voice_dialogs::controls_room(s, &channel);
    // until the call is connected a click would be ignored, so say so
    let not_ready = vs.phase != Phase::Connected;
    let can = |perm| zrzur_core::permissions::can(&s.store, &channel, perm);
    let video_allowed = can(zrzur_core::permissions::Permission::Video);
    let camera_disabled = not_ready || (!video_allowed && !camera);
    let screen_disabled = not_ready || (!video_allowed && !sharing);
    let soundboard_allowed = can(zrzur_core::permissions::Permission::UseSoundboard);
    let soundboard_disabled = not_ready || !vs.can_speak || !soundboard_allowed;
    let room_locked = matches!(s.store.channels.get(&channel), Some(v0::Channel::TextChannel { voice: Some(info), .. }) if info.locked);
    let (name, server) = match s.store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { name, server, .. }) => {
            let server_name = s.store.servers.get(server).map(|sv| sv.name.clone());
            (name.clone(), Some((server.clone(), server_name)))
        }
        Some(v0::Channel::Group { name, .. }) => (name.clone(), None),
        Some(ch @ v0::Channel::DirectMessage { .. }) => (
            s.store
                .dm_partner(ch)
                .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                .unwrap_or_default(),
            None,
        ),
        _ => (String::new(), None),
    };
    let (status_text, color) = match vs.phase {
        Phase::Connected if vs.signal == Some(Signal::Lost) => {
            (t("Voice connected"), tok::danger())
        }
        Phase::Connected => (t("Voice connected"), tok::presence_online()),
        Phase::Reconnecting => (t("Reconnecting"), tok::status_warning()),
        Phase::Disconnected => (t("Disconnected"), tok::danger()),
        _ => (t("Connecting"), tok::status_warning()),
    };
    let route = match &server {
        Some((sid, _)) => Route::Channel {
            server: sid.clone(),
            channel: channel.clone(),
        },
        None => Route::Conversation(channel.clone()),
    };
    // each part in its own direction, joined by " / "
    let place = match &server {
        Some((_, Some(sname))) => format!("\u{2068}{name}\u{2069} / \u{2068}{sname}\u{2069}"),
        _ => name,
    };
    let in_server = server.is_some();
    // CommentaryShareQuality: beside a commentator's share button, the
    // quality the room allows, and on a free server what Level 3 gives
    let share_quality = vs.share_cap.filter(|_| video_allowed).map(|cap| {
        let label = |cap: u32| {
            if cap == 720 {
                "720p · 30 FPS"
            } else {
                "1080p · 60 FPS"
            }
        };
        // `perks().top?.tournament_screen_quality`, 1080 when not known
        let top = 1080;
        crate::ui::kit::hrow()
            .id("commentary-share-quality")
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(4.))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(tok::fg_secondary())
            .tooltip(crate::ui::kit::tooltip::tooltip(crate::ui::tf(
                "Screen share in the commentary room: up to {0}",
                &[crate::ui::arg(label(cap))],
            )))
            .child(div().child(format!("\u{2066}{}\u{2069}", label(cap))))
            .when(cap < top, |d| {
                d.child(
                    div()
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(tok::fg_muted())
                        .child(crate::ui::tf(
                            "{0} with Level 3",
                            &[crate::ui::arg(label(top))],
                        )),
                )
                .child(crate::ui::pages::tournaments::parts::level_lock(
                    state,
                    server.as_ref().map(|(id, _)| id.clone()),
                    3,
                ))
            })
    });
    let activities = (!super::voice_mode::on())
        .then(|| super::room_apps::panel_button(state, vs, cx))
        .flatten();
    let st = state.clone();
    // voiceTarget: 4 px 6 px inside, pulled 6 px to the start
    let target = |id: &'static str| {
        div()
            .id(id)
            .max_w_full()
            .flex()
            .flex_col()
            .when(!rtl, |d| d.items_start())
            .when(rtl, |d| d.items_end())
            .px(px(6.))
            .py(px(2.))
            .when(!rtl, |d| d.ml(px(-6.)))
            .when(rtl, |d| d.mr(px(-6.)))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::fg_primary().opacity(0.06)))
    };
    let details_open = super::voice::connection::is_open();
    Some(
        v_flex()
            .relative()
            .flex_none()
            .child(super::voice::connection::probe())
            .children(super::voice::connection::render(state, cx))
            // (lane functest) the soundboard card above, as the web's AccountBar
            .children(super::voice::soundboard::dock(state, cx))
            // your room's controls, right above the card (AccountBar.tsx)
            .children(super::modals::voice_dialogs::room_panel_dock(cx))
            .gap(px(6.))
            .pt(px(8.))
            .pb(px(10.))
            .when(!rtl, |d| d.pl(px(8.)).pr(px(6.)))
            .when(rtl, |d| d.pr(px(8.)).pl(px(6.)))
            .border_b_1()
            .border_color(tok::border_subtle())
            // (0072) the activity you are in, above the call
            .children(
                (!super::voice_mode::on())
                    .then(|| super::activity::shown::line(state, &super::colors(cx), cx))
                    .flatten(),
            )
            .child(
                crate::ui::kit::hrow()
                    .gap(px(4.))
                    .min_w_0()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .when(!rtl, |d| d.items_start())
                            .when(rtl, |d| d.items_end())
                            .child(
                                target("voice-status")
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        t("Connection details").into_owned(),
                                    ))
                                    // like Discord: "Voice connected" opens the connection's details
                                    .when(details_open, |d| d.bg(tok::fg_primary().opacity(0.06)))
                                    .on_click({
                                        let st = state.clone();
                                        move |_, _, cx| {
                                            if !not_ready {
                                                super::voice::connection::toggle(&st, cx)
                                            }
                                        }
                                    })
                                    .child(
                                        crate::ui::kit::hrow()
                                            .min_w_0()
                                            .gap(px(6.))
                                            .text_size(px(13.))
                                            .line_height(px(16.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color)
                                            .child(signal_bars(vs.phase, vs.signal, 16.))
                                            .child(status_text.into_owned())
                                            // the voice server this call is on ("Frankfurt")
                                            .children(super::voice::connection::region_name(
                                                state, cx,
                                            )),
                                    ),
                            )
                            .child(
                                target("voice-location")
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        t("Return to voice channel").into_owned(),
                                    ))
                                    .on_click(move |_, _, cx| {
                                        st.update(cx, |s, cx| s.navigate(route.clone(), cx))
                                    })
                                    .child(
                                        div()
                                            .max_w_full()
                                            .truncate()
                                            .text_size(px(11.))
                                            .line_height(px(14.))
                                            .text_color(tok::fg_muted())
                                            .child(place),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("voice-disconnect")
                            .relative()
                            .flex_none()
                            .size(px(32.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(tok::danger())
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Disconnect").into_owned(),
                            ))
                            .on_click(|_, _, cx| voice::leave(cx))
                            // (lane fixJ) Discord's hang up rocks as the pointer arrives
                            .child(crate::ui::kit::alive::layer(
                                "voice-disconnect",
                                crate::ui::kit::alive::Feel::wiggle(),
                                |pose| {
                                    icon("call-end", 20.)
                                        .transform(pose.transformation())
                                        .into_any_element()
                                },
                            ))
                            .child(crate::ui::kit::alive::sensor("voice-disconnect")),
                    ),
            )
            // (fixU) in the person's language, never the raw error
            .when_some(vs.error.as_deref().map(voice::error_text), |d, e| {
                d.child(div().text_size(px(11.)).text_color(tok::danger()).child(e))
            })
            .child(
                crate::ui::kit::hrow()
                    .gap(px(6.))
                    .child(
                        action(
                            "voice-camera",
                            if camera {
                                "call-camera"
                            } else {
                                "call-camera-off"
                            },
                            if camera {
                                t("Stop camera")
                            } else {
                                t("Start camera")
                            }
                            .into_owned(),
                            camera_disabled,
                            camera,
                        )
                        .on_click(move |_, _, cx| {
                            if !camera_disabled {
                                voice::toggle_camera(cx)
                            }
                        }),
                    )
                    .child(
                        action(
                            "voice-screen",
                            "call-share",
                            if sharing {
                                t("Stop sharing")
                            } else {
                                t("Share screen")
                            }
                            .into_owned(),
                            screen_disabled,
                            sharing,
                        )
                        // (fixW) the picker's list and previews start on the hover
                        .on_hover(move |hovered, _, _| {
                            if *hovered && !screen_disabled && !sharing {
                                super::voice::screen::prewarm();
                            }
                        })
                        .on_click({
                            let st = state.clone();
                            move |_, _, cx| {
                                if !screen_disabled {
                                    super::voice::screen::toggle(&st, cx)
                                }
                            }
                        }),
                    )
                    // Zrzur Voice is only for talking: no activities there
                    .children(activities.map(|(label, inside, press)| {
                        action(
                            "voice-activities",
                            super::room_apps::CALL_SIGN,
                            label,
                            not_ready,
                            inside,
                        )
                        .on_click(move |_, _, cx| {
                            if !not_ready {
                                press(cx)
                            }
                        })
                    }))
                    .children(share_quality)
                    // Zrzur Voice is only for talking: no soundboard there
                    .when(in_server && !super::voice_mode::on(), |d| {
                        d.child(
                            action(
                                "voice-sounds",
                                "call-sound",
                                if soundboard_allowed {
                                    t("Soundboard")
                                } else {
                                    t("Missing permission")
                                }
                                .into_owned(),
                                soundboard_disabled,
                                soundboard_open,
                            )
                            .on_click({
                                let st = state.clone();
                                move |_, _, cx| {
                                    if !soundboard_disabled {
                                        super::voice::connection::close(cx);
                                        super::modals::voice_dialogs::close_room_panel(cx);
                                        super::voice::soundboard::toggle(&st, cx)
                                    }
                                }
                            }),
                        )
                    })
                    // your own temporary room: its controls
                    .when(controls_room, |d| {
                        d.child(
                            action(
                                "voice-room",
                                if room_locked {
                                    "call-lock"
                                } else {
                                    "call-lock-open"
                                },
                                t("Room controls").into_owned(),
                                false,
                                super::modals::voice_dialogs::room_panel_open(),
                            )
                            .on_click({
                                let st = state.clone();
                                move |_, window, cx| {
                                    super::voice::connection::close(cx);
                                    crate::voice::set_soundboard_open(false, cx);
                                    super::modals::voice_dialogs::toggle_room_panel(&st, window, cx)
                                }
                            }),
                        )
                    }),
            )
            .into_any_element(),
    )
}

/// What the panel says, and in which colour
pub fn status(vs: &VoiceState, p: &Palette) -> (String, Hsla) {
    match vs.phase {
        Phase::Connecting | Phase::Idle => (t("Connecting").into_owned(), p.warning),
        Phase::Reconnecting => (t("Reconnecting…").into_owned(), p.warning),
        Phase::Disconnected => (t("Disconnected").into_owned(), p.error),
        Phase::Connected => match vs.signal {
            Some(Signal::Poor) => (t("Voice connected").into_owned(), p.warning),
            Some(Signal::Lost) => (t("Voice connected").into_owned(), p.error),
            _ => (t("Voice connected").into_owned(), p.success),
        },
    }
}

fn signal_icon(vs: &VoiceState) -> Icon {
    let icon = match (vs.phase, vs.signal) {
        (Phase::Connected, Some(Signal::Excellent) | None) => L::SignalHigh,
        (Phase::Connected, Some(Signal::Good)) => L::SignalMedium,
        (Phase::Connected, Some(Signal::Poor)) => L::SignalLow,
        (Phase::Connected, Some(Signal::Lost)) => L::SignalZero,
        _ => L::Signal,
    };
    Icon::new(icon)
}

/// The connection quality in words (tooltip and the call view)
pub fn signal_text(signal: Option<Signal>) -> Option<String> {
    Some(match signal? {
        Signal::Excellent | Signal::Good => t("Good").into_owned(),
        Signal::Poor => t("Weak").into_owned(),
        Signal::Lost => t("Bad").into_owned(),
    })
}

/// Mute / unmute your microphone
pub fn mute_button(
    state: &Entity<AppState>,
    vs: &VoiceState,
    p: &Palette,
    id: &'static str,
) -> Button {
    let muted = vs.muted() || vs.deafened() || !vs.can_speak;
    let st = state.clone();
    Button::new(id)
        .ghost()
        .small()
        .icon(
            Icon::new(if muted { L::MicOff } else { L::Mic }).text_color(if muted {
                p.error
            } else {
                p.fg_secondary
            }),
        )
        .tooltip(if muted {
            t("Unmute").into_owned()
        } else {
            t("Mute").into_owned()
        })
        .disabled(!vs.can_speak)
        .on_click(move |_, _, cx| voice::toggle_mute(&st, cx))
}

/// Deafen / undeafen
pub fn deafen_button(
    state: &Entity<AppState>,
    vs: &VoiceState,
    p: &Palette,
    id: &'static str,
) -> Button {
    let deaf = vs.deafened();
    let st = state.clone();
    Button::new(id)
        .ghost()
        .small()
        .icon(
            Icon::new(if deaf { L::HeadphoneOff } else { L::Headphones }).text_color(if deaf {
                p.error
            } else {
                p.fg_secondary
            }),
        )
        .tooltip(if deaf {
            t("Undeafen").into_owned()
        } else {
            t("Deafen").into_owned()
        })
        .on_click(move |_, _, cx| voice::toggle_deafen(&st, cx))
}

/// Leave the call
pub fn leave_button(id: &'static str) -> Button {
    Button::new(id)
        .danger()
        .small()
        .icon(Icon::new(L::PhoneOff))
        .tooltip(t("Disconnect").into_owned())
        .on_click(move |_, _, cx| voice::leave(cx))
}

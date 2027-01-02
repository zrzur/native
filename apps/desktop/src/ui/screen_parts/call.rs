//! (lane voicex) Screen layout's call part, ported from the web's
//! `src/interface/screenLayout/CallPane.tsx` and `CallPeople.tsx`: the call
//! you are in, read across the room at a glance (streamers keep Zrzur on a
//! tall screen beside the game). The room's name (click: go to the call),
//! your mute, deafen, streamer mode and leave; then one row per person with
//! a green ring while they speak and a mark when they are muted or do not
//! hear. The people come from the call itself.

use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::{AppState, Route};
use crate::ui::frame::tok;
use crate::ui::menus::icons::icon;
use crate::voice::Phase;

fn empty() -> AnyElement {
    v_flex()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .p(px(16.))
        .text_color(tok::fg_muted())
        .text_size(px(13.))
        .child(icon("waveform", 28., tok::fg_muted()))
        .child(div().text_color(tok::fg_primary()).text_size(px(14.)).font_weight(gpui::FontWeight::BOLD).child(t("You are not in a call").into_owned()))
        .child(
            div()
                .max_w(px(320.))
                .text_center()
                .child(crate::ui::dir_text::says(t("Join a voice channel and who is in it shows here: who speaks, who is muted, and your own controls."))),
        )
        .into_any_element()
}

/// One of the 38 px controls: `on` (accent) or `off` (danger) marks it
fn control(
    id: &'static str,
    glyph: &'static str,
    label: String,
    on: bool,
    off: bool,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let p_on = tok::accent();
    let color = if off {
        tok::danger()
    } else if on {
        tok::icon_active()
    } else {
        tok::fg_primary()
    };
    div()
        .id(id)
        .flex_none()
        .size(px(38.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(if on {
            p_on.opacity(0.14)
        } else {
            tok::bg_raised()
        })
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer().hover(|d| d.bg(tok::nav_hover()))
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(label))
        .child(icon(glyph, 20., color))
}

/// `CallPane`
pub fn render(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let Some(v) = crate::voice::get(cx) else {
        return empty();
    };
    let vs = v.read(cx);
    let Some(channel) = vs.channel.clone() else {
        return empty();
    };
    let s = state.read(cx);
    let connected = vs.phase == Phase::Connected;
    let (name, server) = match s.store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { name, server, .. }) => (name.clone(), Some(server.clone())),
        Some(_) => (
            crate::ui::tabs::label(s, &format!("/channel/{channel}"), false).name,
            None,
        ),
        None => (String::new(), None),
    };
    let where_ = if connected {
        server
            .as_deref()
            .and_then(|sv| s.store.servers.get(sv))
            .map(|sv| sv.name.clone())
            .unwrap_or_else(|| t("Call").into_owned())
    } else {
        t("Connecting…").into_owned()
    };
    let unmuted = !vs.muted();
    let deaf = vs.deafened();
    let streamer = crate::logic::stores().lock().settings.streamer_mode();
    let route = match &server {
        Some(sv) => Route::Channel {
            server: sv.clone(),
            channel: channel.clone(),
        },
        None => Route::Conversation(channel.clone()),
    };
    let (st_go, st_mute, st_deaf) = (state.clone(), state.clone(), state.clone());
    let rtl = crate::ui::is_rtl();
    let head = crate::ui::kit::hrow()
        .flex_none()
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .child(
            crate::ui::kit::hrow()
                .id("call-part-room")
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .px(px(6.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Go to the call").into_owned(),
                ))
                .on_click(move |_, _, cx| {
                    let r = route.clone();
                    st_go.update(cx, |s, cx| s.navigate(r, cx));
                })
                .child(
                    div()
                        .flex_none()
                        .size(px(10.))
                        .rounded_full()
                        .bg(if connected {
                            tok::presence_online()
                        } else {
                            tok::status_warning()
                        }),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .when(rtl, |d| d.items_end())
                        .child(
                            div()
                                .truncate()
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(tok::fg_primary())
                                .child(name),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(tok::fg_muted())
                                .child(where_),
                        ),
                ),
        )
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(6.))
                .child(
                    control(
                        "call-part-mute",
                        if unmuted { "call-mic" } else { "call-mic-off" },
                        if unmuted { t("Mute") } else { t("Unmute") }.into_owned(),
                        false,
                        !unmuted,
                        !vs.can_speak,
                    )
                    .on_click(move |_, _, cx| crate::voice::toggle_mute(&st_mute, cx)),
                )
                .child(
                    control(
                        "call-part-deafen",
                        if deaf {
                            "call-headphones-off"
                        } else {
                            "call-headphones"
                        },
                        if deaf { t("Undeafen") } else { t("Deafen") }.into_owned(),
                        false,
                        deaf,
                        false,
                    )
                    .on_click(move |_, _, cx| crate::voice::toggle_deafen(&st_deaf, cx)),
                )
                .child(
                    control(
                        "call-part-streamer",
                        if streamer { "eye-slash" } else { "eye" },
                        if streamer {
                            t("Streamer mode is on: private details are hidden")
                        } else {
                            t("Streamer mode: hide private details")
                        }
                        .into_owned(),
                        streamer,
                        false,
                        false,
                    )
                    .on_click(move |_, _, cx| {
                        crate::ui::stream_privacy::toggle(cx);
                    }),
                )
                .child(
                    div()
                        .id("call-part-leave")
                        .flex_none()
                        .size(px(38.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(tok::danger_strong())
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::danger_strong().opacity(0.85)))
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Leave the call").into_owned(),
                        ))
                        .child(icon("call-end", 20., gpui::white()))
                        .on_click(|_, _, cx| crate::voice::leave(cx)),
                ),
        );
    let people = connected.then(|| people(state, &channel, server.as_deref(), cx));
    v_flex()
        .flex_1()
        .size_full()
        .min_h_0()
        .child(head)
        .children(people)
        .into_any_element()
}

/// `CallPeople`: one row per person, 190 px at least, as many across as fit
fn people(state: &Entity<AppState>, channel: &str, server: Option<&str>, cx: &App) -> AnyElement {
    let Some(v) = crate::voice::get(cx) else {
        return div().into_any_element();
    };
    let vs = v.read(cx);
    let s = state.read(cx);
    let p = crate::ui::colors(cx);
    let me = vs.me.clone().unwrap_or_default();
    let voice_list = s.store.voice.get(channel);
    let mut ids = vec![me.clone()];
    ids.extend(vs.people.iter().map(|p| p.id.clone()));
    let mut grid = crate::ui::kit::hrow()
        .id("call-part-people")
        .flex_wrap()
        .items_start()
        .gap(px(4.))
        .p(px(6.));
    for id in ids {
        let is_me = id == me;
        let speaking = vs.is_speaking(&id);
        let muted = if is_me {
            vs.muted() || !vs.can_speak
        } else {
            vs.people
                .iter()
                .find(|x| x.id == id)
                .is_some_and(|x| x.muted)
        };
        let deafened = if is_me {
            vs.deafened()
        } else {
            voice_list
                .and_then(|l| l.iter().find(|x| x.id == id))
                .is_some_and(|x| !x.is_receiving)
        };
        let name = crate::ui::people::name_in(&s.store, &id, server);
        let url = crate::ui::avatar::user_avatar(s, &id, server);
        let green = tok::presence_online();
        grid = grid.child(
            crate::ui::kit::hrow()
                .flex_basis(px(190.))
                .flex_grow(1.)
                .min_w_0()
                .gap(px(10.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(8.))
                .when(speaking, |d| d.bg(green.opacity(0.12)))
                .child({
                    let still = crate::ui::profile::worn::still_of(s, &id);
                    let face = crate::ui::profile::worn::with_still(
                        still.as_deref(),
                        36.,
                        crate::ui::avatar::avatar(url, 36., &p, None).into_any_element(),
                    );
                    // (lane motion) `outline-color 0.08s linear`
                    crate::ui::kit::presence::tweened(
                        gpui::SharedString::from(format!("call-person-ring:{id}")),
                        if speaking { 1. } else { 0. },
                        80,
                        crate::ui::kit::presence::Curve::Linear,
                        move |k| {
                            div()
                                .flex_none()
                                .rounded_full()
                                .border_2()
                                .p(px(2.))
                                .m(px(-4.))
                                .border_color(green.opacity(k))
                                .child(face)
                                .into_any_element()
                        },
                    )
                })
                .child(
                    crate::ui::kit::hrow()
                        .flex_1()
                        .min_w_0()
                        .child(crate::ui::profile::name_style::name_in_look(
                            name,
                            crate::ui::profile::name_style::member_look(s, server, &id),
                            15.,
                            20.,
                            gpui::FontWeight::SEMIBOLD,
                            tok::fg_primary(),
                        )),
                )
                .child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .gap(px(4.))
                        .when(deafened, |d| {
                            d.child(
                                div()
                                    .id(gpui::SharedString::from(format!("deaf-{id}")))
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        t("Does not hear").into_owned(),
                                    ))
                                    .child(icon("call-headphones-off", 18., tok::danger())),
                            )
                        })
                        .when(muted && !deafened, |d| {
                            d.child(
                                div()
                                    .id(gpui::SharedString::from(format!("mute-{id}")))
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        t("Muted").into_owned(),
                                    ))
                                    .child(icon("call-mic-off", 18., tok::danger())),
                            )
                        }),
                ),
        );
    }
    div()
        .flex_1()
        .min_h_0()
        .child(grid.size_full().overflow_y_scroll())
        .into_any_element()
}

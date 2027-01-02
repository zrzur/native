//! Ringing in direct message and group calls (the web's
//! `ringing/CallRinging.tsx`): the incoming call cards at the top of the
//! window, with the ringtone while any rings (`voice::on_gateway` keeps the
//! list and the tone), and the caller's side: the outgoing tone while
//! people are rung, and when nobody answers the call ends with a short
//! message instead of sitting alone in it.

use std::cell::RefCell;

use gpui::{
    AnyElement, App, BoxShadow, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, hsla, point,
    prelude::FluentBuilder as _, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::{Arg, t, t_args};

use super::{icon, tok};
use crate::state::AppState;
use crate::ui::avatar::{avatar, file_url, user_avatar};
use crate::ui::{arg, colors, tf};
use crate::voice::{self, Phase, Ring};

thread_local! {
    /// The caller's tone while people are rung
    static OUT_TONE: RefCell<Option<zrzur_voice::sound::Sound>> = const { RefCell::new(None) };
}

/// A round 40 px answer button (`Button shape="round" size="icon"`)
fn answer(
    id: SharedString,
    glyph: &'static str,
    label: String,
    bg: gpui::Hsla,
    fg: gpui::Hsla,
    on: impl Fn(&mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .size(px(40.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        // (lane buttons) no icon in a circle (Maher): the kit button radius
        .rounded(px(crate::ui::kit::shape::button()))
        .bg(bg)
        .cursor_pointer()
        .hover(|d| d.opacity(0.9))
        .child(icon(glyph, 20., fg))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(move |_, _, cx| on(cx))
        .into_any_element()
}

fn card(state: &Entity<AppState>, ring: &Ring, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    let channel = s.store.channels.get(&ring.channel)?;
    let p = colors(cx);
    let caller = crate::ui::people::name_in(&s.store, &ring.initiator, None);
    let (name, picture, group) = match channel {
        v0::Channel::Group { name, icon, .. } => (
            name.clone(),
            icon.as_ref().and_then(|f| file_url(s, f)),
            true,
        ),
        _ => (caller.clone(), user_avatar(s, &ring.initiator, None), false),
    };
    let sub = if group {
        tf("{0} is calling the group", &[arg(caller)])
    } else {
        t("is calling you").into_owned()
    };
    let id = ring.channel.clone();
    let (st1, st2, st3) = (state.clone(), state.clone(), state.clone());
    let (c1, c2, c3) = (id.clone(), id.clone(), id.clone());
    let success = tok::presence_online();
    Some(
        crate::ui::kit::hrow()
            .id(SharedString::from(format!("ring:{id}")))
            .w_full()
            .gap(px(8.))
            .px(px(15.))
            .py(px(8.))
            .rounded(px(16.))
            .bg(tok::bg_popover())
            .border_1()
            .border_color(tok::border_subtle())
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.4),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(-8.),
                inset: false,
            }])
            .text_color(tok::fg_primary())
            .child({
                let face = avatar(picture, 48., &p, None).into_any_element();
                if group {
                    face
                } else {
                    crate::ui::profile::worn::around(s, &ring.initiator, 48., "ring", face, cx)
                }
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        crate::ui::kit::hrow().w_full().min_w_0().child(crate::ui::profile::name_style::name_in_look(
                            name,
                            if group {
                                Default::default()
                            } else {
                                crate::ui::profile::name_style::member_look(
                                    s,
                                    None,
                                    &ring.initiator,
                                )
                            },
                            15.,
                            20.,
                            FontWeight::SEMIBOLD,
                            tok::fg_primary()),
                        ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(tok::fg_secondary())
                            .truncate()
                            .child(sub),
                    ),
            )
            .child(
                crate::ui::kit::hrow()
                    .flex_none()
                    .gap(px(4.))
                    .child(answer(
                        SharedString::from(format!("ring-decline:{id}")),
                        "call-end",
                        t("Decline").into_owned(),
                        tok::danger_strong(),
                        gpui::white(),
                        move |cx| voice::decline_ring(&st1, &c1, cx),
                    ))
                    .child(answer(
                        SharedString::from(format!("ring-video:{id}")),
                        "call-camera",
                        t("Accept with video").into_owned(),
                        tok::bg_raised(),
                        tok::fg_primary(),
                        move |cx| {
                            accept(&st2, &c2, cx);
                            voice::want_video(&c2, cx);
                        },
                    ))
                    .child(answer(
                        SharedString::from(format!("ring-accept:{id}")),
                        "call-answer",
                        t("Accept").into_owned(),
                        success,
                        tok::bg_app(),
                        move |cx| accept(&st3, &c3, cx),
                    )),
            )
            // `scrimFadeIn .2s ease-out`: the card's fill comes in (lane motion)
            .map(|d| {
                let id = SharedString::from(format!("ring-in:{id}"));
                crate::ui::kit::presence::css_once(
                    d,
                    id,
                    200,
                    crate::ui::kit::presence::Curve::EaseOut,
                    |d, t| {
                        let mut bg = tok::bg_popover();
                        bg.a *= t;
                        d.bg(bg)
                    },
                )
            }),
    )
}

/// Join and open the conversation
fn accept(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    voice::accept_ring(state, channel, cx);
    let ch = channel.to_owned();
    state.update(cx, |s, cx| {
        s.navigate(crate::state::Route::Conversation(ch), cx)
    });
}

/// The incoming cards, over everything at the top centre; also runs the
/// caller's side. The shell draws this last (it is absolutely placed).
pub fn render(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    outgoing(state, window, cx);
    let v = voice::get(cx)?;
    let rings: Vec<Ring> = {
        let vs = v.read(cx);
        // (fixU) a Disconnected call there still shows a new ring
        let in_call_here = |c: &str| vs.channel.as_deref() == Some(c) && vs.session.active();
        vs.rings
            .iter()
            .filter(|r| !in_call_here(&r.channel))
            .cloned()
            .collect()
    };
    let cards: Vec<AnyElement> = rings.iter().filter_map(|r| card(state, r, cx)).collect();
    if cards.is_empty() {
        return None;
    }
    let vw = window.viewport_size().width / px(1.);
    let w = (vw - 32.).min(400.);
    Some(
        div()
            .absolute()
            .top(px(15.))
            .left(px((vw - w) / 2.))
            .w(px(w))
            .child(v_flex().gap(px(8.)).children(cards))
            .into_any_element(),
    )
}

/// The caller's side (`OutgoingRinging`)
fn outgoing(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let Some(v) = voice::get(cx) else { return };
    let (out, phase, channel, others_here, output) = {
        let vs = v.read(cx);
        (
            vs.outgoing.clone(),
            vs.phase,
            vs.channel.clone(),
            !vs.people.is_empty(),
            vs.settings().output.clone(),
        )
    };
    let Some(mut out) = out else {
        OUT_TONE.with(|t| t.borrow_mut().take());
        return;
    };
    // the caller left, moved to another call, or someone joined: nothing is rung any more
    if channel.as_deref() != Some(out.channel.as_str()) || others_here {
        v.update(cx, |vs, _| vs.outgoing = None);
        OUT_TONE.with(|t| t.borrow_mut().take());
        return;
    }
    // the server's ring ran out without an end event
    if out.at.is_some_and(|at| at.elapsed() >= voice::RING_TIMEOUT) && !out.ringing.is_empty() {
        let rung = std::mem::take(&mut out.ringing);
        out.missed.extend(rung);
        let o = out.clone();
        v.update(cx, |vs, _| vs.outgoing = Some(o));
    }
    let ringing = !out.ringing.is_empty() && phase == Phase::Connected;
    OUT_TONE.with(|t| {
        let mut t = t.borrow_mut();
        if ringing && t.is_none() {
            *t = voice::play_sound(voice::RINGTONE_OUT, &output, true);
        } else if !ringing {
            *t = None;
        }
    });
    // how it ended: everyone declined, or nobody answered
    if !out.ringing.is_empty() || (out.declined.is_empty() && out.missed.is_empty()) {
        return;
    }
    let declined = !out.declined.is_empty() && out.missed.is_empty();
    let other = {
        let s = state.read(cx);
        match s.store.channels.get(&out.channel) {
            Some(v0::Channel::DirectMessage { recipients, .. }) => {
                let me = s.store.me.clone().unwrap_or_default();
                recipients
                    .iter()
                    .find(|r| **r != me)
                    .map(|r| crate::ui::people::name_in(&s.store, r, None))
            }
            _ => None,
        }
    };
    let message = match (declined, other) {
        (true, Some(o)) => t_args("{other} declined the call.", &[("other", Arg::from(o))]),
        (true, None) => t("Everyone declined the call.").into_owned(),
        (false, Some(o)) => t_args("{other} didn't answer.", &[("other", Arg::from(o))]),
        (false, None) => t("Nobody answered.").into_owned(),
    };
    v.update(cx, |vs, _| vs.outgoing = None);
    OUT_TONE.with(|t| t.borrow_mut().take());
    voice::leave(cx);
    let _ = &window;
    crate::ui::kit::snackbar::notify(message, cx);
}

//! A call in a direct message or group, above the conversation and in the
//! page flow (the web's `dmCall/DmCallGate.tsx`, `DmCallStage.tsx` and the
//! desktop part of `DmCallRoom.tsx`):
//!
//! - others are in a call here, you are not: the join bar (who, for how
//!   long, Join with video, Join);
//! - you are in it: the stage (the tiles, and in its corner "Hide others",
//!   full screen while a screen is shared, and fold), or folded to one line
//!   (faces, the name, the time, mute, unfold, hang up).
//!
//! Mic, screen share and hang up are in the voice card of the sidebar: the
//! stage keeps only what it alone does.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_voice::VideoSource;

use super::tile;
use super::{icon, tok};
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::colors;
use crate::voice::{self, Phase};

/// The stage's height (px) and its limits (`dmCallView.ts`)
pub const STAGE_MIN: f32 = 160.;
pub const STAGE_DEFAULT: f32 = 320.;

/// The stage never takes more than this share of the window
pub const STAGE_MAX_SHARE: f32 = 0.7;

/// The stage's height and whether it is folded, kept on this device
/// (`dmCallView.ts`: `zrzur:dm-call-stage-height`, `-folded`)
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Prefs {
    height: f32,
    folded: bool,
    /// an activity above a chat, once the person chose it
    #[serde(default)]
    activity: Option<f32>,
}

thread_local! {
    static PREFS: RefCell<Option<Prefs>> = const { RefCell::new(None) };
    /// A drag of the divider: where it started (y) and the height then
    static DRAG: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
}

fn prefs_path() -> std::path::PathBuf {
    crate::session::data_dir().join("dm-call.json")
}

fn prefs() -> Prefs {
    PREFS.with(|p| {
        *p.borrow_mut().get_or_insert_with(|| {
            std::fs::read(prefs_path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Prefs>(&b).ok())
                .filter(|p| p.height.is_finite() && p.activity.is_none_or(f32::is_finite))
                .unwrap_or(Prefs {
                    height: STAGE_DEFAULT,
                    folded: false,
                    activity: None,
                })
        })
    })
}

fn set_prefs(next: Prefs, save: bool) {
    PREFS.with(|p| *p.borrow_mut() = Some(next));
    if save {
        let _ = std::fs::create_dir_all(crate::session::data_dir());
        if let Ok(json) = serde_json::to_vec(&next) {
            let _ = std::fs::write(prefs_path(), json);
        }
    }
}

/// The largest the stage may be in a view this tall
pub fn stage_max(view_height: f32) -> f32 {
    STAGE_MIN.max((view_height * STAGE_MAX_SHARE).floor())
}

/// Keep a stage height within its limits
pub fn clamp_stage_height(height: f32, view_height: f32) -> f32 {
    if !height.is_finite() {
        return STAGE_DEFAULT;
    }
    height.max(STAGE_MIN).min(stage_max(view_height)).round()
}

/// Until the person chose: a game wants more room than faces do
const ACTIVITY_SHARE: f32 = 0.6;

/// How high the activity above a chat is in a window this tall (0072)
pub fn activity_height(view_height: f32) -> f32 {
    clamp_stage_height(
        prefs().activity.unwrap_or(view_height * ACTIVITY_SHARE),
        view_height,
    )
}

fn height_of(activity: bool, view_h: f32) -> f32 {
    if activity {
        activity_height(view_h)
    } else {
        prefs().height
    }
}

fn folded_now() -> bool {
    prefs().folded
}

fn set_folded(folded: bool, cx: &mut App) {
    set_prefs(Prefs { folded, ..prefs() }, true);
    if let Some(v) = voice::get(cx) {
        v.update(cx, |_, cx| cx.notify());
    }
}

/// The line under the stage: drag it to change the stage's height.
/// `activity`: that of the activity above a chat
pub fn divider(view_h: f32, activity: bool) -> AnyElement {
    let dragging = DRAG.with(|d| d.get()).is_some();
    div()
        .id("dm-divider")
        .group("dm-divider")
        .relative()
        .flex_none()
        .w_full()
        .h(px(12.))
        .my(px(-6.))
        .cursor_row_resize()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(5.))
                .h(px(1.))
                .bg(tok::border_subtle()),
        )
        .child(
            div()
                .absolute()
                .top(px(4.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(40.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(if dragging {
                            tok::fg_muted()
                        } else {
                            tok::border_strong()
                        })
                        .group_hover("dm-divider", |d| d.bg(tok::fg_muted())),
                ),
        )
        .on_mouse_down(gpui::MouseButton::Left, move |ev, window, _| {
            DRAG.with(|d| d.set(Some((ev.position.y / px(1.), height_of(activity, view_h)))));
            window.refresh();
        })
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    if DRAG.with(|d| d.get()).is_none() {
                        return;
                    }
                    window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, _| {
                        if !phase.bubble() {
                            return;
                        }
                        if let Some((y0, h0)) = DRAG.with(|d| d.get()) {
                            let h = clamp_stage_height(h0 + ev.position.y / px(1.) - y0, view_h);
                            if (h - height_of(activity, view_h)).abs() >= 1. {
                                let next = if activity {
                                    Prefs {
                                        activity: Some(h),
                                        ..prefs()
                                    }
                                } else {
                                    Prefs {
                                        height: h,
                                        ..prefs()
                                    }
                                };
                                set_prefs(next, false);
                                window.refresh();
                            }
                        }
                    });
                    window.on_mouse_event(|_: &gpui::MouseUpEvent, phase, window, _| {
                        if phase.bubble() && DRAG.with(|d| d.take()).is_some() {
                            set_prefs(prefs(), true);
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

/// "1:05", "1:02:03"
pub fn call_duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// When the call in this conversation started (the first one in it), as
/// seconds since then
fn call_since(state: &AppState, channel: &str) -> Option<u64> {
    let list = state.store.voice.get(channel)?;
    let now = chrono::Utc::now();
    list.iter()
        .filter_map(|v| serde_json::to_value(&v.joined_at).ok())
        .filter_map(|j| {
            j.as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        })
        .map(|d| (now - d.with_timezone(&chrono::Utc)).num_seconds().max(0) as u64)
        .max()
}

fn conversation_name(state: &AppState, channel: &str) -> String {
    let me = state.store.me.clone().unwrap_or_default();
    match state.store.channels.get(channel) {
        Some(v0::Channel::Group { name, .. }) => name.clone(),
        Some(v0::Channel::DirectMessage { recipients, .. }) => recipients
            .iter()
            .find(|r| **r != me)
            .map(|r| crate::ui::people::name_in(&state.store, r, None))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// What the conversation shows of a call, above the messages (`DmCallGate`).
/// `low`: an activity has the large place here, so the call is one line
pub fn render(
    state: &Entity<AppState>,
    channel: &str,
    low: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let here = voice::get(cx).is_some_and(|v| v.read(cx).in_call(channel));
    if here {
        voice::mark_seen(cx);
        return Some(if low || folded_now() {
            folded(state, channel, !low, cx)
        } else {
            stage(state, channel, window, cx)
        });
    }
    others_in_call(state.read(cx), channel).then(|| join_bar(state, channel, cx))
}

fn others_in_call(s: &AppState, channel: &str) -> bool {
    let me = s.store.me.as_deref().unwrap_or_default();
    s.store
        .voice
        .get(channel)
        .is_some_and(|l| l.iter().any(|v| v.id != me))
}

/// Whether the conversation shows its Join strip while the call is `vs`
pub fn joinable(s: &AppState, channel: &str, vs: &voice::VoiceState) -> bool {
    !vs.in_call(channel) && others_in_call(s, channel)
}

/// Others are in a call here, this device is not
fn join_bar(state: &Entity<AppState>, channel: &str, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let p = colors(cx);
    let ids: Vec<String> = s
        .store
        .voice
        .get(channel)
        .map(|l| l.iter().map(|v| v.id.clone()).collect())
        .unwrap_or_default();
    let names = ids
        .iter()
        .map(|id| crate::ui::people::name_in(&s.store, id, None))
        .collect::<Vec<_>>()
        .join(&t(", "));
    let since = call_since(s, channel).map(call_duration);
    let rtl = crate::ui::is_rtl();
    let mut faces = crate::ui::kit::hrow().flex_none();
    for (i, id) in ids.iter().take(4).enumerate() {
        // side by side: one over the other would cut their frames
        faces = faces.child(
            div()
                .when(i > 0 && !rtl, |d| d.ml(px(6.)))
                .when(i > 0 && rtl, |d| d.mr(px(6.)))
                .child(crate::ui::profile::worn::around(
                    s,
                    id,
                    32.,
                    "dm-join",
                    avatar(user_avatar(s, id, None), 32., &p, None).into_any_element(),
                    cx,
                )),
        );
    }
    let (st, ch) = (state.clone(), channel.to_owned());
    let (st2, ch2) = (state.clone(), channel.to_owned());
    crate::ui::kit::hrow()
        .relative()
        .flex_none()
        .min_h(px(56.))
        .mx(px(16.))
        .my(px(8.))
        // padding-inline: 12px 8px
        .when(!rtl, |d| d.pl(px(12.)).pr(px(8.)))
        .when(rtl, |d| d.pr(px(12.)).pl(px(8.)))
        .py(px(8.))
        .gap(px(12.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::border_subtle())
        .text_color(tok::fg_primary())
        .child(super::float::strip_probe(channel))
        .child(faces)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("In a call").into_owned()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(tok::fg_secondary())
                        .truncate()
                        .child(match since {
                            Some(time) => format!("{names} · {time}"),
                            None => names,
                        }),
                ),
        )
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(8.))
                .child(
                    div()
                        .id("dm-join-video")
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(tok::bg_raised())
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_selected()))
                        .child(icon("call-camera", 20., tok::fg_primary()))
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Join with video").into_owned(),
                        ))
                        // joins, then the camera starts once the call is up
                        .on_click(move |_, _, cx| voice::join_with_video(&st, &ch, cx)),
                )
                .child(
                    Button::new("dm-join")
                        .primary()
                        .child(
                            crate::ui::kit::hrow()
                                .gap(px(6.))
                                .child(icon("call-answer", 18., tok::on_accent()))
                                .child(t("Join").into_owned()),
                        )
                        .on_click(move |_, _, cx| voice::join(&st2, &ch2, cx)),
                ),
        )
        .into_any_element()
}

fn corner_button(
    id: &'static str,
    glyph: &'static str,
    label: String,
    on: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let mut bg = tok::bg_raised();
    bg.a = 0.88;
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        // (lane buttons) no icon in a circle (Maher)
        .rounded(px(10.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(bg)
        .cursor_pointer()
        .hover(|d| d.bg(tok::bg_raised()))
        .child(icon(glyph, 18., tok::fg_secondary()))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(move |_, _, cx| on(cx))
        .into_any_element()
}

/// The stage: tiles, and the corner buttons on hover
fn stage(state: &Entity<AppState>, channel: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let p = colors(cx);
    let Some(v) = voice::get(cx) else {
        return div().into_any_element();
    };
    let vs = v.read(cx);
    let list = super::room::tiles(state, vs, cx);
    let screen_key = list
        .iter()
        .find(|d| d.key.1 == VideoSource::Screen && !d.me)
        .or(list.iter().find(|d| d.key.1 == VideoSource::Screen))
        .map(|d| d.key.clone());
    if vs.screen_full.is_some() {
        return super::room::render(state, vs, &p, window, cx);
    }
    let vw = window.viewport_size().width / px(1.);
    let vh = window.viewport_size().height / px(1.);
    let height = clamp_stage_height(prefs().height, vh);
    let inner_h = height - 32.;
    let focused = vs
        .focus
        .as_ref()
        .and_then(|k| list.iter().find(|d| &d.key == k))
        .cloned();
    let others_label = if vs.show_bar {
        t("Hide others")
    } else {
        t("Show others")
    }
    .into_owned();
    let tiles: AnyElement = match focused {
        Some(big) => {
            // four in a row, the rest beneath, as in a voice room
            let others = list.iter().filter(|d| d.key != big.key).count();
            let row = super::room::others_rows(others, vw * 0.6, inner_h);
            let strip =
                (vs.show_bar && others > 0).then(|| super::room::others_grid(&list, &big, row, &p));
            let fh = inner_h - if strip.is_some() { row.2 + 20. } else { 0. };
            v_flex()
                .flex_1()
                .min_h_0()
                .gap(px(12.))
                .items_center()
                .child(tile::render(&big, fh * 16. / 9., fh, &p))
                .children(strip)
                .into_any_element()
        }
        None => {
            // as many tiles as fit side by side, 16:9, within the stage
            let n = list.len().max(1) as f32;
            let h = inner_h.min(((vw * 0.6) / n - 12.) * 9. / 16.).max(80.);
            let mut row = h_flex() // ltr-ok: scroll row (GPUI cannot scroll a reversed row)
                .id("dm-tiles")
                .flex_1()
                .min_h_0()
                .gap(px(12.))
                .justify_center()
                .items_center()
                .overflow_x_scroll();
            for d in &list {
                row = row.child(tile::render(d, h * 16. / 9., h, &p));
            }
            row.into_any_element()
        }
    };
    let has_focus = vs.focus.is_some();
    let _ = channel;
    let stage = v_flex()
        .id("dm-stage")
        .group("dm-stage")
        .relative()
        .flex_none()
        .h(px(height))
        .gap(px(12.))
        .p(px(16.))
        .bg(p.bg_chat)
        .text_color(tok::fg_primary())
        .overflow_hidden()
        .child(tiles)
        .child(
            crate::ui::kit::hrow()
                .absolute()
                .top(px(12.))
                // inset-inline-end: 12px
                .when(!crate::ui::is_rtl(), |d| d.right(px(12.)))
                .when(crate::ui::is_rtl(), |d| d.left(px(12.)))
                .gap(px(4.))
                .opacity(0.)
                .group_hover("dm-stage", |s| s.opacity(1.))
                .when(has_focus, |c| {
                    c.child(corner_button("dm-others", "users", others_label, |cx| {
                        voice::toggle_show_bar(cx)
                    }))
                })
                .when_some(screen_key, |c, key| {
                    c.child(corner_button(
                        "dm-full",
                        "arrows-out",
                        t("Full screen").into_owned(),
                        move |cx| voice::toggle_screen_full(Some(key.clone()), cx),
                    ))
                })
                .child(corner_button(
                    "dm-fold",
                    "caret-up",
                    t("Fold the call").into_owned(),
                    |cx| {
                        set_folded(true, cx);
                    },
                )),
        )
        .into_any_element();
    v_flex()
        .flex_none()
        .w_full()
        .child(stage)
        .child(divider(vh, false))
        .into_any_element()
}

/// The stage folded to one line
fn folded(state: &Entity<AppState>, channel: &str, unfolds: bool, cx: &App) -> AnyElement {
    let p = colors(cx);
    let Some(v) = voice::get(cx) else {
        return div().into_any_element();
    };
    let vs = v.read(cx);
    let s = state.read(cx);
    let status = match vs.phase {
        Phase::Connecting => t("Connecting…").into_owned(),
        Phase::Reconnecting => t("Reconnecting…").into_owned(),
        Phase::Disconnected => t("Disconnected").into_owned(),
        _ if vs
            .outgoing
            .as_ref()
            .is_some_and(|o| o.channel == channel && !o.ringing.is_empty()) =>
        {
            t("Ringing…").into_owned()
        }
        _ => vs
            .joined_at
            .map(|at| call_duration(at.elapsed().as_secs()))
            .unwrap_or_default(),
    };
    let mut faces = crate::ui::kit::hrow().flex_none().gap(px(14.));
    let me = vs.me.clone().unwrap_or_default();
    for id in std::iter::once(me).chain(vs.people.iter().map(|p| p.id.clone())) {
        let speaking = vs.is_speaking(&id);
        let ring = if speaking {
            tok::presence_online()
        } else {
            gpui::transparent_black()
        };
        faces = faces.child(
            div()
                .relative()
                .rounded_full()
                .border_2()
                .border_color(ring)
                .child(crate::ui::profile::worn::with_still(
                    crate::ui::profile::worn::still_of(s, &id).as_deref(),
                    28.,
                    avatar(user_avatar(s, &id, None), 28., &p, None).into_any_element(),
                ))
                // z-dmcall-speak (lane motion)
                .when(speaking, |d| {
                    d.child(crate::ui::kit::presence::speak_ripple(
                        SharedString::from(format!("dm-speak:{id}")),
                        32.,
                        tok::presence_online(),
                    ))
                }),
        );
    }
    let unmuted = !(vs.muted() || vs.deafened()) && vs.can_speak;
    let st = state.clone();
    let small = |id: &'static str,
                 glyph: &'static str,
                 label: String,
                 fg: gpui::Hsla,
                 bg: gpui::Hsla,
                 on: Box<dyn Fn(&mut App)>| {
        div()
            .id(id)
            .size(px(34.))
            .flex()
            .items_center()
            .justify_center()
            // (lane buttons) no icon in a circle (Maher)
            .rounded(px(10.))
            .bg(bg)
            .cursor_pointer()
            .child(icon(glyph, 18., fg))
            .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
            .on_click(move |_, _, cx| on(cx))
    };
    let neutral = crate::ui::frame::mix(tok::fg_primary(), tok::bg_raised(), 0.10);
    crate::ui::kit::hrow()
        .flex_none()
        .h(px(56.))
        // padding-inline: 16px 8px
        .when(!crate::ui::is_rtl(), |d| d.pl(px(16.)).pr(px(8.)))
        .when(crate::ui::is_rtl(), |d| d.pr(px(16.)).pl(px(8.)))
        .gap(px(12.))
        .bg(tok::bg_frame())
        .border_b_1()
        .border_color(tok::border_subtle())
        .text_color(tok::fg_primary())
        .child(faces)
        .child(
            crate::ui::kit::hrow()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(conversation_name(s, channel)),
                )
                .child(div().text_color(tok::fg_secondary()).child(status)),
        )
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(4.))
                .child(small(
                    "dm-mic",
                    if unmuted { "call-mic" } else { "call-mic-off" },
                    if unmuted { t("Mute") } else { t("Unmute") }.into_owned(),
                    if unmuted {
                        tok::fg_primary()
                    } else {
                        tok::danger()
                    },
                    if unmuted {
                        neutral
                    } else {
                        tok::danger_muted()
                    },
                    Box::new(move |cx| voice::toggle_mute(&st, cx)),
                ))
                .children(unfolds.then(|| {
                    small(
                        "dm-unfold",
                        "caret-down",
                        t("Show the call").into_owned(),
                        tok::fg_primary(),
                        neutral,
                        Box::new(|cx| {
                            set_folded(false, cx);
                        }),
                    )
                }))
                .child(small(
                    "dm-leave",
                    "call-end",
                    t("Disconnect").into_owned(),
                    gpui::white(),
                    tok::danger_strong(),
                    Box::new(|cx| voice::leave(cx)),
                )),
        )
        .into_any_element()
}

#[allow(dead_code)]
fn id(s: String) -> SharedString {
    SharedString::from(s)
}

#[cfg(test)]
mod tests {
    #[test]
    fn durations_read_like_the_web() {
        assert_eq!(super::call_duration(0), "0:00");
        assert_eq!(super::call_duration(65), "1:05");
        assert_eq!(super::call_duration(3723), "1:02:03");
    }

    #[test]
    fn the_stage_keeps_within_its_limits() {
        assert_eq!(super::clamp_stage_height(50., 1000.), 160.);
        assert_eq!(super::clamp_stage_height(900., 1000.), 700.);
        assert_eq!(super::clamp_stage_height(f32::NAN, 1000.), 320.);
        // the call's height was kept before there were activities in chats
        let kept: super::Prefs = serde_json::from_str(r#"{"height":400.0,"folded":true}"#).unwrap();
        assert!(kept.activity.is_none() && kept.folded && kept.height == 400.);
    }
}

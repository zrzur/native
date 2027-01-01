//! (lane screens, Maher 2026-12-15) A shared screen in focus keeps the
//! stream clear: only the essential call buttons (mute, deafen, hang up)
//! sit under it, with "More" for the camera, sharing and the soundboard.
//! The row fades in while the pointer moves over the call and out 2.5 s
//! after it stops (150 ms, ease; at once with reduced motion), and stays
//! while "More" is open. The same in the call page, a narrow side or part,
//! a tall window and the call's own window.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::voice::room::{Tone, control};
use crate::voice::{self, Phase, VoiceState};

/// The row stays this long after the pointer stops
const IDLE: Duration = Duration::from_millis(2500);
/// The fade
const FADE: Duration = Duration::from_millis(150);

thread_local! {
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static MORE: Cell<bool> = const { Cell::new(false) };
    /// (wanted shown, since when)
    static SHOWN: Cell<Option<(bool, Instant)>> = const { Cell::new(None) };
    static WAITING: Cell<bool> = const { Cell::new(false) };
}

/// Is a shared screen the call's focus?
pub fn screen_in_focus(vs: &VoiceState) -> bool {
    matches!(&vs.focus, Some((_, zrzur_voice::VideoSource::Screen)))
}

/// The pointer moved over the call: the row shows, and a redraw is kept
/// waiting for the moment it should fade.
pub fn touch(cx: &mut App) {
    MOVED.with(|m| m.set(Some(Instant::now())));
    if WAITING.with(|w| w.replace(true)) {
        return;
    }
    redraw_call(cx);
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        loop {
            let until = MOVED
                .with(Cell::get)
                .map(|m| m + IDLE + FADE)
                .unwrap_or_else(Instant::now);
            let now = Instant::now();
            if now >= until {
                break;
            }
            cx.background_executor()
                .timer(until - now + Duration::from_millis(16))
                .await;
        }
        WAITING.with(|w| w.set(false));
        let _ = cx.update(redraw_call);
    })
    .detach();
}

/// Every window again, and the call's own state notified: a split side or
/// a part drawing the call redraws with it (a refresh alone left the bar
/// hidden there, lane callvideo).
fn redraw_call(cx: &mut App) {
    if let Some(v) = crate::voice::get(cx) {
        v.update(cx, |_, cx| cx.notify());
    }
    cx.refresh_windows();
}

/// The row's opacity now (0: not drawn).
pub fn opacity(window: &Window, cx: &App) -> f32 {
    let now = Instant::now();
    let want = MORE.with(Cell::get)
        || MOVED
            .with(Cell::get)
            .is_some_and(|m| now.duration_since(m) < IDLE);
    let (was, since) = SHOWN.with(Cell::get).unwrap_or((false, now - FADE));
    let since = if was != want {
        SHOWN.with(|s| s.set(Some((want, now))));
        now
    } else {
        since
    };
    if crate::ui::kit::motion::reduced(cx) || crate::ui::kit::presence::css_still() {
        return if want { 1. } else { 0. };
    }
    let k = (now.duration_since(since).as_secs_f32()
        / (FADE.as_secs_f32() * crate::ui::kit::motion::slow(1) as f32))
        .clamp(0., 1.);
    if k < 1. {
        window.request_animation_frame();
    }
    // ease out
    let k = 1. - (1. - k) * (1. - k);
    if want { k } else { 1. - k }
}

/// The essential buttons, and the rest behind "More".
pub fn essentials(
    state: &Entity<AppState>,
    vs: &VoiceState,
    server_call: bool,
    cx: &App,
) -> AnyElement {
    let unmuted = !(vs.muted() || vs.deafened()) && vs.can_speak;
    let deaf = vs.deafened() || !vs.can_hear;
    let connected = vs.phase == Phase::Connected;
    let more = MORE.with(Cell::get);
    let (st, st2, st3) = (state.clone(), state.clone(), state.clone());
    let _ = server_call;
    let _ = cx;
    crate::ui::kit::hrow()
        .gap(px(8.))
        .flex_none()
        .child(control(
            "vcf-mic",
            if unmuted { "call-mic" } else { "call-mic-off" },
            if !vs.can_speak {
                t("Server muted")
            } else if unmuted {
                t("Mute")
            } else {
                t("Unmute")
            }
            .into_owned(),
            if unmuted { Tone::Neutral } else { Tone::Off },
            !vs.can_speak,
            move |cx| voice::toggle_mute(&st, cx),
        ))
        .child(control(
            "vcf-deafen",
            if deaf {
                "call-headphones-off"
            } else {
                "call-headphones"
            },
            if !vs.can_hear {
                t("Server deafened")
            } else if vs.deafened() {
                t("Undeafen")
            } else {
                t("Deafen")
            }
            .into_owned(),
            if deaf { Tone::Off } else { Tone::Neutral },
            !vs.can_hear,
            move |cx| voice::toggle_deafen(&st2, cx),
        ))
        .when(more, |r| {
            r.child(control(
                "vcf-camera",
                if vs.camera_on() {
                    "call-camera"
                } else {
                    "call-camera-off"
                },
                if vs.camera_on() {
                    t("Stop camera")
                } else {
                    t("Start camera")
                }
                .into_owned(),
                if vs.camera_on() {
                    Tone::On
                } else {
                    Tone::Neutral
                },
                !connected || vs.camera_busy,
                |cx| voice::toggle_camera(cx),
            ))
            .child(control(
                "vcf-share",
                "call-share",
                if vs.sharing() {
                    t("Stop sharing")
                } else {
                    t("Share screen")
                }
                .into_owned(),
                if vs.sharing() {
                    Tone::On
                } else {
                    Tone::Neutral
                },
                !connected || vs.share_busy,
                move |cx| crate::ui::voice::screen::toggle(&st3, cx),
            ))
            // (lane buttons, Maher) the soundboard stays in the voice panel only
        })
        .child(control(
            "vcf-more",
            "dots-three",
            t("More").into_owned(),
            if more { Tone::On } else { Tone::Neutral },
            false,
            |cx| {
                MORE.with(|m| m.set(!m.get()));
                cx.refresh_windows();
            },
        ))
        .child(crate::ui::voice::room::leave_control("vcf-leave", state))
        .into_any_element()
}

/// `el` faded to `o` (nothing at 0, so a hidden row takes no clicks).
pub fn faded(el: AnyElement, o: f32) -> Option<AnyElement> {
    (o > 0.001).then(|| div().opacity(o).child(el).into_any_element())
}

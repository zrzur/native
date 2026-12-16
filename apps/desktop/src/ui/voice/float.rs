//! The call while you look at another page (the web's
//! `callCard/VoiceCallCardFloat.tsx`, `VoiceCallCardPiP.tsx` and
//! `floatingDrag.ts`): a small card in a corner of the window with who is
//! in the call (or the focused video), a click goes back to the call, and
//! the call's small buttons. Drag it; it settles in the nearest corner,
//! remembered on this device.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, BoxShadow, Entity, InteractiveElement, IntoElement, ObjectFit, ParentElement, StatefulInteractiveElement, Styled,
    StyledImage as _, Window, div, hsla, img, point, prelude::FluentBuilder, px,
};
use gpui_component::{h_flex, v_flex};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{icon, tok};
use crate::state::{AppState, Route};
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::colors;
use crate::voice::{self, Phase};

/// Room between the card and the window's edge
pub const EDGE_GAP: f32 = 16.;
/// Room kept above the card (the channel header) and below (the composer)
pub const TOP_GAP: f32 = 16. + 56.;
pub const BOTTOM_GAP: f32 = 16. + 56.;
/// Size of the floating card
pub const FLOAT_W: f32 = 300.;
pub const FLOAT_H: f32 = 170.;

/// A corner: top or bottom, left or right
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Corner {
    Tl,
    Tr,
    Bl,
    Br,
}

thread_local! {
    static CORNER: RefCell<Option<Corner>> = const { RefCell::new(None) };
    /// A drag: the pointer's offset in the card, and where the card is now
    static DRAG: Cell<Option<((f32, f32), (f32, f32))>> = const { Cell::new(None) };
    /// The main content area (origin and size, window pixels), measured by
    /// [`area_probe`]: the card stays inside it, never over the sidebar
    static AREA: Cell<Option<((f32, f32), (f32, f32))>> = const { Cell::new(None) };
}

/// Put inside the main content area (a `relative` box) next to the card:
/// measures the area the card lives in, as the web keeps the card in the
/// main content's top-end corner.
pub fn area_probe() -> impl IntoElement {
    gpui::canvas(
        |bounds, _, _| {
            let o = (bounds.origin.x / px(1.), bounds.origin.y / px(1.));
            let sz = (bounds.size.width / px(1.), bounds.size.height / px(1.));
            AREA.with(|a| a.set(Some((o, sz))));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

fn corner_path() -> std::path::PathBuf {
    crate::session::data_dir().join("voice-card-corner.json")
}

/// The corner the card was last put in (top right by default)
fn saved_corner() -> Corner {
    CORNER.with(|c| {
        *c.borrow_mut()
            .get_or_insert_with(|| std::fs::read(corner_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Corner::Tr))
    })
}

fn save_corner(corner: Corner) {
    CORNER.with(|c| *c.borrow_mut() = Some(corner));
    let _ = std::fs::create_dir_all(crate::session::data_dir());
    if let Ok(json) = serde_json::to_vec(&corner) {
        let _ = std::fs::write(corner_path(), json);
    }
}

/// Keep a card's top-left point so the whole card stays on screen
pub fn clamp_to_view(p: (f32, f32), card: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let x = p.0.min(view.0 - card.0 - EDGE_GAP).max(EDGE_GAP);
    let y = p.1.min(view.1 - card.1 - EDGE_GAP).max(EDGE_GAP);
    (x, y)
}

/// The corner nearest to a card's middle
pub fn nearest_corner(top_left: (f32, f32), card: (f32, f32), view: (f32, f32)) -> Corner {
    let left = top_left.0 + card.0 / 2. < view.0 / 2.;
    let top = top_left.1 + card.1 / 2. < view.1 / 2.;
    match (top, left) {
        (true, true) => Corner::Tl,
        (true, false) => Corner::Tr,
        (false, true) => Corner::Bl,
        (false, false) => Corner::Br,
    }
}

/// Where a card goes in a corner
pub fn corner_position(corner: Corner, card: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let x = if matches!(corner, Corner::Tl | Corner::Bl) { EDGE_GAP } else { view.0 - EDGE_GAP - card.0 };
    let y = if matches!(corner, Corner::Tl | Corner::Tr) { TOP_GAP } else { view.1 - BOTTOM_GAP - card.1 };
    clamp_to_view((x, y), card, view)
}

/// A 34 px round button of the small card (`VoiceCallCardActions size="xs"`)
fn small(id: &'static str, glyph: &'static str, label: String, fg: gpui::Hsla, bg: gpui::Hsla, disabled: bool, on: impl Fn(&mut App) + 'static) -> AnyElement {
    div()
        .id(id)
        .size(px(34.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        // (lane buttons) no icon in a circle (Maher): the call bar's rounded square
        .rounded(px(10.))
        .bg(bg)
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled, |d| d.cursor_pointer())
        .child(icon(glyph, 18., fg))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            if !disabled {
                on(cx)
            }
        })
        .into_any_element()
}

/// Back to the call's page
fn back_to_call(state: &Entity<AppState>, cx: &mut App) {
    let Some(channel) = voice::current_channel(cx) else { return };
    let route = match state.read(cx).store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Route::Channel { server: server.clone(), channel },
        Some(_) => Route::Conversation(channel),
        None => return,
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// The card; nothing when there is no call or its page is shown
/// (`on_call_page`). The shell draws it over everything.
pub fn render(state: &Entity<AppState>, on_call_page: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let v = voice::get(cx)?;
    {
        let vs = v.read(cx);
        if vs.phase == Phase::Idle || vs.channel.is_none() || on_call_page || vs.fullscreen {
            return None;
        }
        // (lane parity) the call has a window of its own now
        if crate::parity::popout::is_open() {
            return None;
        }
    }
    // a focused video shows in the card: keep receiving it
    voice::mark_seen(cx);
    let p = colors(cx);
    let vs = v.read(cx);
    let s = state.read(cx);
    let vp = window.viewport_size();
    // positions are local to the main area (the card is drawn inside it);
    // pointer positions come in window pixels, less the area's origin
    let (origin, view) = AREA.with(|a| a.get()).unwrap_or(((0., 0.), (vp.width / px(1.), vp.height / px(1.))));
    let card = ((FLOAT_W).min(view.0 - 2. * EDGE_GAP).max(0.), (FLOAT_H).min(view.1 - 2. * EDGE_GAP).max(0.));
    let at = match DRAG.with(|d| d.get()) {
        Some((_, pos)) => pos,
        None => corner_position(saved_corner(), card, view),
    };
    let server = match vs.channel.as_deref().and_then(|c| s.store.channels.get(c)) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };

    // the focused video, or the faces
    let video = vs.focus.as_ref().and_then(|k| vs.images.get(k).cloned());
    // (lane callvideo) the focused video is on screen in the card
    if let Some(k) = vs.focus.as_ref() {
        super::views::shown(k, card.0, card.1);
    }
    let inner: AnyElement = match video {
        Some(image) => img(image).size_full().rounded(px(8.)).object_fit(ObjectFit::Contain).into_any_element(),
        None => {
            let me = vs.me.clone().unwrap_or_default();
            let mut row = crate::ui::kit::hrow().flex_wrap().justify_center().items_center().gap(px(8.));
            let mut people: Vec<(String, bool)> = vec![(me.clone(), vs.muted() || vs.deafened() || !vs.can_speak)];
            people.extend(vs.people.iter().map(|p| (p.id.clone(), p.muted)));
            for (id, muted) in people {
                let speaking = vs.is_speaking(&id);
                row = row.child(
                    div()
                        .relative()
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_2()
                        .border_color(if speaking { tok::presence_online() } else { gpui::transparent_black() })
                        .child(avatar(user_avatar(s, &id, server.as_deref()), 32., &p, None))
                        .when(muted, |d| {
                            d.child(
                                // one clean ring (lane detailA)
                                // (lane buttons) no icon in a circle (Maher): a small
                                // rounded square, its 2 px frame in the card's colour
                                div()
                                    .absolute()
                                    .right(px(-4.))
                                    .bottom(px(-4.))
                                    .size(px(16.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .border_2()
                                    .border_color(tok::bg_raised())
                                    .bg(tok::danger_strong())
                                    .child(icon("microphone-slash", 10., gpui::white())),
                            )
                        }),
                );
            }
            row.into_any_element()
        }
    };
    let st = state.clone();
    let back = div()
        .id("pip-back")
        .flex_1()
        .min_h(px(44.))
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .child(inner)
        .tooltip(crate::ui::kit::tooltip::tooltip(t("Return to voice channel").into_owned()))
        .on_click(move |_, _, cx| {
            // the end of a drag is not a click
            if DRAG.with(|d| d.get()).is_none() {
                back_to_call(&st, cx)
            }
        });

    let unmuted = !(vs.muted() || vs.deafened()) && vs.can_speak;
    let deaf = vs.deafened() || !vs.can_hear;
    let neutral = crate::ui::frame::mix(tok::fg_primary(), tok::bg_raised(), 0.10);
    let (st1, st2, st3) = (state.clone(), state.clone(), state.clone());
    let sharing = vs.sharing();
    let actions = crate::ui::kit::hrow()
        .flex_none()
        .gap(px(8.))
        .justify_center()
        .child(small(
            "pip-mic",
            if unmuted { "microphone" } else { "microphone-slash" },
            if unmuted { t("Mute") } else { t("Unmute") }.into_owned(),
            if unmuted { tok::fg_primary() } else { tok::danger() },
            if unmuted { neutral } else { tok::danger_muted() },
            !vs.can_speak,
            move |cx| voice::toggle_mute(&st1, cx),
        ))
        .child(small(
            "pip-deafen",
            if deaf { "headphones-slash" } else { "speaker-high" },
            if vs.deafened() { t("Undeafen") } else { t("Deafen") }.into_owned(),
            if deaf { tok::danger() } else { tok::fg_primary() },
            if deaf { tok::danger_muted() } else { neutral },
            !vs.can_hear,
            move |cx| voice::toggle_deafen(&st2, cx),
        ))
        .child(small(
            "pip-camera",
            if vs.camera_on() { "video-camera" } else { "video-camera-slash" },
            if vs.camera_on() { t("Stop camera") } else { t("Start camera") }.into_owned(),
            if vs.camera_on() { tok::on_accent() } else { tok::fg_primary() },
            if vs.camera_on() { tok::accent() } else { neutral },
            vs.phase != Phase::Connected || vs.camera_busy,
            |cx| voice::toggle_camera(cx),
        ))
        .child(small(
            "pip-share",
            "monitor-arrow-up",
            if sharing { t("Stop sharing") } else { t("Share screen") }.into_owned(),
            if sharing { tok::on_accent() } else { tok::fg_primary() },
            if sharing { tok::accent() } else { neutral },
            vs.phase != Phase::Connected || vs.share_busy,
            move |cx| super::screen::toggle(&st3, cx),
        ))
        // (lane parity) Discord's "Pop Out": the call in a window of its own
        .child({
            let st = state.clone();
            small("pip-popout", "arrow-square-out", t("Open in a new window").into_owned(), tok::fg_primary(), neutral, false, move |cx| {
                crate::parity::popout::open(&st, cx)
            })
        })
        .child(small("pip-leave", "phone-disconnect", t("Disconnect").into_owned(), gpui::white(), tok::danger_strong(), false, |cx| voice::leave(cx)));

    let dragging = DRAG.with(|d| d.get()).is_some();
    Some(
        v_flex()
            .id("voice-pip")
            .absolute()
            .left(px(at.0))
            .top(px(at.1))
            .w(px(card.0))
            .h(px(card.1))
            .items_center()
            .justify_end()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(16.))
            .bg(tok::bg_raised())
            .border_1()
            .border_color(tok::border_subtle())
            .shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.35), offset: point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(-6.), inset: false }])
            .text_color(tok::fg_primary())
            .when(dragging, |d| d.cursor_grabbing())
            .on_mouse_down(gpui::MouseButton::Left, move |ev, window, _| {
                let (x, y) = (ev.position.x / px(1.) - origin.0, ev.position.y / px(1.) - origin.1);
                DRAG.with(|d| d.set(Some(((x - at.0, y - at.1), at))));
                window.refresh();
            })
            .child(back)
            .child(actions)
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        if DRAG.with(|d| d.get()).is_none() {
                            return;
                        }
                        window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, _| {
                            if !phase.bubble() || !ev.dragging() {
                                return;
                            }
                            if let Some((off, _)) = DRAG.with(|d| d.get()) {
                                let p = clamp_to_view(
                                    (ev.position.x / px(1.) - origin.0 - off.0, ev.position.y / px(1.) - origin.1 - off.1),
                                    card,
                                    view,
                                );
                                DRAG.with(|d| d.set(Some((off, p))));
                                window.refresh();
                            }
                        });
                        window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, window, _| {
                            if !phase.bubble() {
                                return;
                            }
                            if let Some((_, pos)) = DRAG.with(|d| d.take()) {
                                // a press without a move is a click: the corner stays
                                if pos != corner_position(saved_corner(), card, view) {
                                    save_corner(nearest_corner(pos, card, view));
                                }
                                window.refresh();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_settles_in_the_nearest_corner() {
        let view = (1200., 800.);
        let card = (FLOAT_W, FLOAT_H);
        assert_eq!(nearest_corner((10., 10.), card, view), Corner::Tl);
        assert_eq!(nearest_corner((900., 600.), card, view), Corner::Br);
        assert_eq!(corner_position(Corner::Tr, card, view), (1200. - 16. - 300., 72.));
        assert_eq!(corner_position(Corner::Bl, card, view), (16., 800. - 72. - 170.));
    }
}

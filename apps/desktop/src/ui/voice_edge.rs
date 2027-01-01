//! Zrzur Voice at the edge of the screen: its window shrinks to a small
//! arrow on one side (Maher 2026-12-23), above a game. A press brings the
//! window out from there, above the game too; the arrow on the window's side
//! puts it away again. Dragged, the arrow goes to any side of any screen.
//!
//! It is one window all along: the arrow is the same window made small, so
//! it costs no second window. While it is an arrow, nothing else is drawn
//! and the pictures and messages are let go.
//!
//! Nothing is put into a game: like the overlay, it shows over borderless
//! and windowed games, and exclusive full screen covers it.
//!
//! Windows only for now (a Mac or Linux window has no such calls here); the
//! buttons are not shown elsewhere.

use std::cell::Cell;

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, MouseButton, Window, div, px};
use serde::{Deserialize, Serialize};
use zrzur_i18n::t;

use super::voice::{icon, tok};
use crate::overlay::win;
use crate::state::AppState;
use crate::voice;

pub const SUPPORTED: bool = cfg!(windows);

/// The arrow: across the edge, along it
const TAB: (f32, f32) = (16., 48.);
/// The strip with the arrow on the window's inner side
pub const HANDLE: f32 = 16.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Right,
    Left,
    Top,
    Bottom,
}

impl Side {
    /// The arrow runs along the screen's left or right side
    fn upright(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// The side of the screen, and how far along it (0 to 1)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub side: Side,
    pub at: f32,
}

impl Default for Edge {
    fn default() -> Self {
        Self {
            side: Side::Right,
            at: 0.5,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shown {
    /// an ordinary window
    Free,
    /// out at the edge, above other windows
    Out,
    /// only the arrow
    Tab,
}

thread_local! {
    static SHOWN: Cell<Shown> = const { Cell::new(Shown::Free) };
    /// the window in front when the arrow was pressed (a game): it gets the
    /// keyboard back when the window goes away again
    static BEHIND: Cell<isize> = const { Cell::new(0) };
    /// the arrow is held: where the press was, and whether it has moved
    static HELD: Cell<Option<((i32, i32), bool)>> = const { Cell::new(None) };
}

pub fn shown() -> Shown {
    SHOWN.get()
}

pub fn edge() -> Edge {
    crate::desktop::current().voice_edge
}

fn keep(edge: Edge) {
    let mut c = crate::desktop::current();
    c.voice_edge = edge;
    crate::desktop::keep(&c);
}

type Rect = (i32, i32, i32, i32);

/// The top-left corner of something `w` x `h` at `edge` of `area` (left,
/// top, right, bottom): its middle at `at`, all of it inside.
fn corner(edge: Edge, (l, t, r, b): Rect, w: i32, h: i32) -> (i32, i32) {
    let along = |from: i32, to: i32, size: i32| {
        let middle = from as f32 + (to - from) as f32 * edge.at.clamp(0., 1.);
        ((middle - size as f32 / 2.).round() as i32)
            .min(to - size)
            .max(from)
    };
    match edge.side {
        Side::Right => (r - w, along(t, b, h)),
        Side::Left => (l, along(t, b, h)),
        Side::Top => (along(l, r, w), t),
        Side::Bottom => (along(l, r, w), b - h),
    }
}

/// The edge of `area` nearest to a point
fn nearest((x, y): (i32, i32), (l, t, r, b): Rect) -> Edge {
    let part =
        |v: i32, from: i32, to: i32| ((v - from) as f32 / (to - from).max(1) as f32).clamp(0., 1.);
    let sides = [
        (Side::Right, r - x),
        (Side::Left, x - l),
        (Side::Top, y - t),
        (Side::Bottom, b - y),
    ];
    let side = sides
        .into_iter()
        .min_by_key(|(_, d)| *d)
        .map_or(Side::Right, |(s, _)| s);
    Edge {
        side,
        at: if side.upright() {
            part(y, t, b)
        } else {
            part(x, l, r)
        },
    }
}

/// The window's inside, in logical pixels, for each state
fn size_of(shown: Shown, side: Side) -> (f32, f32) {
    let (w, h) = super::voice_mode::SIZE;
    match (shown, side.upright()) {
        (Shown::Tab, true) => TAB,
        (Shown::Tab, false) => (TAB.1, TAB.0),
        (_, true) => (w + HANDLE, h),
        (_, false) => (w, h + HANDLE),
    }
}

/// Puts the window at its edge in the state it is in now
fn place(window: &Window) {
    use super::screens::monitors;
    let hwnd = win::hwnd_of(window);
    let Some(area) = monitors::work_area(hwnd) else {
        return;
    };
    let k = window.scale_factor();
    let edge = edge();
    let (w, h) = size_of(shown(), edge.side);
    let (w, h) = (
        (w * k).round() as i32,
        ((h * k).round() as i32).min(area.3 - area.1),
    );
    let (x, y) = corner(edge, area, w, h);
    monitors::place_inside_on_top(hwnd, x, y, w, h);
}

/// The arrow draws its own shape on a see-through window (round towards the
/// screen, straight along the edge); Windows rounds every other window whole
fn look(window: &mut Window, cx: &mut App) {
    let tab = shown() == Shown::Tab;
    // the window's root paints the theme's colour behind everything
    if let Some(root) = window.root::<gpui_component::Root>().flatten() {
        root.update(cx, |root, cx| {
            root.style().background = tab.then(|| gpui::transparent_black().into());
            cx.notify();
        });
    }
    window.set_background_appearance(if tab {
        gpui::WindowBackgroundAppearance::Transparent
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    });
    win::own_shape(win::hwnd_of(window), tab);
}

/// Away: only the arrow stays
pub fn tuck(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    if !SUPPORTED || shown() == Shown::Tab {
        return;
    }
    window.close_all_dialogs(cx);
    state.update(cx, |s, cx| s.close_settings(cx));
    super::voice_mode::leave_full_screen(window, cx);
    let hwnd = win::hwnd_of(window);
    super::screens::monitors::free_size(hwnd, true);
    super::screens::monitors::no_focus(hwnd, true);
    SHOWN.set(Shown::Tab);
    look(window, cx);
    place(window);
    win::give_back(BEHIND.replace(0));
    crate::platform::trim::let_go(window.window_handle(), state.clone(), cx);
    cx.refresh_windows();
}

/// Out from the arrow, or to the edge from an ordinary window
pub fn pull(window: &mut Window, cx: &mut App) {
    if !SUPPORTED || shown() == Shown::Out {
        return;
    }
    let front = win::front();
    BEHIND.set(if front.other { front.hwnd } else { 0 });
    let hwnd = win::hwnd_of(window);
    SHOWN.set(Shown::Out);
    look(window, cx);
    super::screens::monitors::no_focus(hwnd, false);
    place(window);
    super::screens::monitors::free_size(hwnd, false);
    cx.refresh_windows();
}

/// An ordinary window again (the whole app comes back)
pub fn leave(window: &mut Window, cx: &mut App) {
    if shown() == Shown::Free {
        return;
    }
    let hwnd = win::hwnd_of(window);
    SHOWN.set(Shown::Free);
    look(window, cx);
    BEHIND.set(0);
    super::screens::monitors::no_focus(hwnd, false);
    super::screens::monitors::free_size(hwnd, false);
    super::screens::monitors::set_on_top(hwnd, false);
}

/// Another side was chosen in Settings: the window goes there at once
pub fn choose(side: Side, window: &Window, cx: &mut App) {
    keep(Edge { side, ..edge() });
    if shown() != Shown::Free {
        place(window);
    }
    cx.refresh_windows();
}

/// The window became the one in front: from the taskbar or Alt+Tab the
/// arrow alone would look like nothing happened
pub fn activated(window: &mut Window, cx: &mut App) {
    if shown() == Shown::Tab && HELD.get().is_none() && window.is_window_active() {
        pull(window, cx);
    }
}

/// The arrow points to where the window goes
fn arrow(side: Side, out: bool) -> &'static str {
    match (side, out) {
        (Side::Right, false) | (Side::Left, true) => "caret-left",
        (Side::Right, true) | (Side::Left, false) => "caret-right",
        (Side::Top, false) | (Side::Bottom, true) => "caret-down",
        (Side::Top, true) | (Side::Bottom, false) => "caret-up",
    }
}

/// The arrow of the button that puts the window away
pub fn hide_arrow() -> &'static str {
    arrow(edge().side, true)
}

/// The arrow alone, the whole of the small window. In a call it also shows
/// your microphone; green while someone speaks, and a phone while a call
/// rings.
pub fn tab(rings: bool, cx: &App) -> AnyElement {
    let side = edge().side;
    let call = voice::get(cx)
        .filter(|v| v.read(cx).channel.is_some())
        .map(|v| {
            let vs = v.read(cx);
            (
                vs.muted() || vs.deafened() || !vs.can_speak,
                !vs.session.speaking.is_empty(),
            )
        });
    let color = if call.is_some_and(|(_, speaking)| speaking) {
        tok::presence_online()
    } else {
        tok::fg_primary()
    };
    let mark = if rings {
        Some(icon("phone", 12., tok::presence_online()))
    } else {
        call.map(|(muted, _)| {
            icon(
                if muted {
                    "microphone-slash"
                } else {
                    "microphone"
                },
                12.,
                if muted {
                    tok::danger_muted()
                } else {
                    tok::fg_secondary()
                },
            )
        })
    };
    div()
        .id("voice-edge-tab")
        .size_full()
        .flex()
        .when(side.upright(), |d| d.flex_col())
        .items_center()
        .justify_center()
        .gap(px(6.))
        .bg(super::frame::tok::bg_frame())
        .border_color(super::home_kit::tok::card_border())
        .map(|d| match side {
            Side::Right => d.rounded_l(px(8.)).border_l_1().border_y_1(),
            Side::Left => d.rounded_r(px(8.)).border_r_1().border_y_1(),
            Side::Top => d.rounded_b(px(8.)).border_b_1().border_x_1(),
            Side::Bottom => d.rounded_t(px(8.)).border_t_1().border_x_1(),
        })
        .hover(|d| d.bg(tok::bg_input()))
        .cursor_pointer()
        .child(icon(arrow(side, false), 12., color))
        .children(mark)
        .on_mouse_down(MouseButton::Left, |_, _, _| {
            HELD.set(Some((win::pointer().unwrap_or_default(), false)))
        })
        .on_mouse_move(|ev, window, _| {
            let (Some((from, moved)), Some(now)) = (HELD.get(), win::pointer()) else {
                return;
            };
            if ev.pressed_button != Some(MouseButton::Left) {
                return HELD.set(None);
            }
            if !moved && (now.0 - from.0).abs().max((now.1 - from.1).abs()) < 6 {
                return;
            }
            HELD.set(Some((from, true)));
            let hwnd = win::hwnd_of(window);
            if let Some(inside) = win::inside_of(hwnd) {
                super::screens::monitors::place_inside_on_top(
                    hwnd,
                    now.0 - inside.w / 2,
                    now.1 - inside.h / 2,
                    inside.w,
                    inside.h,
                );
            }
        })
        .on_mouse_up(MouseButton::Left, |_, window, cx| release(window, cx))
        .on_mouse_up_out(MouseButton::Left, |_, window, cx| release(window, cx))
        .into_any_element()
}

/// The arrow let go: a press opens, a drag ends at the nearest side
fn release(window: &mut Window, cx: &mut App) {
    match HELD.take() {
        Some((_, true)) => {
            let to = win::pointer().and_then(|at| {
                super::screens::monitors::work_area_at(at.0, at.1).map(|area| nearest(at, area))
            });
            if let Some(to) = to {
                keep(to);
            }
            place(window);
            cx.refresh_windows();
        }
        Some((_, false)) => pull(window, cx),
        None => {}
    }
}

/// The window out at the edge, with its arrow on the inner side
pub fn with_handle(content: AnyElement, state: &Entity<AppState>) -> AnyElement {
    let side = edge().side;
    let st = state.clone();
    let handle = div()
        .id("voice-edge-handle")
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .map(|d| {
            if side.upright() {
                d.w(px(HANDLE)).h_full()
            } else {
                d.h(px(HANDLE)).w_full()
            }
        })
        .bg(super::frame::tok::bg_frame())
        .cursor_pointer()
        .hover(|d| d.bg(tok::bg_input()))
        .child(icon(arrow(side, true), 12., tok::fg_primary()))
        .tooltip(super::kit::tooltip::tooltip(super::voice_switch::hint(
            t("Hide to the side of the screen").into_owned(),
            super::voice_switch::Action::Show,
        )))
        .on_click(move |_, window, cx| tuck(&st, window, cx));
    let content = div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .map(|d| {
            if side.upright() {
                d.h_full()
            } else {
                d.w_full()
            }
        })
        .child(content);
    let whole = div()
        .size_full()
        .flex()
        .when(!side.upright(), |d| d.flex_col());
    match side {
        Side::Right | Side::Bottom => whole.child(handle).child(content),
        Side::Left | Side::Top => whole.child(content).child(handle),
    }
    .into_any_element()
}

use gpui_component::WindowExt as _;

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = (0, 0, 1920, 1032);

    #[test]
    fn it_sits_on_its_side_and_stays_inside() {
        let at = |side, at| Edge { side, at };
        assert_eq!(corner(at(Side::Right, 0.5), SCREEN, 26, 84), (1894, 474));
        assert_eq!(corner(at(Side::Left, 0.), SCREEN, 26, 84), (0, 0));
        assert_eq!(corner(at(Side::Top, 1.), SCREEN, 84, 26), (1836, 0));
        assert_eq!(corner(at(Side::Bottom, 0.5), SCREEN, 380, 684), (770, 348));
        // the window near a corner is moved in, not cut
        assert_eq!(corner(at(Side::Right, 0.95), SCREEN, 404, 660), (1516, 372));
        // a second screen on the left has negative places
        assert_eq!(
            corner(at(Side::Left, 0.5), (-1920, 0, 0, 1080), 26, 84),
            (-1920, 498)
        );
    }

    #[test]
    fn a_drag_ends_at_the_nearest_side() {
        assert_eq!(
            nearest((1900, 258), SCREEN),
            Edge {
                side: Side::Right,
                at: 0.25
            }
        );
        assert_eq!(
            nearest((30, 516), SCREEN),
            Edge {
                side: Side::Left,
                at: 0.5
            }
        );
        assert_eq!(
            nearest((960, 12), SCREEN),
            Edge {
                side: Side::Top,
                at: 0.5
            }
        );
        assert_eq!(
            nearest((480, 1030), SCREEN),
            Edge {
                side: Side::Bottom,
                at: 0.25
            }
        );
    }

    #[test]
    fn the_arrow_points_where_the_window_goes() {
        assert_eq!(arrow(Side::Right, false), "caret-left");
        assert_eq!(arrow(Side::Right, true), "caret-right");
        assert_eq!(arrow(Side::Bottom, false), "caret-up");
        for side in [Side::Right, Side::Left, Side::Top, Side::Bottom] {
            for out in [true, false] {
                assert!(super::super::voice::has_icon(arrow(side, out)));
            }
        }
        for name in ["phone", "microphone", "microphone-slash"] {
            assert!(super::super::voice::has_icon(name));
        }
    }

    #[test]
    fn the_side_is_kept() {
        let kept = serde_json::to_string(&Edge {
            side: Side::Top,
            at: 0.25,
        })
        .unwrap();
        assert_eq!(kept, r#"{"side":"top","at":0.25}"#);
        let old: crate::desktop::DesktopConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(old.voice_edge, Edge::default());
    }
}

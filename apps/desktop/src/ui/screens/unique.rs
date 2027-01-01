//! (lane screens, Maher 2026-12-15) One channel, one pane. A channel (or
//! conversation) already on screen in split view's other side, or in a part
//! of the Screen layout, is not opened a second time: that pane takes the
//! focus and flashes its edge in the accent instead, and the place pickers
//! grey it out.
//!
//! The web has no words for it (no msgid "already open"), so the flash is
//! the whole answer; nothing is written.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use gpui::{AnyElement, App, IntoElement, Styled as _, Window, div, px};

use crate::state::Route;
use crate::ui::tabs::{path_route, route_path};

/// A pane of the window
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pane {
    /// the page (split view's main side, or the part "where I am")
    Main,
    /// split view's side
    Side,
    /// a place part of the Screen layout, by its id
    Part(String),
}

const FLASH: Duration = Duration::from_millis(700);

thread_local! {
    static FLASHING: RefCell<Option<(Pane, Instant)>> = const { RefCell::new(None) };
}

/// The channel (or conversation) a place shows, if it is one
pub fn channel_of(route: &Route) -> Option<&str> {
    match route {
        Route::Channel { channel, .. } => Some(channel),
        Route::Conversation(channel) => Some(channel),
        _ => None,
    }
}

/// Do two places show the same channel?
pub fn same(a: &Route, b: &Route) -> bool {
    match (channel_of(a), channel_of(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// The other panes and their places now: split view's side (when shown and
/// the window wide), the place parts (when the Screen layout is on).
fn panes(main: &Route) -> Vec<(Pane, Route)> {
    let mut out = vec![(Pane::Main, main.clone())];
    if crate::ui::tabs::split_shown()
        && let Some(side) = crate::ui::tabs::side_path()
    {
        out.push((Pane::Side, path_route(&side)));
    }
    if crate::ui::screen_parts::on() {
        for part in crate::ui::settings::screen_layout::get().parts {
            if part.kind == "place"
                && let Some(path) = part.path
            {
                out.push((Pane::Part(part.id), path_route(&path)));
            }
        }
    }
    out
}

/// The pane other than `here` that shows the channel of `path`.
pub fn open_elsewhere(main: &Route, path: &str, here: &Pane) -> Option<Pane> {
    let target = path_route(path);
    channel_of(&target)?;
    panes(main)
        .into_iter()
        .find(|(p, r)| p != here && same(r, &target))
        .map(|(p, _)| p)
}

/// `AppState::navigate`, first thing: a channel already shown in another
/// pane is not opened again where the navigation would go; that pane gets
/// the focus and flashes. `true`: taken.
pub fn claim(main: &Route, target: &Route, cx: &mut App) -> bool {
    if channel_of(target).is_none() {
        return false;
    }
    let side_focused = crate::ui::tabs::split_shown() && crate::ui::tabs::side_has_focus();
    let here = if side_focused { Pane::Side } else { Pane::Main };
    let Some(there) = open_elsewhere(main, &route_path(target), &here) else {
        return false;
    };
    match &there {
        Pane::Main => cx.defer(|cx| crate::ui::tabs::focus(false, cx)),
        Pane::Side => cx.defer(|cx| crate::ui::tabs::focus(true, cx)),
        Pane::Part(_) => {}
    }
    flash(there, cx);
    true
}

/// Flashes a pane's edge.
pub fn flash(pane: Pane, cx: &mut App) {
    FLASHING.with(|f| *f.borrow_mut() = Some((pane, Instant::now())));
    cx.refresh_windows();
}

/// The flash over `pane` while it lasts: a 2 px accent edge fading out
/// (none with reduced motion after the first frame's full edge).
pub fn overlay(pane: &Pane, window: &Window, cx: &App) -> Option<AnyElement> {
    let started = FLASHING.with(|f| {
        f.borrow()
            .as_ref()
            .filter(|(p, _)| p == pane)
            .map(|(_, at)| *at)
    })?;
    let k = started.elapsed().as_secs_f32()
        / (FLASH.as_secs_f32() * crate::ui::kit::motion::slow(1) as f32);
    if k >= 1. {
        FLASHING.with(|f| f.borrow_mut().take());
        return None;
    }
    window.request_animation_frame();
    // (lane motion) still under the app's or the device's reduced motion, as CSS
    let o = if crate::ui::kit::motion::reduced(cx) || crate::ui::kit::presence::css_still() {
        1.
    } else {
        1. - k * k
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .border_2()
            .border_color(crate::ui::frame::tok::accent().opacity(o))
            .rounded(px(4.))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_channel_in_two_places() {
        let a = Route::Channel {
            server: "s".into(),
            channel: "c".into(),
        };
        let b = path_route("/server/s/channel/c");
        assert!(same(&a, &b));
        assert!(!same(
            &a,
            &Route::Channel {
                server: "s".into(),
                channel: "d".into()
            }
        ));
        assert!(!same(&Route::Friends, &Route::Friends));
    }
}

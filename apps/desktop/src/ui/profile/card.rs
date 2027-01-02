//! The profile popout beside a name or an avatar (`floating/UserCard.tsx`):
//! the same parts as the full profile in a 360 px card, its own corner
//! (edit, "...", close), Add friend on the banner's edge, the message box as
//! its foot. A click on the banner or the picture opens the full profile.
//!
//! One card at a time, in a layer the window root draws once:
//! `.child(crate::ui::profile::card_overlay(cx))`. Open one with
//! [`super::open_card`]. Esc or a click outside closes it.

use gpui::{
    AnyElement, App, AppContext, Context, Edges, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Render, Styled, Window, anchored, deferred, div,
    prelude::FluentBuilder as _, px,
};

use gpui_component::WindowExt as _;

use super::ProfileView;

pub struct CardHost {
    open: Option<(Entity<ProfileView>, Point<Pixels>)>,
    focus: FocusHandle,
    /// Opened from a dialog (a mention in a full profile): drawn above it,
    /// and gone with it
    above: bool,
    /// Which corner of the card sits at the point (`placement`)
    anchor: gpui::Anchor,
}

struct HostGlobal(Entity<CardHost>);
impl gpui::Global for HostGlobal {}

fn host(cx: &mut App) -> Entity<CardHost> {
    if let Some(h) = cx.try_global::<HostGlobal>() {
        return h.0.clone();
    }
    let h = cx.new(|cx| CardHost {
        open: None,
        focus: cx.focus_handle(),
        above: false,
        anchor: gpui::Anchor::TopLeft,
    });
    cx.set_global(HostGlobal(h.clone()));
    h
}

/// The card layer for the window root
pub fn overlay(cx: &mut App) -> Entity<CardHost> {
    host(cx)
}

pub(super) fn show(
    view: Entity<ProfileView>,
    at: Point<Pixels>,
    anchor: gpui::Anchor,
    window: &mut Window,
    cx: &mut App,
) {
    let h = host(cx);
    let above = window.has_active_dialog(cx);
    h.update(cx, |host, cx| {
        host.above = above;
        host.anchor = anchor;
        host.open = Some((view, at));
        cx.notify();
    });
    let focus = h.read(cx).focus.clone();
    window.focus(&focus, cx);
}

/// Closes the open card
pub fn close(cx: &mut App) {
    if cx.try_global::<HostGlobal>().is_none() {
        return;
    }
    let h = host(cx);
    h.update(cx, |host, cx| {
        if host.open.take().is_some() {
            cx.notify();
        }
    });
}

/// A dialog opens: a card that stands above the dialogs would cover it
pub fn give_way(cx: &mut App) {
    if cx
        .try_global::<HostGlobal>()
        .is_some_and(|h| h.0.read(cx).above)
    {
        close(cx);
    }
}

/// Whether a card is open
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<HostGlobal>()
        .is_some_and(|h| h.0.read(cx).open.is_some())
}

impl Render for CardHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // opened from a dialog: it goes with the dialog
        if self.above && self.open.is_some() && !window.has_active_dialog(cx) {
            self.open = None;
        }
        // FloatingManager's MotionPresence, area "popouts": in, and out with
        // the last card
        let leaving = self.open.is_none();
        let Some(((view, at), frame)) = crate::ui::kit::presence::presence(
            "user-card-motion",
            self.open.clone(),
            crate::ui::kit::motion::MotionArea::Popouts,
            true,
            window,
            cx,
        ) else {
            return div().into_any_element();
        };
        // the card and its frame stay on screen with 12 px to spare
        // (`framePadding`); 8 px without a frame
        let (x, top, bottom) = view.read(cx).frame_room(cx);
        let edge = |room: f32| px(if room > 0. { room + 12. } else { 8. });
        let margin = Edges {
            top: edge(top),
            bottom: edge(bottom),
            left: edge(x),
            right: edge(x),
        };
        let card: AnyElement = frame
            .apply(div())
            .id("user-card")
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.open = None;
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                // the card's own "..." menu floats outside it
                if crate::ui::menus::is_open(cx) || super::server_card::is_open(cx) {
                    return;
                }
                this.open = None;
                cx.notify();
            }))
            .child(view)
            .when(leaving, |d| {
                d.child(div().absolute().top_0().left_0().size_full().occlude())
            })
            .into_any_element();
        let placed = anchored()
            .anchor(self.anchor)
            .position(at)
            .snap_to_window_with_margin(margin)
            .child(card);
        if self.above {
            // above dialogs, under the server tag's card and the menus
            deferred(placed).with_priority(140).into_any_element()
        } else {
            placed.into_any_element()
        }
    }
}

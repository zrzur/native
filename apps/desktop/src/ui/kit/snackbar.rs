//! `components/design/Snackbar.tsx`: one short message at a time near an
//! edge of the window. The host is at most 420 wide, 16 from the edge
//! (bottom centre by default; top, and the start / end corners). A toast:
//! gap 8, padding 8 12, at least 44 high, radius `--z-shape-menu`, the
//! floating sheet; the message 13/20; an optional text action (small text
//! button) and a close button (24, x 14, hover `--z-float-hover`). It
//! fades in over 200ms and closes by itself after 5 s unless it has an
//! action. `Snackbars::show` queues one; put `snackbar_host(cx)` last in
//! the window's root.

use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AsyncApp, Global, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use zrzur_i18n::t;

use super::{
    button::{Button, ButtonSize, ButtonVariant},
    hrow,
    icon::icon,
    tokens,
    tooltip::tooltip,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SnackbarPlacement {
    #[default]
    Bottom,
    BottomStart,
    BottomEnd,
    Top,
    TopStart,
    TopEnd,
}

#[derive(Clone)]
pub struct SnackbarItem {
    pub message: SharedString,
    pub action: Option<(SharedString, Rc<dyn Fn(&mut Window, &mut App)>)>,
    pub closeable: bool,
    pub placement: SnackbarPlacement,
    /// ms; None = 5000 without an action, never with one
    pub auto_close: Option<u64>,
    id: u64,
    /// fading out (`data-visible="false"`), removed 160 ms later
    leaving: bool,
}

impl SnackbarItem {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            action: None,
            closeable: false,
            placement: SnackbarPlacement::Bottom,
            auto_close: None,
            id: 0,
            leaving: false,
        }
    }
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        f: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(f)));
        self
    }
    pub fn closeable(mut self) -> Self {
        self.closeable = true;
        self
    }
    pub fn placement(mut self, p: SnackbarPlacement) -> Self {
        self.placement = p;
        self
    }
    pub fn auto_close(mut self, ms: u64) -> Self {
        self.auto_close = Some(ms);
        self
    }
}

/// The queue (`SnackbarController`).
#[derive(Default)]
pub struct Snackbars {
    items: VecDeque<SnackbarItem>,
    next: u64,
}

impl Global for Snackbars {}

impl Snackbars {
    /// `show`: queue a message; returns its id.
    pub fn show(mut item: SnackbarItem, cx: &mut App) -> u64 {
        let s = cx.default_global::<Snackbars>();
        s.next += 1;
        item.id = s.next;
        let id = item.id;
        let delay = item
            .auto_close
            .unwrap_or(if item.action.is_some() { 0 } else { 5000 });
        s.items.push_back(item);
        if delay > 0 {
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                cx.update(|cx| Snackbars::dismiss(id, cx));
            })
            .detach();
        }
        cx.refresh_windows();
        id
    }
    /// `dismiss`: the toast fades out (`setVisible(false)`) and goes 160 ms
    /// later (`setTimeout(onClose, 160)`), as on the web.
    pub fn dismiss(id: u64, cx: &mut App) {
        if let Some(s) = cx.try_global::<Snackbars>()
            && s.items.iter().any(|i| i.id == id && !i.leaving)
        {
            if let Some(i) = cx.global_mut::<Snackbars>().items.iter_mut().find(|i| i.id == id) {
                i.leaving = true;
            }
            cx.refresh_windows();
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(Duration::from_millis(160)).await;
                cx.update(|cx| {
                    if let Some(s) = cx.try_global::<Snackbars>()
                        && s.items.iter().any(|i| i.id == id)
                    {
                        cx.global_mut::<Snackbars>().items.retain(|i| i.id != id);
                        cx.refresh_windows();
                    }
                });
            })
            .detach();
        }
    }
}

/// The toast alone (for a gallery or a pinned message).
pub fn snackbar_toast(item: &SnackbarItem, cx: &App) -> gpui::Div {
    let tk = tokens(cx);
    let id = item.id;
    let hover = tk.float_hover;
    hrow()
        .w_full()
        .gap(px(8.))
        .py(px(8.))
        .px(px(12.))
        .min_h(px(44.))
        .items_center()
        .rounded(px(tk.shape_menu()))
        .bg(tk.popover_bg)
        .border_1()
        .border_color(tk.popover_border)
        .shadow(tk.popover_lift())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(tk.fg_primary)
                .child(item.message.clone()),
        )
        .when_some(item.action.clone(), |d, (label, f)| {
            d.child(
                Button::new(("kit-snack-action", id))
                    .variant(ButtonVariant::Text)
                    .size(ButtonSize::Sm)
                    .label(label)
                    .on_click(move |_, w, cx| {
                        f(w, cx);
                        Snackbars::dismiss(id, cx);
                    }),
            )
        })
        .when(item.closeable, |d| {
            d.child(
                div()
                    .id(("kit-snack-close", id))
                    .flex_none()
                    .size(px(24.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(icon("x", 14., tk.fg_muted))
                    .tooltip(tooltip(t("Dismiss").into_owned()))
                    .on_click(move |_, _, cx| Snackbars::dismiss(id, cx)),
            )
        })
}

/// The host: the first queued message at its place, or None.
pub fn snackbar_host(cx: &App) -> Option<AnyElement> {
    let item = cx.try_global::<Snackbars>()?.items.front()?.clone();
    let rtl = super::rtl();
    let (top, side) = match item.placement {
        SnackbarPlacement::Bottom => (false, 0),
        SnackbarPlacement::BottomStart => (false, -1),
        SnackbarPlacement::BottomEnd => (false, 1),
        SnackbarPlacement::Top => (true, 0),
        SnackbarPlacement::TopStart => (true, -1),
        SnackbarPlacement::TopEnd => (true, 1),
    };
    let side = if rtl { -side } else { side };
    let toast = div()
        .w(px(420.))
        .max_w_full()
        .child(snackbar_toast(&item, cx));
    // Snackbar.tsx `Toast`: a CSS transition (whatever the Animations
    // switch says): opacity and translateY(8px) → 0, 200ms
    // cubic-bezier(0.2, 0, 0, 1); leaving runs it back. Reduced motion: no
    // movement.
    let still = super::presence::css_still();
    let leaving = item.leaving;
    let toast = super::presence::css_once(
        toast,
        (if leaving { "kit-snack-out" } else { "kit-snack-in" }, item.id as usize),
        200,
        super::presence::Curve::Standard,
        move |el, t| {
            let v = if leaving { 1. - t } else { t };
            let y = if still { 0. } else { 8. * (1. - v) };
            el.opacity(v).relative().top(px(y))
        },
    );
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .px(px(16.))
            .map(|d| {
                if top {
                    d.top(px(16.))
                } else {
                    d.bottom(px(16.))
                }
            })
            .flex()
            .map(|d| match side {
                -1 => d.justify_start(),
                1 => d.justify_end(),
                _ => d.justify_center(),
            })
            .child(toast)
            .into_any_element(),
    )
}

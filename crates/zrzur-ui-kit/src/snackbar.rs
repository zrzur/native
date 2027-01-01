//! `components/design/Snackbar.tsx`: short messages near an edge of the
//! window, and the app's one toast (lane motion: every "Saved",
//! "Downloaded: clip.mp4", "Password changed" goes here, so they all look
//! and move alike). The host is at most 420 wide, 16 from the edge
//! (bottom centre by default; top, and the start / end corners). A toast:
//! gap 8, padding 8 12, at least 44 high, radius `--z-shape-menu`, the
//! floating sheet; the message 13/20; an optional text action (small text
//! button) and a close button (24, glyph 14, hover `--z-float-hover`),
//! centred on the message line. It closes by itself after 5 s unless it has
//! an action (the web's timing); the pointer resting on it or holding it
//! keeps it.
//!
//! Motion (lane motion, 2026-12-15, Maher: "a distinctive enter and exit"):
//! - enter: rises 16 px with a slight spring (240 ms,
//!   cubic-bezier(0.34, 1.32, 0.64, 1)) and fades in (160 ms); the toasts
//!   already shown make room smoothly (the new slot grows, 240 ms standard);
//! - exit: fades and drops 10 px (180 ms, accelerate), then its slot closes
//!   (200 ms standard) so the others reflow;
//! - swipe: drag a toast sideways; it follows the pointer and fades; let go
//!   past 90 px (or flicked) and it flies off that way, else it springs back;
//! - up to three show at once, newest nearest the edge; a fourth sends the
//!   oldest away;
//! - reduced motion (app or device): fades only (120 ms), no spring, no
//!   slot animation. Frames are asked for only while something moves.
//!
//! `Snackbars::show` queues one (`notify` for a plain closeable message);
//! put `snackbar_host(cx)` last in the window's root.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AsyncApp, DispatchPhase, Global, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, MouseUpEvent, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px,
};
use zrzur_i18n::t;

use super::{
    button::{Button, ButtonSize, ButtonVariant},
    hrow,
    icon::icon,
    presence::{Curve, css_still},
    tokens,
    tooltip::tooltip,
};

/// toasts shown at once per place
const MAX_SHOWN: usize = 3;
const GAP: f32 = 8.;
const ENTER: u64 = 240;
const FADE_IN: u64 = 160;
const EXIT: u64 = 180;
const COLLAPSE: u64 = 200;
const REDUCED: u64 = 120;
/// a release this far sideways (px) dismisses
const SWIPE: f32 = 90.;
/// or this fast (px per ms)
const FLICK: f32 = 0.55;
const SPRING: Curve = Curve::Bezier(0.34, 1.32, 0.64, 1.);
const ACCEL: Curve = Curve::Bezier(0.4, 0., 1., 1.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum SnackbarPlacement {
    #[default]
    Bottom,
    BottomStart,
    BottomEnd,
    Top,
    TopStart,
    TopEnd,
}

#[derive(Clone, Copy, Debug)]
struct Leaving {
    at: Instant,
    /// sideways offset when let go (swipe), and the side it flies to (0: none)
    dx: f32,
    dir: f32,
}

#[derive(Clone)]
pub struct SnackbarItem {
    pub message: SharedString,
    /// drawn in place of the message (a word and a file name, say)
    content: Option<Rc<dyn Fn() -> AnyElement>>,
    pub action: Option<(SharedString, Rc<dyn Fn(&mut Window, &mut App)>)>,
    pub closeable: bool,
    pub placement: SnackbarPlacement,
    /// ms; None = 5000 without an action, never with one
    pub auto_close: Option<u64>,
    id: u64,
    born: Instant,
    leaving: Option<Leaving>,
}

impl SnackbarItem {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            content: None,
            action: None,
            closeable: false,
            placement: SnackbarPlacement::Bottom,
            auto_close: None,
            id: 0,
            born: Instant::now(),
            leaving: None,
        }
    }
    /// Draw `build()` in place of the message text.
    pub fn content(mut self, build: impl Fn() -> AnyElement + 'static) -> Self {
        self.content = Some(Rc::new(build));
        self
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

/// A plain message with a close button (the app's toast).
pub fn notify(message: impl Into<SharedString>, cx: &mut App) -> u64 {
    Snackbars::show(SnackbarItem::new(message).closeable(), cx)
}

#[derive(Clone, Copy)]
struct Press {
    id: u64,
    x0: f32,
    y0: f32,
    dx: f32,
    /// moved past the slop: a drag, not a click
    dragging: bool,
    last: (f32, Instant),
    /// px per ms, smoothed
    vel: f32,
}

#[derive(Default)]
struct Ui {
    press: Option<Press>,
    /// springing back after a short drag: (from dx, since)
    back: HashMap<u64, (f32, Instant)>,
    /// measured slot heights (toast + gap)
    heights: HashMap<u64, f32>,
    hovered: Option<u64>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

fn ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    UI.with(|u| f(&mut u.borrow_mut()))
}

fn ms(d: u64) -> u64 {
    super::motion::slow(d)
}

fn elapsed(at: Instant) -> f32 {
    at.elapsed().as_secs_f32() * 1000.
}

impl Snackbars {
    /// `show`: queue a message; returns its id.
    pub fn show(mut item: SnackbarItem, cx: &mut App) -> u64 {
        let s = cx.default_global::<Snackbars>();
        s.next += 1;
        item.id = s.next;
        item.born = Instant::now();
        let id = item.id;
        let place = item.placement;
        let delay = item
            .auto_close
            .unwrap_or(if item.action.is_some() { 0 } else { 5000 });
        s.items.push_back(item);
        // more than three at one place: the oldest goes
        let shown: Vec<u64> = s
            .items
            .iter()
            .filter(|i| i.placement == place && i.leaving.is_none())
            .map(|i| i.id)
            .collect();
        if shown.len() > MAX_SHOWN {
            for old in &shown[..shown.len() - MAX_SHOWN] {
                Snackbars::dismiss(*old, cx);
            }
        }
        if delay > 0 {
            // (ZRZUR_MOTION_SLOW stretches it too, so tests can catch the toast)
            schedule_close(id, ms(delay), cx);
        }
        cx.refresh_windows();
        id
    }
    /// `dismiss`: the toast leaves (fade and drop, then its slot closes) and
    /// is removed.
    /// Is that message still on screen (or waiting for its turn)?
    pub fn holds(id: u64, cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|s| s.items.iter().any(|i| i.id == id))
    }

    pub fn dismiss(id: u64, cx: &mut App) {
        Self::leave(id, 0., 0., cx);
    }

    fn leave(id: u64, dx: f32, dir: f32, cx: &mut App) {
        let Some(s) = cx.try_global::<Snackbars>() else {
            return;
        };
        if !s.items.iter().any(|i| i.id == id && i.leaving.is_none()) {
            return;
        }
        if let Some(i) = cx
            .global_mut::<Snackbars>()
            .items
            .iter_mut()
            .find(|i| i.id == id)
        {
            i.leaving = Some(Leaving {
                at: Instant::now(),
                dx,
                dir,
            });
        }
        ui(|u| {
            u.back.remove(&id);
            if u.press.is_some_and(|p| p.id == id) {
                u.press = None;
            }
        });
        cx.refresh_windows();
        let gone = if css_still() {
            ms(REDUCED)
        } else {
            ms(EXIT + COLLAPSE)
        };
        cx.spawn(async move |cx: &mut AsyncApp| {
            cx.background_executor()
                .timer(Duration::from_millis(gone + 16))
                .await;
            cx.update(|cx| {
                if let Some(s) = cx.try_global::<Snackbars>()
                    && s.items.iter().any(|i| i.id == id)
                {
                    cx.global_mut::<Snackbars>().items.retain(|i| i.id != id);
                    ui(|u| {
                        u.heights.remove(&id);
                        if u.hovered == Some(id) {
                            u.hovered = None;
                        }
                    });
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }
}

/// Closes `id` after `delay` ms; while the pointer rests on it or holds it,
/// later.
fn schedule_close(id: u64, delay: u64, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(delay))
            .await;
        cx.update(|cx| {
            let held = ui(|u| u.hovered == Some(id) || u.press.is_some_and(|p| p.id == id));
            if held {
                schedule_close(id, 1500, cx);
            } else {
                Snackbars::dismiss(id, cx);
            }
        });
    })
    .detach();
}

/// The toast alone (for a gallery or a pinned message).
pub fn snackbar_toast(item: &SnackbarItem, cx: &App) -> gpui::Div {
    let tk = tokens(cx);
    let id = item.id;
    let hover = tk.float_hover;
    let body: AnyElement = match &item.content {
        Some(build) => build(),
        None => item.message.clone().into_any_element(),
    };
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
                .flex()
                .items_center()
                // Arabic: the message starts at the right edge
                .when(super::rtl(), |d| d.justify_end())
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(tk.fg_primary)
                // may shrink and wrap: a long notice (the crash one) ran
                // out of the toast past its buttons
                .child(div().min_w_0().max_w_full().child(body)),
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
                    .self_center()
                    .size(px(24.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    // the glyph alone, centred in its 24 px box (no line box
                    // around it, so it sits on the text's middle)
                    .child(
                        div()
                            .size(px(14.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("x", 14., tk.fg_muted)),
                    )
                    .tooltip(tooltip(t("Dismiss").into_owned()))
                    .on_click(move |_, _, cx| Snackbars::dismiss(id, cx)),
            )
        })
}

/// The host: every shown toast at its place, or None.
pub fn snackbar_host(cx: &App) -> Option<AnyElement> {
    let s = cx.try_global::<Snackbars>()?;
    if s.items.is_empty() || crate::host::loading_covering() {
        return None;
    }
    Some(Host.into_any_element())
}

#[derive(IntoElement)]
struct Host;

/// Where one toast is drawn now, and whether it still moves.
struct Pose {
    x: f32,
    y: f32,
    opacity: f32,
    /// the slot's height, None = its own
    slot: Option<f32>,
    moving: bool,
}

fn pose(item: &SnackbarItem, top: bool, still: bool) -> Pose {
    let id = item.id;
    let measured = ui(|u| u.heights.get(&id).copied()).unwrap_or(44. + 2. + GAP);
    let drop = if top { -10. } else { 10. };
    if let Some(l) = item.leaving {
        let e = elapsed(l.at);
        if still {
            let t = (e / ms(REDUCED) as f32).min(1.);
            return Pose {
                x: l.dx,
                y: 0.,
                opacity: 1. - t,
                slot: None,
                moving: t < 1.,
            };
        }
        let exit = ms(EXIT) as f32;
        let t = (e / exit).min(1.);
        let a = ACCEL.ease(t);
        let (x, y) = if l.dir != 0. {
            (l.dx + l.dir * 460. * a, 0.)
        } else {
            (0., drop * a)
        };
        let c = ((e - exit) / ms(COLLAPSE) as f32).clamp(0., 1.);
        let slot = (e > exit).then(|| measured * (1. - Curve::Standard.ease(c)));
        return Pose {
            x,
            y,
            opacity: 1. - t,
            slot,
            moving: c < 1.,
        };
    }
    let e = elapsed(item.born);
    let press = ui(|u| u.press.filter(|p| p.id == id && p.dragging).map(|p| p.dx));
    let back = ui(|u| u.back.get(&id).copied());
    let (x, back_moving) = match (press, back) {
        (Some(dx), _) => (dx, false),
        (None, Some((from, at))) => {
            let t = (elapsed(at) / ms(260) as f32).min(1.);
            if t >= 1. {
                ui(|u| u.back.remove(&id));
            }
            (from * (1. - if still { t } else { SPRING.ease(t) }), t < 1.)
        }
        _ => (0., false),
    };
    let fade_drag = 1. - (x.abs() / 260.).min(0.6);
    if still {
        let t = (e / ms(REDUCED) as f32).min(1.);
        return Pose {
            x,
            y: 0.,
            opacity: t * fade_drag,
            slot: None,
            moving: t < 1. || back_moving,
        };
    }
    let te = (e / ms(ENTER) as f32).min(1.);
    let tf = (e / ms(FADE_IN) as f32).min(1.);
    let rise = if top { -16. } else { 16. };
    let y = rise * (1. - SPRING.ease(te));
    let slot = (te < 1.).then(|| measured * Curve::Standard.ease(te));
    Pose {
        x,
        y,
        opacity: Curve::EaseOut.ease(tf) * fade_drag,
        slot,
        moving: te < 1. || back_moving,
    }
}

impl RenderOnce for Host {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(s) = cx.try_global::<Snackbars>() else {
            return div().into_any_element();
        };
        let items: Vec<SnackbarItem> = s.items.iter().cloned().collect();
        let rtl = super::rtl();
        let still = css_still();
        let mut groups: Vec<(SnackbarPlacement, Vec<SnackbarItem>)> = Vec::new();
        for i in items {
            match groups.iter_mut().find(|(p, _)| *p == i.placement) {
                Some((_, v)) => v.push(i),
                None => groups.push((i.placement, vec![i])),
            }
        }
        let mut moving = false;
        let mut root = div().absolute().top_0().left_0().size_full();
        for (place, list) in groups {
            let (top, side) = match place {
                SnackbarPlacement::Bottom => (false, 0),
                SnackbarPlacement::BottomStart => (false, -1),
                SnackbarPlacement::BottomEnd => (false, 1),
                SnackbarPlacement::Top => (true, 0),
                SnackbarPlacement::TopStart => (true, -1),
                SnackbarPlacement::TopEnd => (true, 1),
            };
            let side = if rtl { -side } else { side };
            let mut col = div()
                .absolute()
                .left_0()
                .right_0()
                .px(px(16.))
                // bottom 16 plus `--snackbar-offset-bottom` (80, over the chat bar)
                .map(|d| {
                    if top {
                        d.top(px(16. - GAP))
                    } else {
                        d.bottom(px(16. + 80.))
                    }
                })
                .flex()
                .flex_col()
                .map(|d| match side {
                    -1 => d.items_start(),
                    1 => d.items_end(),
                    _ => d.items_center(),
                });
            // newest nearest the edge
            let ordered: Vec<SnackbarItem> = if top {
                list.into_iter().rev().collect()
            } else {
                list
            };
            for item in ordered {
                let p = pose(&item, top, still);
                moving |= p.moving;
                col = col.child(slot(&item, p, top, cx));
            }
            root = root.child(col);
        }
        if moving {
            window.request_animation_frame();
        }
        // a held toast follows the pointer anywhere in the window
        if ui(|u| u.press.is_some()) {
            root = root.child(listener());
        }
        root.into_any_element()
    }
}

fn slot(item: &SnackbarItem, p: Pose, top: bool, cx: &App) -> AnyElement {
    let id = item.id;
    let toast = snackbar_toast(item, cx)
        .id(("kit-snack", id))
        .relative()
        .left(px(p.x))
        .top(px(p.y))
        .opacity(p.opacity.clamp(0., 1.))
        .on_hover(move |h, _, _| {
            ui(|u| {
                if *h {
                    u.hovered = Some(id);
                } else if u.hovered == Some(id) {
                    u.hovered = None;
                }
            })
        })
        .when(item.leaving.is_none(), |d| {
            d.on_mouse_down(MouseButton::Left, move |e, window, _| {
                let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
                ui(|u| {
                    let dx = u.back.remove(&id).map(|(from, _)| from).unwrap_or(0.);
                    u.press = Some(Press {
                        id,
                        x0: x - dx,
                        y0: y,
                        dx,
                        dragging: dx != 0.,
                        last: (x, Instant::now()),
                        vel: 0.,
                    });
                });
                window.refresh();
            })
        });
    let measure = canvas(
        move |b, _, _| {
            let h = f32::from(b.size.height);
            ui(|u| u.heights.insert(id, h));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let inner = div()
        .relative()
        .flex_none()
        .w_full()
        .map(|d| if top { d.pb(px(GAP)) } else { d.pt(px(GAP)) })
        .child(toast)
        .child(measure);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(420.))
        .max_w_full()
        .when_some(p.slot, |d, h| d.h(px(h.max(0.))))
        // a growing or closing slot keeps the toast at the edge side; the
        // rest of it overflows inward while it fades
        .map(|d| {
            if top {
                d.justify_start()
            } else {
                d.justify_end()
            }
        })
        .child(inner)
        .into_any_element()
}

/// Window-wide pointer listeners while a toast is held.
fn listener() -> AnyElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|ev: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                let changed = ui(|u| {
                    let Some(p) = u.press.as_mut() else {
                        return false;
                    };
                    let dx = x - p.x0;
                    if !p.dragging && (dx.abs() > 4. && dx.abs() > (y - p.y0).abs()) {
                        p.dragging = true;
                    }
                    let dt = elapsed(p.last.1).max(1.);
                    p.vel = p.vel * 0.6 + ((x - p.last.0) / dt) * 0.4;
                    p.last = (x, Instant::now());
                    if p.dragging {
                        p.dx = dx;
                    }
                    p.dragging
                });
                if changed {
                    window.refresh();
                }
            });
            window.on_mouse_event(|ev: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                    return;
                }
                let Some(p) = ui(|u| u.press.take()) else {
                    return;
                };
                if !p.dragging {
                    return;
                }
                // the release that ends a drag is not a click on the toast
                cx.stop_propagation();
                let fast =
                    p.vel.abs() > FLICK && p.dx.abs() > 20. && p.vel.signum() == p.dx.signum();
                if p.dx.abs() > SWIPE || fast {
                    Snackbars::leave(p.id, p.dx, p.dx.signum(), cx);
                } else {
                    ui(|u| u.back.insert(p.id, (p.dx, Instant::now())));
                }
                window.refresh();
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
    .into_any_element()
}

/// Dev command `kit-snack <text>` / `kit-snack-many`: show toasts (tests).
pub fn dev(cmd: &str, rest: &str, cx: &mut App) {
    match cmd {
        "kit-snack-many" => {
            for n in 1..=3 {
                notify(
                    format!(
                        "{} {n}",
                        if rest.is_empty() {
                            t("Saved").into_owned()
                        } else {
                            rest.to_owned()
                        }
                    ),
                    cx,
                );
            }
        }
        "kit-snack-clear" => {
            let ids: Vec<u64> = cx
                .try_global::<Snackbars>()
                .map(|s| s.items.iter().map(|i| i.id).collect())
                .unwrap_or_default();
            for id in ids {
                Snackbars::dismiss(id, cx);
            }
        }
        _ => {
            notify(
                if rest.is_empty() {
                    t("Saved").into_owned()
                } else {
                    rest.to_owned()
                },
                cx,
            );
        }
    }
}

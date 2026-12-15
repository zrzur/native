//! `components/design/Slider.tsx`: a 28px high track area with a 6px bar
//! (radius 999): the accent fill up to the value, `--z-slate-2` after it;
//! an 18px thumb (`--z-on-accent`, 2px accent-fill border; a 4px accent
//! ring at 20% on hover and while dragging); an optional 2×12 mark
//! (`--z-fg-secondary` at 70%) and the value text (12px
//! `--z-fg-secondary`, at least 40 wide, end-aligned) after it, gap 12.
//! Disabled 50%. Dragging follows the pointer outside the track too.

use std::rc::Rc;

use gpui::{
    App, Bounds, BoxShadow, DispatchPhase, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
    canvas, div, point, prelude::FluentBuilder, px, relative,
};

use super::{hrow, tokens};

type OnChange = Rc<dyn Fn(f32, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    mark: Option<f32>,
    value_label: Option<SharedString>,
    disabled: bool,
    on_change: Option<OnChange>,
}

#[derive(Default)]
struct Drag {
    bounds: Bounds<Pixels>,
    dragging: bool,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value,
            min: 0.,
            max: 100.,
            step: 1.,
            mark: None,
            value_label: None,
            disabled: false,
            on_change: None,
        }
    }
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }
    pub fn step(mut self, s: f32) -> Self {
        self.step = s;
        self
    }
    /// `mark`: a tick at a value (e.g. the default).
    pub fn mark(mut self, v: f32) -> Self {
        self.mark = Some(v);
        self
    }
    /// The value text after the track (`showValue` / `format`).
    pub fn value_label(mut self, s: impl Into<SharedString>) -> Self {
        self.value_label = Some(s.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Called while dragging (`onInput`) with the stepped value.
    pub fn on_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

fn value_at(x: Pixels, b: Bounds<Pixels>, min: f32, max: f32, step: f32, rtl: bool) -> f32 {
    // the thumb's centre travels 9px in from each end
    let w = (f32::from(b.size.width) - 18.).max(1.);
    let mut f = ((f32::from(x) - f32::from(b.origin.x) - 9.) / w).clamp(0., 1.);
    if rtl {
        f = 1. - f;
    }
    let raw = min + f * (max - min);
    let stepped = if step > 0. {
        (raw / step).round() * step
    } else {
        raw
    };
    stepped.clamp(min, max)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let rtl = super::rtl();
        let span = (self.max - self.min).max(f32::EPSILON);
        let frac = ((self.value - self.min) / span).clamp(0., 1.);
        let drag = window.use_keyed_state((self.id.clone(), "drag"), cx, |_, _| Drag::default());
        let dragging = drag.read(cx).dragging;
        let enabled = !self.disabled;
        let (min, max, step) = (self.min, self.max, self.step);
        let ring = vec![BoxShadow {
            color: t.accent.opacity(0.2),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(4.),
            inset: false,
        }];
        let ring_h = ring.clone();
        // fractions measured from the start edge, mirrored in RTL
        let at = |f: f32| if rtl { relative(1. - f) } else { relative(f) };
        let fill = div()
            .absolute()
            .top(px(11.))
            .h(px(6.))
            .rounded_full()
            .bg(t.accent_fill)
            .w(relative(frac))
            .map(|d| if rtl { d.right_0() } else { d.left_0() });
        let thumb_left = if rtl { 1. - frac } else { frac };
        let thumb = div()
            .absolute()
            .top(px(5.))
            // centre over the value: the track runs 9px in from each end
            .left(relative(thumb_left))
            .size(px(18.))
            .rounded_full()
            .bg(t.on_accent)
            .border_2()
            .border_color(t.accent_fill)
            .when(dragging, |d| d.shadow(ring.clone()))
            .when(enabled, |d| d.hover(move |s| s.shadow(ring_h.clone())));
        let on_change = self.on_change.clone();
        let drag_down = drag.clone();
        let f_down = on_change.clone();
        let drag_paint = drag.clone();
        let f_paint = on_change.clone();
        let track = div()
            .id(self.id.clone())
            .relative()
            .flex_1()
            .h(px(28.))
            .when(enabled, |d| d.cursor_pointer())
            // the bar
            .child(
                div()
                    .absolute()
                    .top(px(11.))
                    .left_0()
                    .right_0()
                    .h(px(6.))
                    .rounded_full()
                    .bg(t.slate2),
            )
            .child(fill)
            .when_some(self.mark, |d, m| {
                let mf = ((m - self.min) / span).clamp(0., 1.);
                d.child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .left(at(mf))
                        .ml(px(-1.))
                        .w(px(2.))
                        .h(px(12.))
                        .bg(t.fg_secondary)
                        .opacity(0.7),
                )
            })
            // the thumb rides in a box 18px narrower than the track
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(0.))
                    .right(px(18.))
                    .child(thumb),
            )
            .child(
                canvas(
                    move |bounds, _, cx| {
                        drag_paint.update(cx, |d, _| d.bounds = bounds);
                    },
                    move |_, _, window, _| {
                        let Some(f) = f_paint.filter(|_| enabled) else {
                            return;
                        };
                        let st = drag.clone();
                        let f2 = f.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || !st.read(cx).dragging {
                                return;
                            }
                            if e.pressed_button != Some(MouseButton::Left) {
                                st.update(cx, |d, cx| {
                                    d.dragging = false;
                                    cx.notify();
                                });
                                return;
                            }
                            let b = st.read(cx).bounds;
                            f2(value_at(e.position.x, b, min, max, step, rtl), window, cx);
                        });
                        let st = drag.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && st.read(cx).dragging {
                                st.update(cx, |d, cx| {
                                    d.dragging = false;
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when_some(f_down.filter(|_| enabled), move |d, f| {
                d.on_mouse_down(MouseButton::Left, move |e, window, cx| {
                    let b = drag_down.read(cx).bounds;
                    drag_down.update(cx, |d, cx| {
                        d.dragging = true;
                        cx.notify();
                    });
                    f(value_at(e.position.x, b, min, max, step, rtl), window, cx);
                })
            });
        hrow()
            .w_full()
            .items_center()
            .gap(px(12.))
            .when(!enabled, |d| d.opacity(t.disabled_opacity))
            .child(track)
            .when_some(self.value_label, |d, v| {
                d.child(
                    div()
                        .flex_none()
                        .min_w(px(40.))
                        .text_size(px(12.))
                        .text_color(t.fg_secondary)
                        .map(|d| if rtl { d.text_left() } else { d.text_right() })
                        .child(v),
                )
            })
    }
}

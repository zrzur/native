//! `components/design/Checkbox.tsx`: the web draws its checkbox as the same
//! switch track as `Toggle` (38×22, radius 11, a 16px knob 2px in, the
//! track `--z-field-bg` with a `--z-field-border-hover` border; on, the
//! accent fill and an `--z-on-accent` knob 16px to the end), with the label
//! after it (14/18, gap 10). Disabled 50%.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{hrow, surface::focus_ring, tokens};

/// The switch track alone (38×22, knob 16), shared with `Toggle`.
/// Positions are inside the 1px border: the knob sits 2px from the start
/// (off) or from the end (on), mirrored in RTL.
pub fn track(on: bool, cx: &App) -> gpui::Div {
    track_at(if on { 1. } else { 0. }, &tokens(cx))
}

/// The track part way between off (`v` 0) and on (`v` 1): the knob slides
/// 16px and the colours mix, as Toggle.tsx's `transition: transform 0.18s
/// var(--z-ease-standard), background-color 0.18s ease` draws it.
pub fn track_at(v: f32, t: &crate::theme::Tokens) -> gpui::Div {
    use super::presence::{lerp, lerp_color};
    let v = v.clamp(0., 1.);
    // LTR: 2 → 18 from the left; RTL: 18 → 2 (`translateX(-16px)`)
    let left = if super::rtl() { lerp(18., 2., v) } else { lerp(2., 18., v) };
    // off on a light page: a white knob in a grey track. The dark knob in a
    // pale one read as on
    let (ground, edge, knob) = if t.dark {
        (t.field_bg, t.field_border_hover, t.fg_secondary)
    } else {
        (t.support, gpui::transparent_black(), t.on_accent)
    };
    div()
        .relative()
        .flex_none()
        .w(px(38.))
        .h(px(22.))
        .rounded(px(11.))
        .border_1()
        .bg(lerp_color(ground, t.accent_fill, v))
        .border_color(lerp_color(edge, gpui::transparent_black(), v))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(left))
                .size(px(16.))
                .rounded_full()
                .bg(lerp_color(knob, t.on_accent, v)),
        )
}

/// Toggle.tsx's switch durations (`0.18s`).
pub const TOGGLE_MS: u32 = 180;

/// The track that eases between off and on over 180 ms (review item 19),
/// for callers without a `Window` (it reads the frame tokens in effect).
pub fn eased_track(id: impl Into<ElementId>, on: bool) -> AnyElement {
    super::presence::tweened(
        id,
        if on { 1. } else { 0. },
        TOGGLE_MS,
        super::presence::Curve::Standard,
        |v| track_at(v, &crate::tok::current()).into_any_element(),
    )
    .into_any_element()
}

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    disabled: bool,
    label: Option<SharedString>,
    children: Vec<AnyElement>,
    on_change: Option<OnChange>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            label: None,
            children: vec![],
            on_change: None,
        }
    }
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    pub fn child(mut self, e: impl IntoElement) -> Self {
        self.children.push(e.into_any_element());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Gets the new value.
    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let checked = self.checked;
        let focus = t.focus;
        let enabled = !self.disabled;
        let has_label = self.label.is_some() || !self.children.is_empty();
        let track_id = super::sub(&self.id, "track");
        let a11y_label = self.label.clone();
        hrow()
            .id(self.id)
            // (lane infra) a switch to screen readers, on or off, named by its label
            .role(gpui::Role::Switch)
            .aria_toggled(if checked { gpui::Toggled::True } else { gpui::Toggled::False })
            .when_some(a11y_label, |d, l| d.aria_label(l))
            .items_center()
            .gap(px(10.))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .tab_index(0).on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default()).focus_visible(move |s| s.shadow(focus_ring(focus)))
            })
            .when(!enabled, |d| {
                d.opacity(t.disabled_opacity).cursor_not_allowed()
            })
            .child(eased_track(track_id, checked))
            .when(has_label, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .text_color(t.fg_primary)
                        .when_some(self.label, |d, l| d.child(l))
                        .children(self.children),
                )
            })
            .when_some(self.on_change.filter(|_| enabled), |d, f| {
                d.on_click(move |_, w, cx| f(!checked, w, cx))
            })
    }
}

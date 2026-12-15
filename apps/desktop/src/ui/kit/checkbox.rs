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
    let t = tokens(cx);
    let at_end = on != super::rtl();
    div()
        .relative()
        .flex_none()
        .w(px(38.))
        .h(px(22.))
        .rounded(px(11.))
        .border_1()
        .when(on, |d| {
            d.bg(t.accent_fill).border_color(gpui::transparent_black())
        })
        .when(!on, |d| d.bg(t.field_bg).border_color(t.field_border_hover))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(if at_end { 18. } else { 2. }))
                .size(px(16.))
                .rounded_full()
                .bg(if on { t.on_accent } else { t.fg_secondary }),
        )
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
        hrow()
            .id(self.id)
            .items_center()
            .gap(px(10.))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .focus_visible(move |s| s.shadow(focus_ring(focus)))
            })
            .when(!enabled, |d| {
                d.opacity(t.disabled_opacity).cursor_not_allowed()
            })
            .child(track(checked, cx))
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

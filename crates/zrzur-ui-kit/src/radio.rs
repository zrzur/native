//! `components/design/Radio.tsx`: a column of options (gap 8), each a
//! 16px dot (1.5px border, `--z-fg-muted` at 70%; checked: the accent
//! border and an accent centre at 40%) and a 14px label 10px after it,
//! with an optional muted description. Disabled 50%.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::{hrow, surface::focus_ring, tokens};

#[derive(Clone)]
pub struct RadioOption {
    pub value: SharedString,
    pub label: SharedString,
    pub description: Option<SharedString>,
    pub disabled: bool,
}

impl RadioOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: None,
            disabled: false,
        }
    }
    pub fn description(mut self, d: impl Into<SharedString>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
}

/// The dot alone.
pub fn radio_dot(checked: bool, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    div()
        .flex_none()
        .size(px(16.))
        .rounded_full()
        .border(px(1.5))
        .border_color(if checked {
            t.accent
        } else {
            t.fg_muted.opacity(0.7)
        })
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |d| {
            d.child(div().size(px(6.4)).rounded_full().bg(t.accent))
        })
}

#[derive(IntoElement)]
pub struct Radio {
    id: ElementId,
    value: SharedString,
    options: Vec<RadioOption>,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>>,
}

impl Radio {
    pub fn new(
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        options: Vec<RadioOption>,
    ) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            options,
            disabled: false,
            on_change: None,
        }
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn on_change(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Radio {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let focus = t.focus;
        let count = self.options.len();
        v_flex()
            .gap(px(8.))
            .children(self.options.into_iter().enumerate().map(|(i, o)| {
                let checked = o.value == self.value;
                let enabled = !self.disabled && !o.disabled;
                let f = self.on_change.clone();
                let v = o.value.clone();
                hrow()
                    .id(super::sub(&self.id, i))
                    // (lane infra) a radio button to screen readers, checked or not
                    .role(gpui::Role::RadioButton)
                    .aria_toggled(if checked {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .aria_label(o.label.clone())
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .items_start()
                    .gap(px(10.))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .tab_index(0)
                            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                            .focus_visible(move |s| s.shadow(focus_ring(focus)))
                    })
                    .when(!enabled, |d| {
                        d.opacity(t.disabled_opacity).cursor_not_allowed()
                    })
                    .child(div().pt(px(2.)).child(radio_dot(checked, cx)))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(t.fg_primary)
                                    .child(o.label),
                            )
                            .when_some(o.description, |d, s| {
                                d.child(
                                    div()
                                        .text_size(px(13.))
                                        .line_height(px(18.))
                                        .text_color(t.fg_muted)
                                        .child(crate::dir_text::says(s)),
                                )
                            }),
                    )
                    .when_some(f.filter(|_| enabled && !checked), move |d, f| {
                        d.on_click(move |_, w, cx| f(v.clone(), w, cx))
                    })
            }))
    }
}

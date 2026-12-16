//! `components/design/Toggle.tsx` (a 38×24 target around the 38×22 switch
//! track of `Checkbox`) and `Switch.tsx` `OverrideSwitch`: three 32×28
//! segments (check / minus / x, 16px) in a group (padding 2, gap 2,
//! radius 8, `--z-bg-input`, 1px `--z-border-strong`). Allow: success at
//! 18% with the success icon; neutral: `--z-nav-selected`; deny:
//! `--z-danger-muted` with the danger icon.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use zrzur_i18n::t;

use super::{checkbox::eased_track, hrow, icon::icon, surface::focus_ring, tokens, tooltip::tooltip};

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    /// (lane infra) what a screen reader says (the row's label)
    a11y_label: Option<SharedString>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            disabled: false,
            on_change: None,
            a11y_label: None,
        }
    }
    /// (lane infra) The name a screen reader says (the setting's label).
    pub fn aria_label(mut self, l: impl Into<SharedString>) -> Self {
        self.a11y_label = Some(l.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tk = tokens(cx);
        let on = self.on;
        let focus = tk.focus;
        let enabled = !self.disabled;
        let track_id = super::sub(&self.id, "track");
        // Target: 38x24, radius 11 (Toggle.tsx); the knob eases 180 ms (item 19)
        div()
            .id(self.id)
            // (lane infra) a switch to screen readers, on or off
            .role(gpui::Role::Switch)
            .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
            .when_some(self.a11y_label.clone(), |d, l| d.aria_label(l))
            .flex_none()
            .w(px(38.))
            .h(px(24.))
            .flex()
            .items_center()
            .rounded(px(11.))
            .child(eased_track(track_id, on))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .tab_index(0).on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default()).focus_visible(move |s| s.shadow(focus_ring(focus)))
            })
            .when(!enabled, |d| {
                d.opacity(tk.disabled_opacity).cursor_not_allowed()
            })
            .when_some(self.on_change.filter(|_| enabled), |d, f| {
                d.on_click(move |_, w, cx| f(!on, w, cx))
            })
    }
}

/// A permission override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverrideState {
    Allow,
    Neutral,
    Deny,
}

#[derive(IntoElement)]
pub struct OverrideSwitch {
    id: ElementId,
    value: OverrideState,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(OverrideState, &mut Window, &mut App)>>,
}

impl OverrideSwitch {
    pub fn new(id: impl Into<ElementId>, value: OverrideState) -> Self {
        Self {
            id: id.into(),
            value,
            disabled: false,
            on_change: None,
        }
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn on_change(mut self, f: impl Fn(OverrideState, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for OverrideSwitch {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tk = tokens(cx);
        let enabled = !self.disabled;
        let seg = |state: OverrideState, name: &'static str, label: SharedString| {
            let selected = self.value == state;
            let (bg, fg) = match (state, selected) {
                (OverrideState::Allow, true) => {
                    (tk.status_success.opacity(0.18), tk.status_success)
                }
                (OverrideState::Neutral, true) => (tk.nav_selected, tk.fg_primary),
                (OverrideState::Deny, true) => (tk.danger_muted, tk.danger),
                _ => (gpui::transparent_black(), tk.fg_muted),
            };
            let hover = tk.nav_hover;
            let f = self.on_change.clone();
            div()
                .id((self.id.clone(), name))
                .w(px(32.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(bg)
                .child(icon(name, 16., fg))
                .tooltip(tooltip(label))
                .when(enabled && !selected, move |d| {
                    d.cursor_pointer().hover(move |s| s.bg(hover))
                })
                .when_some(f.filter(|_| enabled), move |d, f| {
                    d.on_click(move |_, w, cx| f(state, w, cx))
                })
        };
        hrow()
            .flex_none()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(tk.bg_input)
            .border_1()
            .border_color(tk.border_strong)
            .when(!enabled, |d| d.opacity(tk.disabled_opacity))
            .child(seg(
                OverrideState::Allow,
                "check",
                t("Allow").into_owned().into(),
            ))
            .child(seg(
                OverrideState::Neutral,
                "minus",
                t("Default").into_owned().into(),
            ))
            .child(seg(OverrideState::Deny, "x", t("Deny").into_owned().into()))
    }
}

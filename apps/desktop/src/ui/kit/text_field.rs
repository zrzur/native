//! `components/design/TextField.tsx`: a label row (13/20 semibold
//! `--z-fg-secondary`, primary while the field has focus; something small at
//! its far end; the counter 12px muted, `--z-status-warning` from 90% of
//! the limit), the control (at least 44 high, 0/14 padding, gap 10, radius
//! `--z-shape-field`, `--z-field-bg`, 1px `--z-field-border`, the hover
//! border on hover, the accent border and a 1px accent ring on focus,
//! `--z-danger` when invalid, 50% when disabled), the text 15/20 with 11px
//! above and below, prefix/suffix 14px muted, the show/hide password
//! button (28×28, radius 8, eye 18), then a helper (12/16 muted) or the
//! error (12/16 medium `--z-danger` with a 14px warning icon). A textarea
//! is at least 72 high.

use gpui::{
    AnyElement, App, ElementId, Entity, Focusable, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputState},
    v_flex,
};
use zrzur_i18n::t;

use super::{hrow, icon::icon, surface::ring_1, tokens, tooltip::tooltip};

#[derive(IntoElement)]
pub struct TextField {
    id: ElementId,
    state: Entity<InputState>,
    label: Option<SharedString>,
    label_aside: Option<AnyElement>,
    counter: Option<usize>,
    helper: Option<SharedString>,
    error: Option<SharedString>,
    invalid: bool,
    disabled: bool,
    toggle_password: bool,
    prefix: Option<SharedString>,
    suffix: Option<SharedString>,
    start_icon: Option<&'static str>,
    multiline: bool,
}

impl TextField {
    /// A field over an `InputState` the view owns (create it once with
    /// `cx.new(|cx| InputState::new(window, cx))`).
    pub fn new(id: impl Into<ElementId>, state: &Entity<InputState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            label: None,
            label_aside: None,
            counter: None,
            helper: None,
            error: None,
            invalid: false,
            disabled: false,
            toggle_password: false,
            prefix: None,
            suffix: None,
            start_icon: None,
            multiline: false,
        }
    }
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// `labelAside`: something small at the far end of the label row.
    pub fn label_aside(mut self, e: impl IntoElement) -> Self {
        self.label_aside = Some(e.into_any_element());
        self
    }
    /// `maxlength` + `counter`
    pub fn counter(mut self, max: usize) -> Self {
        self.counter = Some(max);
        self
    }
    pub fn helper(mut self, h: impl Into<SharedString>) -> Self {
        self.helper = Some(h.into());
        self
    }
    /// `error`: the message under the field; marks it invalid.
    pub fn error(mut self, e: Option<impl Into<SharedString>>) -> Self {
        self.error = e.map(Into::into);
        self
    }
    /// Invalid without a message.
    pub fn invalid(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// `toggle-password`: the show/hide button (create the state with
    /// `InputState::new(window, cx).masked(true)`).
    pub fn password(mut self) -> Self {
        self.toggle_password = true;
        self
    }
    pub fn prefix(mut self, p: impl Into<SharedString>) -> Self {
        self.prefix = Some(p.into());
        self
    }
    pub fn suffix(mut self, s: impl Into<SharedString>) -> Self {
        self.suffix = Some(s.into());
        self
    }
    /// A leading icon (it takes the accent text colour on focus).
    pub fn start_icon(mut self, name: &'static str) -> Self {
        self.start_icon = Some(name);
        self
    }
    /// A textarea (`rows` > 1 / `autosize`).
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tk = tokens(cx);
        let (len, focused) = {
            let st = self.state.read(cx);
            (st.value().chars().count(), st.focus_handle(cx).is_focused(window))
        };
        let invalid = self.invalid || self.error.is_some();
        // the eye: shown / hidden, kept between frames
        let shown = window.use_keyed_state((self.id.clone(), "shown"), cx, |_, _| false);
        let is_shown = *shown.read(cx);
        let border = if invalid {
            tk.danger
        } else if focused {
            tk.accent
        } else {
            tk.field_border
        };
        let ring = if focused {
            if invalid {
                ring_1(tk.danger)
            } else {
                tk.field_focus_shadow()
            }
        } else {
            vec![]
        };
        let head = (self.label.is_some() || self.counter.is_some() || self.label_aside.is_some())
            .then(|| {
                hrow()
                    .w_full()
                    .items_end()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if focused {
                                tk.fg_primary
                            } else {
                                tk.fg_secondary
                            })
                            .child(self.label.clone().unwrap_or_default()),
                    )
                    .children(self.label_aside)
                    .when_some(self.counter, |d, max| {
                        d.child(
                            super::tabular(div())
                                .text_size(px(12.))
                                .text_color(if len * 10 >= max * 9 {
                                    tk.status_warning
                                } else {
                                    tk.fg_muted
                                })
                                .child(format!("{len}/{max}")),
                        )
                    })
            });
        let hover_border = tk.field_border_hover;
        let input = Input::new(&self.state)
            .appearance(false)
            .disabled(self.disabled)
            // (lane infra) the field's label names the text box for screen
            // readers (else gpui-component falls back to the placeholder)
            .when_some(self.label.clone(), |d, l| d.aria_label(l))
            .w_full();
        let eye_label: SharedString = if is_shown {
            t("Hide password")
        } else {
            t("Show password")
        }
        .into_owned()
        .into();
        let eye = self.toggle_password.then(|| {
            let shown = shown.clone();
            let input = self.state.clone();
            let (fg, hov) = (tk.fg_muted, tk.fg_primary);
            let g: SharedString = format!("kit-eye-{:?}", self.id).into();
            let name = if is_shown { "eye-slash" } else { "eye" };
            div()
                .id((self.id.clone(), "eye"))
                .group(g.clone())
                .flex_none()
                .size(px(28.))
                .mr(px(-6.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .group_hover(g.clone(), |s| s.hidden())
                        .child(icon(name, 18., fg)),
                )
                .child(
                    div()
                        .hidden()
                        .group_hover(g, |s| s.flex())
                        .child(icon(name, 18., hov)),
                )
                .tooltip(tooltip(eye_label))
                .on_click(move |_, window, cx| {
                    let now = !*shown.read(cx);
                    shown.update(cx, |v, cx| {
                        *v = now;
                        cx.notify();
                    });
                    input.update(cx, |s, cx| s.set_masked(!now, window, cx));
                })
        });
        let affix = |s: SharedString| {
            div()
                .flex_none()
                .text_size(px(14.))
                .text_color(tk.fg_muted)
                .child(s)
        };
        let lead_color = if focused {
            tk.accent_text
        } else {
            tk.icon_muted
        };
        v_flex()
            .w_full()
            .gap(px(8.))
            .when_some(head, |d, h| d.child(h))
            .child(
                hrow()
                    .id(self.id.clone())
                    .w_full()
                    .gap(px(10.))
                    .min_h(px(if self.multiline { 72. } else { 44. }))
                    .px(px(14.))
                    .when(self.multiline, |d| d.items_start().py(px(11.)))
                    .when(!self.multiline, |d| d.items_center())
                    .rounded(px(tk.shape_field()))
                    .bg(tk.field_bg)
                    .border_1()
                    .border_color(border)
                    .shadow(ring)
                    .when(!focused && !invalid, move |d| {
                        d.hover(move |s| s.border_color(hover_border))
                    })
                    .when(self.disabled, |d| d.opacity(tk.disabled_opacity))
                    .text_size(px(15.))
                    .line_height(px(20.))
                    .text_color(tk.fg_primary)
                    .when_some(self.start_icon, |d, n| d.child(icon(n, 18., lead_color)))
                    .when_some(self.prefix, |d, p| d.child(affix(p)))
                    .child(div().flex_1().min_w_0().child(input))
                    .children(eye)
                    .when_some(self.suffix, |d, s| d.child(affix(s))),
            )
            .map(|d| match (self.error, self.helper) {
                (Some(e), _) => d.child(
                    hrow()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tk.danger)
                        .child(icon("warning-circle", 14., tk.danger))
                        .child(crate::ui::dir_text::says(e)),
                ),
                (None, Some(h)) => d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(tk.fg_muted)
                        // (lane rtlfix) an Arabic hint keeps its full stop at its end
                        .child(crate::ui::dir_text::says(h)),
                ),
                _ => d,
            })
    }
}

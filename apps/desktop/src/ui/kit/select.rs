//! `components/design/FloatingSelect.tsx`: an optional label (12px
//! semibold `--z-fg-secondary`, 6 above the trigger), the trigger (at
//! least 36 high, padding 7 12 / 7 10 at the end, radius
//! `--z-shape-field`, the field colours, 14px, gap 8, a caret at the end;
//! hover `--z-field-border-hover`; open: the accent border and the focus
//! shadow; disabled 50%) and the floating list under it (a column, gap 2,
//! at most 340 high and scrolling, padding 6, radius `--z-shape-menu`, the
//! floating sheet). It closes on a click outside or on a choice.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, prelude::FluentBuilder,
    px,
};
use gpui_component::v_flex;

use super::{hrow, icon::icon, start, surface::popover, tokens, weight};

#[derive(Clone)]
pub struct SelectOption {
    pub value: SharedString,
    pub label: SharedString,
    pub icon: Option<&'static str>,
    pub disabled: bool,
}

impl SelectOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: None,
            disabled: false,
        }
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
}

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    value: Option<SharedString>,
    options: Vec<SelectOption>,
    label: Option<SharedString>,
    placeholder: Option<SharedString>,
    disabled: bool,
    full_width: bool,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>>,
}

impl Select {
    pub fn new(
        id: impl Into<ElementId>,
        value: Option<impl Into<SharedString>>,
        options: Vec<SelectOption>,
    ) -> Self {
        Self {
            id: id.into(),
            value: value.map(Into::into),
            options,
            label: None,
            placeholder: None,
            disabled: false,
            full_width: true,
            on_change: None,
        }
    }
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    pub fn placeholder(mut self, p: impl Into<SharedString>) -> Self {
        self.placeholder = Some(p.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Only as wide as its text (the default fills the row).
    pub fn compact(mut self) -> Self {
        self.full_width = false;
        self
    }
    pub fn on_change(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let open = window.use_keyed_state((self.id.clone(), "open"), cx, |_, _| false);
        let is_open = *open.read(cx) && !self.disabled;
        let current = self
            .options
            .iter()
            .find(|o| Some(&o.value) == self.value.as_ref())
            .cloned();
        let text = current
            .as_ref()
            .map(|o| o.label.clone())
            .or(self.placeholder.clone())
            .unwrap_or_default();
        let text_color = if current.is_some() {
            t.fg_primary
        } else {
            t.fg_muted
        };
        let hover_border = t.field_border_hover;
        let enabled = !self.disabled;
        let rtl = super::rtl();
        let toggle = open.clone();
        let trigger = hrow()
            .id(self.id.clone())
            .when(self.full_width, |d| d.w_full())
            .min_h(px(36.))
            .py(px(7.))
            .px(px(12.))
            .map(|d| if rtl { d.pl(px(10.)) } else { d.pr(px(10.)) })
            .gap(px(8.))
            .items_center()
            .rounded(px(t.shape_field()))
            .bg(t.field_bg)
            .border_1()
            .border_color(if is_open { t.accent } else { t.field_border })
            .when(is_open, |d| d.shadow(t.field_focus_shadow()))
            .when(!is_open && enabled, move |d| {
                d.hover(move |s| s.border_color(hover_border))
            })
            .text_size(px(14.))
            .text_color(text_color)
            .when(enabled, |d| d.cursor_pointer())
            .when(!enabled, |d| d.opacity(t.disabled_opacity))
            .when_some(current.as_ref().and_then(|o| o.icon), |d, n| {
                d.child(icon(n, 18., t.icon_neutral))
            })
            .child(start(div().flex_1().min_w_0().truncate()).child(text))
            .child(icon("caret-down", 16., t.fg_muted))
            .when(enabled, move |d| {
                d.on_click(move |_, _, cx| {
                    toggle.update(cx, |v, cx| {
                        *v = !*v;
                        cx.notify();
                    })
                })
            });
        // FloatingSelect.tsx: <MotionPresence area="popouts"> (in, and out
        // with the last options)
        let shown = super::presence::presence(
            (self.id.clone(), "menu-motion"),
            is_open.then_some(()),
            super::motion::MotionArea::Popouts,
            true,
            window,
            cx,
        );
        let menu = shown.map(|(_, frame)| {
            let close = open.clone();
            let selected = self.value.clone();
            let hover = t.float_hover;
            let items = self.options.into_iter().enumerate().map(|(i, o)| {
                let on = Some(&o.value) == selected.as_ref();
                let f = self.on_change.clone();
                let close = open.clone();
                let v = o.value.clone();
                let ok = !o.disabled;
                hrow()
                    .id(super::sub(&self.id, i))
                    .w_full()
                    .min_h(px(36.))
                    .py(px(8.))
                    .px(px(10.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(t.shape_row()))
                    .text_size(px(14.))
                    .text_color(t.fg_primary)
                    .when(on, |d| d.bg(t.float_hover).font_weight(weight(600)))
                    .when(ok, move |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
                    .when(!ok, |d| d.opacity(t.disabled_opacity))
                    .when_some(o.icon, |d, n| d.child(icon(n, 18., t.float_icon)))
                    .child(start(div().flex_1().min_w_0().truncate()).child(o.label))
                    .when(on, |d| d.child(icon("check", 16., t.accent)))
                    .when(ok, move |d| {
                        d.on_click(move |_, w, cx| {
                            close.update(cx, |v, cx| {
                                *v = false;
                                cx.notify();
                            });
                            if let Some(f) = &f {
                                f(v.clone(), w, cx);
                            }
                        })
                    })
            });
            deferred(
                anchored().snap_to_window_with_margin(px(8.)).child(
                    frame.apply(popover(cx))
                        .id((self.id.clone(), "menu"))
                        .mt(px(4.))
                        .min_w(px(180.))
                        .max_h(px(340.))
                        .overflow_y_scroll()
                        .p(px(6.))
                        .gap(px(2.))
                        .occlude()
                        .on_mouse_down_out(move |_, _, cx| {
                            close.update(cx, |v, cx| {
                                *v = false;
                                cx.notify();
                            })
                        })
                        .children(items),
                ),
            )
            .with_priority(1)
        });
        v_flex()
            .when(self.full_width, |d| d.w_full())
            .gap(px(6.))
            .when_some(self.label, |d, l| {
                d.child(
                    start(div())
                        .text_size(px(12.))
                        .font_weight(weight(600))
                        .text_color(t.fg_secondary)
                        .child(l),
                )
            })
            .child(trigger)
            .children(menu)
    }
}

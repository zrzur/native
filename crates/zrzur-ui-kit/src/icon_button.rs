//! `components/design/IconButton.tsx` (`iconButton2` cva): a square
//! (aspect 1:1) button around one icon. Variants standard (default: the
//! muted icon, the hover icon colour on hover, `--z-icon-active` when
//! pressed in), filled, tonal, outlined (with the press feedback),
//! `_header` (white) and toolbar (32 high, radius 8). Sizes xs 32 · sm 40
//! (default) · md 56 · lg 96 · xl 136; shape round (default) or square
//! (radius by size). Disabled: standard turns `--z-fg-disabled`, the others
//! 50%.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{icon::icon, ripple::ripple, tokens, tooltip::tooltip};
use crate::theme::Paint;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconButtonVariant {
    #[default]
    Standard,
    Filled,
    Tonal,
    Outlined,
    /// `_header`: white on a header picture
    Header,
    Toolbar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconButtonSize {
    Xs,
    #[default]
    Sm,
    Md,
    Lg,
    Xl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconButtonShape {
    #[default]
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconButtonWidth {
    Narrow,
    #[default]
    Default,
    Wide,
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: &'static str,
    icon_size: Option<f32>,
    variant: IconButtonVariant,
    size: IconButtonSize,
    shape: IconButtonShape,
    width: IconButtonWidth,
    pressed: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    /// (lane infra) what a screen reader says (else the tooltip)
    a11y_label: Option<SharedString>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: &'static str) -> Self {
        Self {
            id: id.into(),
            icon,
            icon_size: None,
            variant: IconButtonVariant::Standard,
            size: IconButtonSize::Sm,
            // (lane buttons) no icon in a circle (Maher): square by default
            shape: IconButtonShape::Square,
            width: IconButtonWidth::Default,
            pressed: false,
            disabled: false,
            tooltip: None,
            on_click: None,
            a11y_label: None,
        }
    }
    pub fn variant(mut self, v: IconButtonVariant) -> Self {
        self.variant = v;
        self
    }
    pub fn size(mut self, s: IconButtonSize) -> Self {
        self.size = s;
        self
    }
    pub fn shape(mut self, s: IconButtonShape) -> Self {
        self.shape = s;
        self
    }
    pub fn width(mut self, w: IconButtonWidth) -> Self {
        self.width = w;
        self
    }
    /// The icon's size (20 by default, `--z-icon-size`).
    pub fn icon_size(mut self, s: f32) -> Self {
        self.icon_size = Some(s);
        self
    }
    /// `aria-pressed`
    pub fn pressed(mut self, on: bool) -> Self {
        self.pressed = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn tooltip(mut self, t: impl Into<SharedString>) -> Self {
        self.tooltip = Some(t.into());
        self
    }
    /// (lane infra) The name a screen reader says; the tooltip when not set.
    pub fn aria_label(mut self, l: impl Into<SharedString>) -> Self {
        self.a11y_label = Some(l.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let clear = gpui::transparent_black();
        let side = match (self.variant, self.size) {
            (IconButtonVariant::Toolbar, _) => 32.,
            (_, IconButtonSize::Xs) => 32.,
            (_, IconButtonSize::Sm) => 40.,
            (_, IconButtonSize::Md) => 56.,
            (_, IconButtonSize::Lg) => 96.,
            (_, IconButtonSize::Xl) => 136.,
        };
        let radius = match (self.variant, self.shape, self.size) {
            (IconButtonVariant::Toolbar, ..) => 8.,
            (_, IconButtonShape::Round, _) => side / 2.,
            (_, IconButtonShape::Square, IconButtonSize::Xs | IconButtonSize::Sm) => {
                t.shape_button()
            }
            (_, IconButtonShape::Square, IconButtonSize::Md) => t.shape_card(),
            (_, IconButtonShape::Square, _) => t.shape_dialog(),
        };
        let icon_size = self.icon_size.unwrap_or(t.icon_size);
        // (fill, hover fill, pressed fill, border, icon, hover icon)
        let (bg, hover, active, border, fg, hover_fg): (Paint, Paint, Paint, Hsla, Hsla, Hsla) =
            match self.variant {
                IconButtonVariant::Filled => (
                    Paint::solid(t.accent_fill),
                    Paint::solid(t.accent_hover),
                    Paint::solid(t.accent_pressed),
                    clear,
                    t.on_accent,
                    t.on_accent,
                ),
                IconButtonVariant::Tonal => (
                    t.btn_tonal_bg,
                    t.btn_tonal_hover,
                    Paint::solid(t.btn_tonal_pressed),
                    t.btn_tonal_border,
                    t.fg_primary,
                    t.fg_primary,
                ),
                IconButtonVariant::Outlined => (
                    Paint::solid(clear),
                    Paint::solid(t.nav_hover),
                    Paint::solid(t.nav_selected),
                    t.btn_outline_border,
                    t.fg_secondary,
                    t.fg_primary,
                ),
                IconButtonVariant::Header => (
                    Paint::solid(clear),
                    Paint::solid(clear),
                    Paint::solid(clear),
                    clear,
                    gpui::white(),
                    gpui::white(),
                ),
                IconButtonVariant::Standard | IconButtonVariant::Toolbar => {
                    let rest = if self.pressed {
                        t.icon_active
                    } else {
                        t.icon_muted
                    };
                    let hov = if self.pressed {
                        t.icon_active
                    } else {
                        t.icon_hover
                    };
                    (
                        Paint::solid(clear),
                        Paint::solid(clear),
                        Paint::solid(clear),
                        clear,
                        rest,
                        hov,
                    )
                }
            };
        let quiet = matches!(
            self.variant,
            IconButtonVariant::Standard | IconButtonVariant::Toolbar
        );
        let fg = if self.disabled && quiet {
            t.fg_disabled
        } else {
            fg
        };
        let enabled = !self.disabled;
        let shaped = matches!(
            self.variant,
            IconButtonVariant::Filled | IconButtonVariant::Tonal | IconButtonVariant::Outlined
        );
        let group: SharedString = format!("kit-ib-{:?}", self.id).into();
        let focus = t.focus;
        // (lane buttons) the same top light and fill glow as the kit Button
        let lift = match self.variant {
            IconButtonVariant::Filled => super::button::lift(super::ButtonVariant::Filled, None, &t),
            IconButtonVariant::Tonal => super::button::lift(super::ButtonVariant::Tonal, None, &t),
            _ => vec![],
        };
        let lift_focus = super::button::lift_focused(&lift, focus);
        let name = self.icon;
        let on_click = self.on_click.clone();
        let tip = self.tooltip.clone();
        // IconButton.tsx: `transition: var(--transitions-fast) all`
        // (120ms cubic-bezier(0.2, 0, 0, 1)) on the fill
        let (ht, sensor) = if enabled {
            let (ht, sensor) = super::presence::hover(
                (self.id.clone(), "ib-hover"),
                super::motion::FAST_MS as u32,
                super::presence::Curve::Standard,
                window,
                cx,
            );
            (ht, Some(sensor))
        } else {
            (0., None)
        };
        let bg = super::presence::lerp_paint(bg, hover, ht);
        let a11y_label = self.a11y_label.clone().or_else(|| tip.clone());
        div()
            .id(self.id)
            // (lane infra) a button to screen readers, named by its tooltip
            .role(gpui::Role::Button)
            .when_some(a11y_label, |d, l| d.aria_label(l))
            .when(self.pressed, |d| d.aria_toggled(gpui::Toggled::True))
            .group(group.clone())
            .relative()
            .flex_none()
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .overflow_hidden()
            .when(border != clear, |d| d.border_1().border_color(border))
            .bg(bg)
            .when(!lift.is_empty() && enabled, |d| d.shadow(lift))
            .when(self.disabled && !quiet, |d| d.opacity(t.disabled_opacity))
            .when(self.disabled, |d| d.cursor_not_allowed())
            .when(enabled, |d| {
                d.cursor_pointer()
                    .active(move |s| s.bg(active))
                    .tab_index(0).on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default()).focus_visible(move |s| s.shadow(lift_focus))
            })
            .when(shaped && enabled, |d| {
                // .z-control-feedback: 4% of the colour, eased in 120 ms
                d.child(ripple(group.clone(), fg, false).group_hover(group.clone(), move |s| s.opacity(0.04 * ht)))
            })
            // (lane fixJ) a vector icon that gives in on a press; its hover
            // colour eases in with the fill
            .child(match super::icon::drawing(name).filter(|_| enabled) {
                Some(drawing) => {
                    let flip = super::icon::mirrored(name);
                    super::alive::layer(group.clone(), super::alive::Feel::press(), move |pose| {
                        let color = super::presence::lerp_color(fg, hover_fg, ht);
                        super::alive::vector(drawing, icon_size, color, 1.5, flip)
                            .with_transformation(pose.transformation())
                            .into_any_element()
                    })
                    .into_any_element()
                }
                None => icon(name, icon_size, fg),
            })
            .when(enabled, |d| d.child(super::alive::sensor(group.clone())))
            .when_some(on_click.filter(|_| enabled), |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
            .when_some(tip, |d, text| d.tooltip(tooltip(text)))
            .children(sensor)
    }
}

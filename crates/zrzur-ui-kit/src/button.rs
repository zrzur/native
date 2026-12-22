//! `components/design/Button.tsx` (the `button` cva): 15/20 semibold,
//! radius `--z-shape-button` (10), 1px border, gap 8, centred, never wraps.
//! Variants filled / tonal / outlined / text / elevated / _error / success
//! (and the deprecated names, rendered the same), each with rest, hover,
//! pressed and disabled (50%, no hover). Sizes xs 28 · sm 32 (default) ·
//! md 36 · lg 40 · xl 44 · icon 32×32. Connected groups share 4px inner
//! corners; `group` + `groupActive` pick filled / tonal. Focus-visible: a
//! 2px `--z-focus` ring. `bg` overrides the fill.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};

use super::{hrow, icon::icon, progress::spinner, tokens};
use crate::theme::Paint;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// the one primary action of a group (also the deprecated `primary`)
    #[default]
    Filled,
    /// secondary (also `secondary`)
    Tonal,
    Outlined,
    /// quiet (also `plain`)
    Text,
    Elevated,
    /// destructive, can't be undone (also `error`)
    Error,
    /// positive confirmation
    Success,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonSize {
    Xs,
    #[default]
    Sm,
    Md,
    Lg,
    Xl,
    /// 32×32, no padding
    Icon,
    /// deprecated `normal`: 36 high, at least 96 wide
    Normal,
    /// deprecated `fab`: 40×40
    Fab,
    /// deprecated `inline`: 2/8 padding, 13px
    Inline,
}

/// Button groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonGroup {
    Standard,
    ConnectedStart,
    Connected,
    ConnectedEnd,
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<(&'static str, f32)>,
    trailing_icon: Option<(&'static str, f32)>,
    children: Vec<AnyElement>,
    variant: ButtonVariant,
    size: ButtonSize,
    group: Option<ButtonGroup>,
    group_active: bool,
    disabled: bool,
    loading: bool,
    bg: Option<Hsla>,
    full_width: bool,
    selected: bool,
    on_click: Option<OnClick>,
    /// (lane infra) what a screen reader says when there is no label
    a11y_label: Option<SharedString>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            trailing_icon: None,
            children: vec![],
            variant: ButtonVariant::Filled,
            size: ButtonSize::Sm,
            group: None,
            group_active: false,
            disabled: false,
            loading: false,
            bg: None,
            full_width: false,
            selected: false,
            on_click: None,
            a11y_label: None,
        }
    }
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// (lane infra) The name a screen reader says (an icon-only button);
    /// the label is used when this is not set.
    pub fn aria_label(mut self, l: impl Into<SharedString>) -> Self {
        self.a11y_label = Some(l.into());
        self
    }
    /// An icon before the label (16px by default).
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some((name, 16.));
        self
    }
    pub fn icon_sized(mut self, name: &'static str, size: f32) -> Self {
        self.icon = Some((name, size));
        self
    }
    /// An icon after the label.
    pub fn trailing_icon(mut self, name: &'static str) -> Self {
        self.trailing_icon = Some((name, 16.));
        self
    }
    pub fn child(mut self, e: impl IntoElement) -> Self {
        self.children.push(e.into_any_element());
        self
    }
    pub fn variant(mut self, v: ButtonVariant) -> Self {
        self.variant = v;
        self
    }
    pub fn size(mut self, s: ButtonSize) -> Self {
        self.size = s;
        self
    }
    pub fn group(mut self, g: ButtonGroup, active: bool) -> Self {
        self.group = Some(g);
        self.group_active = active;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// A spinner in place of the content while an action runs (clicks off).
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = on;
        self
    }
    /// `bg`: a fill of its own (`style="background-color"`).
    pub fn bg(mut self, c: Hsla) -> Self {
        self.bg = Some(c);
        self
    }
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
    /// `aria-selected` (draws as pressed)
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

/// The colours of a variant: (fill, hover fill, pressed fill, border,
/// hover border, text, hover text).
pub struct Look {
    pub bg: Paint,
    pub hover: Paint,
    pub pressed: Paint,
    pub border: Hsla,
    pub hover_border: Hsla,
    pub fg: Hsla,
    pub hover_fg: Hsla,
}

/// (lane people) An icon drawn on an accent fill (filled buttons, the
/// friends page's "Add friend"): bold lines in the on-accent colour so it
/// reads as clearly as the label beside it.
pub fn on_fill_icon(name: &str, size: f32, color: Hsla) -> AnyElement {
    super::icon::styled_icon(name, size, color, super::icon::IconStyle::Filled, color).into_any_element()
}

/// (lane kit, review item 4) The Filled button's look and behaviour for a
/// hand-made box that keeps its own web size and corners: the theme's
/// accent fill, hover and press, the on-accent words, and the keyboard
/// focus ring (Tab, then Enter or Space). The box needs an id.
pub fn filled_look(e: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    use gpui::{InteractiveElement as _, StatefulInteractiveElement as _, Styled as _};
    let t = crate::tok::current();
    let (fill, hover, pressed, fg, ring) = (t.accent_fill, t.accent_hover, t.accent_pressed, t.on_accent, t.focus);
    let sh = lift(ButtonVariant::Filled, None, &t);
    let sh_focus = lift_focused(&sh, ring);
    e.bg(fill)
        .text_color(fg)
        .shadow(sh)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .tab_index(0)
        .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
        .focus_visible(move |s| s.shadow(sh_focus))
}

/// (trial, Maher) The neutral fills get an edge like the accent button's.
/// `false` switches the whole trial off.
/// Off since 2026-12-22: beside the flat fields and boxes the raised edge
/// looked foreign (Maher).
pub const NEUTRAL_EDGE: bool = false;

/// [`NEUTRAL_EDGE`]; development builds can leave it out for a picture of
/// the buttons as they were (`ZRZUR_NO_EDGE=1`)
pub fn neutral_on() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    NEUTRAL_EDGE && !*OFF.get_or_init(|| cfg!(debug_assertions) && std::env::var_os("ZRZUR_NO_EDGE").is_some())
}

/// (trial, see [`NEUTRAL_EDGE`]) The accent button's edge for a neutral
/// fill: the same 1 px light from above falling softly into the fill, and in
/// place of the coloured glow a shade along the bottom and under it. Weaker than the accent's, and static. All
/// from the theme: on dark the ink is the light and the app's ground the
/// shade, on light the paper is the light and the ink the shade. `tone` is
/// the ink of a tinted fill (muted: `danger`); `None` is `fg_primary`.
pub fn neutral_edge(tone: Option<Hsla>, t: &crate::theme::Tokens) -> Vec<gpui::BoxShadow> {
    if !neutral_on() {
        return vec![];
    }
    let edge = |color: Hsla, y: f32, blur: f32, inset: bool| gpui::BoxShadow {
        color,
        offset: gpui::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset,
    };
    let ink = tone.unwrap_or(t.fg_primary);
    let (light, shade) = if t.dark {
        // a tint is darker than the white ink: a little more of it
        (ink.opacity(if tone.is_some() { 0.26 } else { 0.20 }), t.bg_app.opacity(0.45))
    } else {
        (t.bg_chat.opacity(0.6), ink.opacity(0.08))
    };
    // the light along the top, how it falls into the fill, the shade along
    // the bottom, and the little depth under it
    let fall = light.opacity(if t.dark { 0.45 } else { 0.8 });
    let under = if t.dark { gpui::black().opacity(0.45) } else { t.fg_primary.opacity(0.10) };
    vec![edge(light, 1., 0., true), edge(fall, 6., 10., true), edge(shade, -1., 0., true), edge(under, 3., 8., false)]
}

/// (lane buttons) The web's primary-action touch (Flow.tsx `.z-auth-button`:
/// `inset 0 1px 0 rgb(255 255 255 / .18), 0 8px 24px -12px
/// color-mix(<fill> 80%, transparent)`), worn by every solid fill (Maher:
/// all buttons, in their own colour): a light on the top edge and the fill's
/// glow under it. Surface fills (tonal, elevated) keep only a faint top
/// light (`inset 0 1px 0 rgb(255 255 255 / .05)`, the web's raised
/// surfaces); clear variants nothing. GPUI's blur radius is half the CSS blur.
pub fn lift(variant: ButtonVariant, fill: Option<Hsla>, t: &crate::theme::Tokens) -> Vec<gpui::BoxShadow> {
    let light = |a: f32| gpui::BoxShadow {
        color: gpui::white().opacity(a),
        offset: gpui::point(px(0.), px(1.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    };
    let glow = |c: Hsla| gpui::BoxShadow {
        color: c.opacity(0.8 * c.a),
        offset: gpui::point(px(0.), px(8.)),
        blur_radius: px(12.),
        spread_radius: px(-12.),
        inset: false,
    };
    match (variant, fill) {
        (_, Some(c)) if c.a > 0.5 => vec![light(0.18), glow(c)],
        (ButtonVariant::Filled, _) => vec![light(0.18), glow(t.accent)],
        (ButtonVariant::Error, _) => vec![light(0.18), glow(t.danger_strong)],
        (ButtonVariant::Tonal | ButtonVariant::Elevated, _) if neutral_on() => neutral_edge(None, t),
        // flat: a plain surface and its line, as the fields beside it
        (ButtonVariant::Tonal, _) => vec![],
        (ButtonVariant::Elevated, _) => vec![light(0.05)],
        _ => vec![],
    }
}

/// [`lift`] with the focus ring on top (a focused solid button keeps its glow).
pub fn lift_focused(lift: &[gpui::BoxShadow], focus: Hsla) -> Vec<gpui::BoxShadow> {
    let mut v = super::surface::focus_ring(focus);
    v.extend(lift.iter().filter(|s| s.inset).cloned());
    v
}

pub fn look(variant: ButtonVariant, cx: &App) -> Look {
    look_of(variant, &tokens(cx))
}

/// [`look`] from given tokens (callers without a `cx` pass
/// `crate::tok::current()`).
pub fn look_of(variant: ButtonVariant, t: &crate::theme::Tokens) -> Look {
    let clear = gpui::transparent_black();
    let s = Paint::solid;
    match variant {
        ButtonVariant::Filled => Look {
            bg: s(t.accent_fill),
            hover: s(t.accent_hover),
            pressed: s(t.accent_pressed),
            border: clear,
            hover_border: clear,
            fg: t.on_accent,
            hover_fg: t.on_accent,
        },
        ButtonVariant::Tonal => Look {
            bg: t.btn_tonal_bg,
            hover: t.btn_tonal_hover,
            pressed: s(t.btn_tonal_pressed),
            border: t.btn_tonal_border,
            hover_border: t.btn_tonal_border,
            fg: t.fg_primary,
            hover_fg: t.fg_primary,
        },
        ButtonVariant::Outlined => Look {
            bg: s(clear),
            hover: s(t.nav_hover),
            pressed: s(t.nav_selected),
            border: t.btn_outline_border,
            hover_border: t.fg_primary.opacity(0.26),
            fg: t.fg_primary,
            hover_fg: t.fg_primary,
        },
        ButtonVariant::Text => Look {
            bg: s(clear),
            hover: s(t.nav_hover),
            pressed: s(t.nav_selected),
            border: clear,
            hover_border: clear,
            fg: t.fg_secondary,
            hover_fg: t.fg_primary,
        },
        ButtonVariant::Elevated => Look {
            bg: s(t.bg_raised),
            hover: s(t.slate1),
            pressed: s(t.slate2),
            border: t.btn_surface_border,
            hover_border: t.btn_surface_border,
            fg: t.fg_primary,
            hover_fg: t.fg_primary,
        },
        ButtonVariant::Error => Look {
            bg: s(t.danger_strong),
            hover: s(t.danger_hover),
            pressed: s(crate::theme::tokens::mix(
                t.danger_hover,
                gpui::black(),
                0.85,
            )),
            border: clear,
            hover_border: clear,
            fg: t.on_danger,
            hover_fg: t.on_danger,
        },
        ButtonVariant::Success => Look {
            bg: s(t.live.opacity(0.16)),
            hover: s(t.live.opacity(0.24)),
            pressed: s(t.live.opacity(0.30)),
            border: t.live.opacity(0.38),
            hover_border: t.live.opacity(0.38),
            fg: t.live,
            hover_fg: t.live,
        },
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let variant = match self.group {
            Some(_) => {
                if self.group_active {
                    ButtonVariant::Filled
                } else {
                    ButtonVariant::Tonal
                }
            }
            None => self.variant,
        };
        let lk = look(variant, cx);
        let lift_sh = lift(variant, self.bg, &t);
        let lift_focus = lift_focused(&lift_sh, t.focus);
        let (height, pad, min_w, width, font): (Option<f32>, f32, Option<f32>, Option<f32>, f32) =
            match self.size {
                ButtonSize::Xs => (Some(28.), 10., None, None, 13.),
                ButtonSize::Sm => (Some(32.), 12., None, None, 15.),
                ButtonSize::Md => (Some(36.), 16., None, None, 15.),
                ButtonSize::Lg => (Some(40.), 18., None, None, 15.),
                ButtonSize::Xl => (Some(44.), 22., None, None, 15.),
                ButtonSize::Icon => (Some(32.), 0., None, Some(32.), 15.),
                ButtonSize::Normal => (Some(36.), 16., Some(96.), None, 15.),
                ButtonSize::Fab => (Some(40.), 0., None, Some(40.), 15.),
                ButtonSize::Inline => (None, 8., None, None, 13.),
            };
        let r = t.shape_button();
        let xs = 4.;
        let rtl = super::rtl();
        // logical corners: start = left in LTR, right in RTL
        let (tl, tr, br, bl) = match self.group {
            Some(ButtonGroup::ConnectedStart) => {
                if rtl {
                    (xs, r, r, xs)
                } else {
                    (r, xs, xs, r)
                }
            }
            Some(ButtonGroup::ConnectedEnd) => {
                if rtl {
                    (r, xs, xs, r)
                } else {
                    (xs, r, r, xs)
                }
            }
            Some(ButtonGroup::Connected) => (xs, xs, xs, xs),
            _ => (r, r, r, r),
        };
        let enabled = !self.disabled && !self.loading;
        let bg =
            self.bg
                .map(Paint::solid)
                .unwrap_or(if self.selected { lk.pressed } else { lk.bg });
        let (hover, pressed, hover_border, hover_fg) =
            (lk.hover, lk.pressed, lk.hover_border, lk.hover_fg);
        let fg = lk.fg;
        let icon_size = |(n, s): (&'static str, f32)| (n, s);
        // icons follow the text colour, also on hover (two drawings swapped)
        let group: SharedString = format!("kit-btn-{:?}", self.id).into();
        // (lane people) on a filled (accent) button a thin line drowns in
        // the colour: its icons get the bold line, like the label's weight
        let on_fill = variant == ButtonVariant::Filled;
        let icon = |name: &'static str, size: f32, color: Hsla| -> AnyElement {
            if on_fill { on_fill_icon(name, size, color) } else { icon(name, size, color) }
        };
        let icon_el = |(name, size): (&'static str, f32)| {
            let g = group.clone();
            if fg == hover_fg || !enabled {
                icon(name, size, fg)
            } else {
                div()
                    .flex_none()
                    .child(
                        div()
                            .group_hover(g.clone(), |s| s.hidden())
                            .child(icon(name, size, fg)),
                    )
                    .child(
                        div()
                            .hidden()
                            .group_hover(g, |s| s.flex())
                            .child(icon(name, size, hover_fg)),
                    )
                    .into_any_element()
            }
        };
        let on_click = self.on_click.clone();
        let spinner_color = fg;
        let content_hidden = self.loading;
        // Button.tsx: `transition: background-color, border-color, color
        // var(--z-motion-fast) var(--z-ease-standard)` (none on reduced motion)
        let (ht, sensor) = if enabled {
            let (ht, sensor) = super::presence::hover(
                (self.id.clone(), "btn-hover"),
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
        let border = super::presence::lerp_color(lk.border, hover_border, ht);
        let fg_now = super::presence::lerp_color(fg, hover_fg, ht);
        let a11y_label = self.a11y_label.clone().or_else(|| self.label.clone());
        let alive_id: SharedString = format!("kit-btn-alive-{:?}", self.id).into();
        hrow()
            .id(self.id.clone())
            // (lane infra) a button to screen readers, named by its label
            .role(gpui::Role::Button)
            .when_some(a11y_label, |d, l| d.aria_label(l))
            .when(self.selected, |d| d.aria_selected(true))
            .group(group.clone())
            .relative()
            .flex_none()
            .when_some(height, |d, h| d.h(px(h)))
            .when(self.size == ButtonSize::Inline, |d| d.py(px(2.)))
            .px(px(pad))
            .when_some(min_w, |d, w| d.min_w(px(w)))
            .when_some(width, |d, w| d.w(px(w)))
            .when(self.full_width, |d| d.w_full())
            .gap(px(8.))
            .items_center()
            .justify_center()
            .rounded_tl(px(tl))
            .rounded_tr(px(tr))
            .rounded_br(px(br))
            .rounded_bl(px(bl))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_size(px(font))
            .line_height(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg_now)
            .whitespace_nowrap()
            // (lane buttons) the top light and the fill's glow
            .when(!lift_sh.is_empty() && !self.disabled, |d| d.shadow(lift_sh))
            .when(self.disabled, |d| {
                d.opacity(t.disabled_opacity).cursor_not_allowed()
            })
            .when(enabled, |d| {
                d.cursor_pointer()
                    .active(move |s| s.bg(pressed))
                    .tab_index(0).on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default()).focus_visible(move |s| s.shadow(lift_focus))
            })
            .when_some(on_click.filter(|_| enabled), |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
            // (lane fixJ) a press sinks the button a pixel; it springs back
            .when(enabled, |d| {
                let pose = super::alive::now(&alive_id, super::alive::Feel::soft(), window, cx);
                d.top(px(pose.press.max(-0.4))).child(super::alive::sensor(alive_id.clone()))
            })
            .when(content_hidden, |d| {
                d.child(spinner(
                    format!("{:?}-spin", self.id),
                    16.,
                    spinner_color,
                    cx,
                ))
            })
            .when(!content_hidden, |d| {
                d.when_some(self.icon.map(icon_size), |d, i| d.child(icon_el(i)))
                    .when_some(self.label, |d, l| d.child(l))
                    .children(self.children)
                    .when_some(self.trailing_icon.map(icon_size), |d, i| {
                        d.child(icon_el(i))
                    })
            })
            .children(sensor)
    }
}

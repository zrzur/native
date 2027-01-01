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
    AnyElement, App, BoxShadow, Div, ElementId, Entity, Focusable, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputState, Textarea, TextareaState},
    v_flex,
};
use zrzur_i18n::t;

use super::{
    hrow,
    icon::icon,
    presence::{Curve, lerp_color, tween},
    tokens,
    tooltip::tooltip,
};

// ------------------------------------------------------------ the field frame
//
// (lane inputs) One look for every text box in the app: [`field_frame`] is
// the box (one rounded rect on the field surface, 1px border, hover, the
// focus ring easing in, invalid and disabled), [`field_input`] the text box
// inside it with GPUI-component's own padding taken off (it added 10px to
// ours, so text sat 25px in), [`focus_glow`] the ring alone for boxes drawn
// elsewhere (selects, search).

/// How long the focus ring takes to come in or go (`ease`).
pub const FIELD_FOCUS_MS: u32 = 150;
/// The inline padding before text, icon or prefix (plus the 1px border).
pub const FIELD_PAD_X: f32 = 13.;

/// What a field frame shows right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldLook {
    pub focused: bool,
    pub invalid: bool,
    pub disabled: bool,
    /// A textarea: at least 72 high, content at the top.
    pub multiline: bool,
    /// The box holds a multi-line editor (`Textarea`), which pads its own
    /// text by 10 / 8: the frame pads that much less.
    pub editor: bool,
    /// The (minimum) height, when not the 44 (72 multiline) of a form field.
    pub height: Option<f32>,
    /// The text size, when not 15.
    pub text_size: Option<f32>,
    /// A leading icon (it takes the accent text colour on focus).
    pub icon: Option<&'static str>,
}

impl FieldLook {
    pub fn focused(focused: bool) -> Self {
        Self {
            focused,
            ..Self::default()
        }
    }
    pub fn invalid(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn multiline(mut self, on: bool) -> Self {
        self.multiline = on;
        self
    }
    pub fn editor(mut self, on: bool) -> Self {
        self.editor = on;
        if on {
            self.multiline = true;
        }
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }
    pub fn text_size(mut self, s: f32) -> Self {
        self.text_size = Some(s);
        self
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
}

/// A field's corner radius for its height: the list rows' curve (16 on 52)
/// scaled down, 14 on the 44 high field, following the theme's radius.
pub fn field_radius(height: f32) -> f32 {
    let theme = crate::tok::current().radius / 10.;
    (height * 0.32 * theme).clamp(6., 16.)
}

/// The focus ring as shadows at `t` (0 rest, 1 focused): a 1px band inside
/// the border (inset, so a clipping parent can never cut it) and a soft
/// glow outside. Together with the border it reads as one 2px ring with
/// the field's own corners.
pub fn focus_glow(colour: Hsla, t: f32) -> Vec<BoxShadow> {
    if t <= 0. {
        return vec![];
    }
    let t = t.min(1.);
    vec![
        BoxShadow {
            color: colour.opacity(colour.a * 0.6 * t),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(2.),
            inset: true,
        },
        BoxShadow {
            color: colour.opacity(colour.a * 0.22 * t),
            offset: point(px(0.), px(0.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

/// 0 → 1 as the field takes the keyboard, back as it leaves
/// ([`FIELD_FOCUS_MS`], `ease`; at once with reduced motion).
pub fn focus_progress(
    id: impl Into<ElementId>,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    tween(
        id,
        if focused { 1. } else { 0. },
        FIELD_FOCUS_MS,
        Curve::Ease,
        window,
        cx,
    )
}

/// The field box (a row: put icons, prefix, [`field_input`], buttons in it).
pub fn field_frame(
    id: impl Into<ElementId>,
    look: FieldLook,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id = id.into();
    let t = focus_progress((id.clone(), "field-focus"), look.focused, window, cx);
    field_frame_at(id, look, t)
}

/// [`field_frame`] with the focus progress given (for callers without a
/// `&mut Window`: pass 0 or 1).
pub fn field_frame_at(id: impl Into<ElementId>, look: FieldLook, t: f32) -> Stateful<Div> {
    let tk = crate::tok::current();
    let min_h = look
        .height
        .unwrap_or(if look.multiline { 72. } else { 44. });
    let radius_h = look.height.filter(|_| !look.multiline).unwrap_or(44.);
    let text = look.text_size.unwrap_or(15.);
    let line = (text * 1.34).round();
    let small = min_h < 40.;
    let pad_x = if small { 9. } else { FIELD_PAD_X };
    let icon_colour = lerp_color(tk.icon_muted, tk.accent_text, t);
    let lit = if look.invalid { tk.danger } else { tk.accent };
    let rest = if look.invalid {
        tk.danger
    } else {
        tk.field_border
    };
    let hover = tk.field_border_hover;
    let calm = t <= 0. && !look.invalid && !look.disabled;
    hrow()
        .id(id)
        .relative()
        .w_full()
        .min_h(px(min_h))
        .gap(px(if small { 8. } else { 10. }))
        .map(|d| {
            if look.editor {
                // the editor's own 10 / 8 make up the rest
                d.items_start().px(px(pad_x - 10.)).py(px(3.))
            } else if look.multiline {
                d.items_start().px(px(pad_x)).py(px(11.))
            } else {
                d.items_center().px(px(pad_x))
            }
        })
        .rounded(px(field_radius(radius_h)))
        .bg(tk.field_bg)
        .border_1()
        .border_color(lerp_color(rest, lit, t))
        .shadow(focus_glow(lit, t))
        .when(calm, move |d| d.hover(move |s| s.border_color(hover)))
        .when(look.disabled, |d| d.opacity(tk.disabled_opacity))
        .when(!look.disabled, |d| d.cursor_text())
        .text_size(px(text))
        .line_height(px(line))
        .text_color(tk.fg_primary)
        .when_some(look.icon, |d, n| {
            d.child(
                div()
                    .flex_none()
                    .child(icon(n, if small { 16. } else { 18. }, icon_colour)),
            )
        })
}

/// For callers with only `&Window` / `&App`: the frame drawn at rest or
/// focused; finish it with [`ease_focus`] once its children are in.
pub fn field_frame_still(id: impl Into<ElementId>, look: FieldLook) -> Stateful<Div> {
    field_frame_at(id, look, if look.focused { 1. } else { 0. })
}

/// Eases the focus ring of a [`field_frame_still`] in over
/// [`FIELD_FOCUS_MS`] when the field has just taken the keyboard (GPUI plays
/// an animation once per id while it stays drawn; the id changes with the
/// focus, so it plays again on the next focus). Leaving is at once.
pub fn ease_focus(frame: Stateful<Div>, id: impl Into<ElementId>, look: FieldLook) -> AnyElement {
    use gpui::AnimationExt as _;
    if !look.focused || crate::presence::css_still() {
        return frame.into_any_element();
    }
    let tk = crate::tok::current();
    let lit = if look.invalid { tk.danger } else { tk.accent };
    let rest = if look.invalid {
        tk.danger
    } else {
        tk.field_border
    };
    let anim = gpui::Animation::new(std::time::Duration::from_millis(FIELD_FOCUS_MS as u64))
        .with_easing(crate::motion::cubic_bezier(0.25, 0.1, 0.25, 1.));
    frame
        .with_animation((id.into(), "field-focus-in"), anim, move |el, t| {
            el.border_color(lerp_color(rest, lit, t))
                .shadow(focus_glow(lit, t))
        })
        .into_any_element()
}

/// A whole bare field (no label): the frame around the text box, its focus
/// read from the box. Chain size changes (`.min_h`, `.w`) onto it.
pub fn field_box(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    look: FieldLook,
    ltr: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let look = FieldLook { focused, ..look };
    let disabled = look.disabled;
    field_frame(id, look, window, cx).child(field_input(state, ltr).disabled(disabled))
}

/// A whole bare field for callers with only `&Window` / `&App` (focus read
/// from the box, the ring eased in). Size and text size come from `look`.
pub fn input_field(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    look: FieldLook,
    ltr: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let look = FieldLook { focused, ..look };
    let frame =
        field_frame_still(id.clone(), look).child(field_input(state, ltr).disabled(look.disabled));
    ease_focus(frame, id, look)
}

/// A whole multi-line field (`Textarea`) in the one look, its own padding
/// counted in.
pub fn textarea_field(
    id: impl Into<ElementId>,
    state: &Entity<TextareaState>,
    look: FieldLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let look = FieldLook { focused, ..look }.editor(true);
    let frame = field_frame_still(id.clone(), look).child(
        Textarea::new(state)
            .appearance(false)
            .disabled(look.disabled)
            .w_full(),
    );
    ease_focus(frame, id, look)
}

/// The text box for inside a [`field_frame`]: no look of its own and no
/// padding of its own, so text, placeholder and caret start where the
/// frame's padding ends. `ltr`: links, codes, addresses and numbers stay
/// left to right in Arabic too.
pub fn field_input(state: &Entity<InputState>, ltr: bool) -> Input {
    let input = Input::new(state).appearance(false).w_full().px(px(1.));
    if ltr {
        input.text_align(gpui::TextAlign::Left)
    } else {
        input
    }
}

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
    ltr: bool,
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
            ltr: false,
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
    /// Links, codes, e-mail addresses: left to right in Arabic too.
    pub fn ltr(mut self) -> Self {
        self.ltr = true;
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tk = tokens(cx);
        let (len, focused) = {
            let st = self.state.read(cx);
            (
                st.value().chars().count(),
                st.focus_handle(cx).is_focused(window),
            )
        };
        let invalid = self.invalid || self.error.is_some();
        // the eye: shown / hidden, kept between frames
        let shown = window.use_keyed_state((self.id.clone(), "shown"), cx, |_, _| false);
        let is_shown = *shown.read(cx);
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
        let input = field_input(&self.state, self.ltr)
            .disabled(self.disabled)
            // (lane infra) the field's label names the text box for screen
            // readers (else gpui-component falls back to the placeholder)
            .when_some(self.label.clone(), |d, l| d.aria_label(l));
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
        let frame = field_frame(
            self.id.clone(),
            FieldLook::focused(focused)
                .invalid(invalid)
                .disabled(self.disabled)
                .multiline(self.multiline),
            window,
            cx,
        );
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
                frame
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
                        .child(crate::dir_text::says(e)),
                ),
                (None, Some(h)) => d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(tk.fg_muted)
                        // (lane rtlfix) an Arabic hint keeps its full stop at its end
                        .child(crate::dir_text::says(h)),
                ),
                _ => d,
            })
    }
}

//! The shared settings parts, ported from the web one to one:
//!
//! | web (packages/client/components/…)                       | here                         |
//! |----------------------------------------------------------|------------------------------|
//! | ui/components/design/Settings.tsx `SettingsSection`      | [`section`], [`Section`]     |
//! | ui/components/design/Settings.tsx `Panel`                | [`panel`]                    |
//! | ui/components/design/Settings.tsx `SettingsRow`          | [`Row`]                      |
//! | ui/components/design/Settings.tsx `SettingsStatus`       | [`status`]                   |
//! | ui/components/design/Settings.tsx `SettingsNote`         | [`note`]                     |
//! | ui/components/design/Settings.tsx `SettingsChoices`      | [`choices`]                  |
//! | ui/components/design/Button.tsx `button` cva             | [`button`], [`Variant`]      |
//! | ui/components/design/Toggle.tsx                          | [`toggle`]                   |
//! | ui/components/design/Segmented.tsx                       | [`segmented`]                |
//! | ui/components/design/FloatingSelect.tsx `SelectTrigger` | [`select`]                   |
//! | ui/components/design/Slider.tsx                          | [`slider`]                   |
//! | app/interface/settings/SettingsTabs.tsx `TextTabs`       | [`text_tabs`]                |
//!
//! Values are the web's tokens in the default theme (Midnight Pulse).

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenu},
    v_flex,
};
use gpui_kit_assets::IconName as L;

use crate::theme::Palette;
use crate::ui::is_rtl;

// ------------------------------------------------------------- tokens

pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    gpui::Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a }.into()
}
fn hex(c: u32) -> Hsla {
    gpui::rgb(c).into()
}
/// `--z-border-subtle`: rgb(255 255 255 / 0.06)
pub fn border_subtle() -> Hsla {
    rgba(255, 255, 255, 0.06)
}
/// `--z-card-border`: rgb(160 170 255 / 0.08)
pub fn card_border() -> Hsla {
    rgba(160, 170, 255, 0.08)
}
/// `--z-btn-surface-border`: rgb(160 170 255 / 0.12)
pub fn btn_border() -> Hsla {
    rgba(160, 170, 255, 0.12)
}
/// `--z-field-border`: rgb(160 170 255 / 0.10)
pub fn field_border() -> Hsla {
    rgba(160, 170, 255, 0.10)
}
/// `--z-field-border-hover`: rgb(160 170 255 / 0.16)
pub fn field_border_hover() -> Hsla {
    rgba(160, 170, 255, 0.16)
}
/// `--z-icon-neutral` (#A1A5B8)
pub fn icon_neutral(p: &Palette) -> Hsla {
    p.fg_secondary
}
/// `--z-icon-muted`: color-mix(#979BB1 88%, #A1A5B8)
pub fn icon_muted() -> Hsla {
    hex(0x989CB2)
}
/// `--z-danger`
pub fn danger(p: &Palette) -> Hsla {
    p.error
}
/// `--z-tab-active-bg`
pub fn tab_active_bg() -> Hsla {
    hex(0x20233A)
}
/// `--z-card-lift`: 0 10px 28px -18px rgb(0 0 0 / 0.7) (the inset sheen
/// on top is left out: GPUI draws no inset shadows)
pub fn card_lift() -> Vec<BoxShadow> {
    vec![BoxShadow { color: rgba(0, 0, 0, 0.7), offset: point(px(0.), px(10.)), blur_radius: px(28.), spread_radius: px(-18.), inset: false }]
}

/// A text run with the web's size, line height, weight and colour.
pub fn text(s: impl Into<SharedString>, size: f32, line: f32, weight: FontWeight, color: Hsla) -> gpui::Div {
    // (lane setx) an Arabic sentence keeps its full stop at its end
    div().text_size(px(size)).line_height(px(line)).font_weight(weight).text_color(color).child(crate::ui::dir_text::says(s.into()))
}

/// (lane setx) [`text`] for one line that may be cut: Arabic ends in "…"
/// on the left, like the web (`dir_text::says_one`). Add `.truncate()` for
/// the other scripts.
pub fn text_one(s: impl AsRef<str>, size: f32, line: f32, weight: FontWeight, color: Hsla) -> gpui::Div {
    let s = s.as_ref();
    // the cut line sits at the start side of the box
    let arabic = zrzur_bidi::has_letter_of(s, zrzur_bidi::Direction::Rtl);
    div()
        .min_w_0()
        .overflow_hidden()
        .when(arabic, |d| d.flex().when(crate::ui::is_rtl(), |d| d.justify_end()))
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .text_color(color)
        .child(crate::ui::dir_text::says_one(s))
}

/// A row that mirrors in right-to-left.
pub fn hrow() -> gpui::Div {
    h_flex().when(is_rtl(), |d| d.flex_row_reverse())
}

/// Text aligned to the page's start side.
fn start(d: gpui::Div) -> gpui::Div {
    if is_rtl() { d.text_right() } else { d }
}

// ------------------------------------------------------------- section

/// `SettingsSection`: a titled group of rows on one panel. Column gap 8;
/// the head is 13/20 semibold `--z-fg-secondary` with 2px inline padding.
pub struct Section {
    title: Option<SharedString>,
    description: Option<SharedString>,
    aside: Option<AnyElement>,
    bare: bool,
    body: Vec<AnyElement>,
}

pub fn section(title: impl Into<SharedString>) -> Section {
    let title: SharedString = title.into();
    Section { title: (!title.is_empty()).then_some(title), description: None, aside: None, bare: false, body: vec![] }
}

/// A section without a title (a lone panel).
pub fn untitled() -> Section {
    Section { title: None, description: None, aside: None, bare: false, body: vec![] }
}

/// (lane setx) A sentence read right to left in Arabic: GPUI lays every
/// line out left to right, so a wrapped description put its full stop at
/// the left end. RIGHT-TO-LEFT MARKs at both ends (`home_kit::rtl_line`,
/// as lane devportal did) settle the edge punctuation. Text that starts in
/// a left-to-right script (a name, an address) is left alone.
pub fn rtl_sentence(s: SharedString) -> SharedString {
    crate::ui::dir_text::line(s)
}

impl Section {
    pub fn description(mut self, d: impl Into<SharedString>) -> Self {
        let d: SharedString = rtl_sentence(d.into());
        self.description = (!d.is_empty()).then_some(d);
        self
    }
    pub fn aside(mut self, e: impl IntoElement) -> Self {
        self.aside = Some(e.into_any_element());
        self
    }
    /// Without the panel (for an element that has its own surface).
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    pub fn row(mut self, r: Row) -> Self {
        self.body.push(r.into_any_element());
        self
    }
    pub fn rows(mut self, rows: impl IntoIterator<Item = Row>) -> Self {
        for r in rows {
            self.body.push(r.into_any_element());
        }
        self
    }
    pub fn child(mut self, e: impl IntoElement) -> Self {
        self.body.push(e.into_any_element());
        self
    }
    pub fn render(self, p: &Palette) -> AnyElement {
        let mut col = v_flex().w_full().gap(px(8.));
        if self.title.is_some() || self.aside.is_some() {
            col = col.child(
                hrow()
                    .w_full()
                    .px(px(2.))
                    .gap(px(12.))
                    .justify_between()
                    .items_end()
                    .child(start(text(self.title.unwrap_or_default(), 13., 20., FontWeight::SEMIBOLD, p.fg_secondary)))
                    .children(self.aside),
            );
        }
        if let Some(d) = self.description {
            col = col.child(start(text(d, 13., 20., FontWeight::NORMAL, p.fg_secondary).mx(px(2.))));
        }
        if self.bare {
            col.children(self.body).into_any_element()
        } else {
            // rows after the first get the inset hairline (`& + &::before`)
            let mut panel = panel(p);
            for (i, e) in self.body.into_iter().enumerate() {
                panel = panel.child(div().relative().w_full().child(e).when(i > 0, |d| d.child(hairline())));
            }
            col.child(panel).into_any_element()
        }
    }
}

/// The inset hairline between rows (16px from both ends).
pub fn hairline() -> gpui::Div {
    div().absolute().top_0().left(px(16.)).right(px(16.)).h(px(1.)).bg(border_subtle())
}

/// `Panel`: the one box surface (`--z-box-*`): radius 16, 1px card border,
/// `--z-card-bg`, `--z-card-lift`.
pub fn panel(p: &Palette) -> gpui::Div {
    v_flex().w_full().overflow_hidden().rounded(px(16.)).border_1().border_color(card_border()).bg(p.card).shadow(card_lift())
}

/// `SettingsNote` / a section description on its own.
pub fn note(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(rtl_sentence(s.into()), 13., 20., FontWeight::NORMAL, p.fg_muted).mx(px(2.)))
}

// ------------------------------------------------------------- row

/// `SettingsRow`: [icon] [title / description] … [secondary] [control].
/// Padding 12/16, gap 12, at least 52 high; the icon slot is 24.
pub struct Row {
    id: ElementId,
    icon: Option<AnyElement>,
    title: SharedString,
    title_extra: Option<AnyElement>,
    description: Option<AnyElement>,
    secondary: Option<AnyElement>,
    control: Option<AnyElement>,
    navigational: bool,
    danger: bool,
    disabled: bool,
    on_click: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    text_basis: Option<f32>,
}

pub fn row(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Row {
    Row {
        id: id.into(),
        icon: None,
        title: title.into(),
        title_extra: None,
        description: None,
        secondary: None,
        control: None,
        navigational: false,
        danger: false,
        disabled: false,
        on_click: None,
        text_basis: None,
    }
}

impl Row {
    pub fn icon(mut self, icon: L) -> Self {
        self.icon = Some(Icon::new(icon).size(px(20.)).into_any_element());
        self
    }
    pub fn icon_el(mut self, e: impl IntoElement) -> Self {
        self.icon = Some(e.into_any_element());
        self
    }
    pub fn description(mut self, d: impl Into<SharedString>) -> Self {
        let d: SharedString = d.into();
        if !d.is_empty() {
            self.description = Some(div().child(crate::ui::dir_text::says(d)).into_any_element());
        }
        self
    }
    pub fn description_el(mut self, e: impl IntoElement) -> Self {
        self.description = Some(e.into_any_element());
        self
    }
    /// Something after the title on its line (a status pill).
    pub fn title_extra(mut self, e: impl IntoElement) -> Self {
        self.title_extra = Some(e.into_any_element());
        self
    }
    pub fn secondary(mut self, e: impl IntoElement) -> Self {
        self.secondary = Some(e.into_any_element());
        self
    }
    pub fn control(mut self, e: impl IntoElement) -> Self {
        self.control = Some(e.into_any_element());
        self
    }
    pub fn navigational(mut self) -> Self {
        self.navigational = true;
        self
    }
    pub fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    /// The text column's width when a wide control sits beside it.
    pub fn text_width(mut self, w: f32) -> Self {
        self.text_basis = Some(w);
        self
    }
}

impl IntoElement for Row {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        RowEl(self).into_any_element()
    }
}

#[derive(IntoElement)]
struct RowEl(Row);

impl gpui::RenderOnce for RowEl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let r = self.0;
        let p = crate::ui::colors(cx);
        let clickable = r.on_click.is_some() && !r.disabled;
        // (lane motion) the controls' touch: the hover colour eases in 140 ms
        // (zrzur-controls.css, micro EASE)
        let touch = clickable.then(|| {
            crate::ui::kit::presence::hover((r.id.clone(), "row-touch"), 140, crate::ui::kit::presence::Curve::Micro, window, cx)
        });
        let hover = p.hover;
        let pressed = p.selected;
        let icon_color = if r.danger { danger(&p) } else { icon_neutral(&p) };
        let title_color = if r.danger { danger(&p) } else { p.fg_primary };
        let chevron = if is_rtl() { L::ChevronLeft } else { L::ChevronRight };
        let on_click = r.on_click.clone();
        hrow()
            .id(r.id)
            .relative()
            .w_full()
            .min_h(px(52.))
            .py(px(12.))
            .px(px(16.))
            .gap(px(12.))
            .items_center()
            .when(r.disabled, |d| d.opacity(0.5))
            .when_some(touch.as_ref().map(|(t, _)| *t), |d, t| d.bg(crate::ui::kit::presence::lerp_color(gpui::transparent_black(), hover, t)))
            .when(clickable, |d| {
                d.cursor_pointer().active(move |d| d.bg(pressed)).on_click(move |_, window, cx| {
                    if let Some(f) = &on_click {
                        f(window, cx)
                    }
                })
            })
            .when_some(r.icon, |d, icon| {
                d.child(div().flex_none().min_w(px(20.)).size(px(24.)).flex().items_center().justify_center().text_color(icon_color).child(icon))
            })
            .child(
                v_flex()
                    .when_some(r.text_basis, |d, w| d.w(px(w)).flex_none())
                    .when(r.text_basis.is_none(), |d| d.flex_1())
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        hrow()
                            .gap(px(8.))
                            .child(start(text(r.title, 14., 20., FontWeight::MEDIUM, title_color)))
                            .children(r.title_extra),
                    )
                    .when_some(r.description, |d, desc| {
                        d.child(start(div().text_size(px(13.)).line_height(px(18.)).text_color(p.fg_muted).child(desc)))
                    }),
            )
            .when(r.text_basis.is_some(), |d| d.child(div().flex_1()))
            .when_some(r.secondary, |d, s| d.child(h_flex().flex_none().items_center().gap(px(4.)).child(s)))
            .map(|d| match r.control {
                Some(c) => d.child(hrow().flex_none().items_center().gap(px(8.)).child(c)),
                None if r.navigational => {
                    d.child(div().flex_none().flex().items_center().justify_center().child(Icon::new(chevron).size(px(16.)).text_color(icon_muted())))
                }
                None => d,
            })
            .children(touch.map(|(_, sensor)| sensor))
    }
}

/// `SettingsStatus`: a 20px pill with a dot (neutral / success / warning).
pub fn status(p: &Palette, label: impl Into<SharedString>, tone: Option<Hsla>) -> AnyElement {
    status_el(p, label, tone).into_any_element()
}

fn status_el(p: &Palette, label: impl Into<SharedString>, tone: Option<Hsla>) -> impl IntoElement {
    let color = tone.unwrap_or(p.fg_primary);
    let bg = match tone {
        Some(c) => c.opacity(0.12),
        None => p.fg_primary.opacity(0.07),
    };
    hrow()
        .flex_none()
        .h(px(20.))
        .px(px(8.))
        .gap(px(6.))
        .items_center()
        .rounded(px(999.))
        .bg(bg)
        .child(div().size(px(6.)).rounded_full().bg(color))
        .child(text(label, 12., 20., FontWeight::SEMIBOLD, color).whitespace_nowrap())
}

// ------------------------------------------------------------- button

#[derive(Clone, Copy, PartialEq)]
pub enum Variant {
    /// the one primary action (accent fill)
    Filled,
    /// secondary (surface gradient)
    Tonal,
    /// quiet, framed
    Outlined,
    /// quiet, no frame
    Text,
    /// destructive
    Danger,
}

/// `Button` (cva): 15/20 semibold, radius 10, 1px border, gap 8;
/// `sm` = 32 high and 12 padding, `md` = 36 and 16. In a settings row the
/// control is at least 96 wide and 36 high ([`row_button`]).
pub fn button(p: &Palette, id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> gpui::Stateful<gpui::Div> {
    let (fg, border) = match variant {
        Variant::Filled | Variant::Danger => (gpui::white(), gpui::transparent_black()),
        Variant::Tonal => (p.fg_primary, btn_border()),
        Variant::Outlined => (p.fg_primary, p.fg_primary.opacity(0.16)),
        Variant::Text => (p.fg_secondary, gpui::transparent_black()),
    };
    let hover_fg = if variant == Variant::Text { p.fg_primary } else { fg };
    let (nav_hover, nav_selected, accent_hover, accent_pressed) = (p.hover, p.selected, p.accent_hover, p.accent_pressed);
    let label: SharedString = label.into();
    let base = hrow()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .gap(px(8.))
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .text_size(px(15.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .when(!label.is_empty(), |d| d.child(label));
    match variant {
        Variant::Filled => base.bg(p.accent).hover(move |d| d.bg(accent_hover)).active(move |d| d.bg(accent_pressed)),
        Variant::Danger => base.bg(hex(0xD93A40)).hover(|d| d.bg(hex(0xC4313A))).active(|d| d.bg(hex(0xA72A32))),
        Variant::Tonal => base
            .bg(linear_gradient(180., linear_color_stop(hex(0x23253B), 0.), linear_color_stop(hex(0x1C1E30), 1.)))
            .hover(|d| d.bg(linear_gradient(180., linear_color_stop(hex(0x2A2D45), 0.), linear_color_stop(hex(0x222439), 1.))))
            .active(|d| d.bg(hex(0x3A3F5C))),
        Variant::Outlined => base
            .hover(move |d| d.bg(nav_hover).border_color(rgba(240, 241, 248, 0.26)))
            .active(move |d| d.bg(nav_selected)),
        Variant::Text => base.hover(move |d| d.bg(nav_hover).text_color(hover_fg)).active(move |d| d.bg(nav_selected)),
    }
}

/// A button in a row's control column: 36 high, at least 96 wide.
pub fn row_button(p: &Palette, id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> gpui::Stateful<gpui::Div> {
    let b = button(p, id, label, variant);
    if variant == Variant::Text { b } else { b.h(px(36.)).min_w(px(96.)) }
}

/// A button with a 16px icon before its label.
pub fn icon_button(
    p: &Palette,
    id: impl Into<ElementId>,
    icon: L,
    label: impl Into<SharedString>,
    variant: Variant,
) -> gpui::Stateful<gpui::Div> {
    let color = match variant {
        Variant::Text => p.fg_secondary,
        Variant::Filled | Variant::Danger => gpui::white(),
        _ => p.fg_primary,
    };
    let label: SharedString = label.into();
    let b = button(p, id, "", variant).child(Icon::new(icon).size(px(16.)).text_color(color));
    if label.is_empty() { b } else { b.child(label) }
}

/// `IconButton variant="toolbar"`: a round 32px button with a 20px (or
/// given) icon in `--z-icon-muted`.
pub fn toolbar_button(p: &Palette, id: impl Into<ElementId>, icon: L, size: f32) -> gpui::Stateful<gpui::Div> {
    let hover = p.hover;
    let hover_fg = p.fg_primary;
    div()
        .id(id)
        .flex_none()
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(icon_muted())
        .hover(move |d| d.bg(hover).text_color(hover_fg))
        .child(Icon::new(icon).size(px(size)))
}

// ------------------------------------------------------------- toggle

/// `Toggle`: a 38×24 target, 38×22 track (radius 11, field colours, accent
/// when on) and a 16px knob 2px in that moves 16px.
pub fn toggle(
    p: &Palette,
    id: impl Into<ElementId>,
    checked: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let travel = if is_rtl() { -16. } else { 16. };
    // Toggle.tsx: the knob sits at `insetInlineStart: 2px` and moves 16px
    // towards the end (`translateX(-16px)` under dir=rtl), so in Arabic
    // "off" is on the right and "on" on the left, like the web. The offset
    // counts from the padding box (38 wide less the 1px border each side).
    let start_x = if is_rtl() { 36. - 2. - 2. - 16. } else { 0. };
    div()
        .id(id)
        .flex_none()
        .w(px(38.))
        .h(px(24.))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_click(move |_, window, cx| on_change(!checked, window, cx))
        .child(
            div()
                .relative()
                .w(px(38.))
                .h(px(22.))
                .rounded(px(11.))
                .border_1()
                .border_color(if checked { gpui::transparent_black() } else { field_border_hover() })
                .bg(if checked { p.accent } else { p.field })
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .left(px(2. + start_x + if checked { travel } else { 0. }))
                        .size(px(16.))
                        .rounded_full()
                        .bg(if checked { gpui::white() } else { p.fg_secondary }),
                ),
        )
}

// ------------------------------------------------------------- segmented

/// `Segmented`: options 30 high, 12 padding, radius 8, 14/500; the chosen
/// one `--z-tab-active-bg` with primary text. Gap 4.
pub fn segmented<T: Clone + PartialEq + 'static>(
    p: &Palette,
    id: &str,
    value: &T,
    options: Vec<(T, SharedString, Option<L>)>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
) -> AnyElement {
    segmented_el(p, id, value, options, on_change).into_any_element()
}

fn segmented_el<T: Clone + PartialEq + 'static>(
    p: &Palette,
    id: &str,
    value: &T,
    options: Vec<(T, SharedString, Option<L>)>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_change = Rc::new(on_change);
    let mut bar = hrow().flex_none().gap(px(4.));
    for (i, (v, label, icon)) in options.into_iter().enumerate() {
        let active = &v == value;
        let f = on_change.clone();
        let fg = if active { p.fg_primary } else { p.fg_secondary };
        let hover_fg = p.fg_primary;
        let muted_icon = icon_muted();
        let opt_id = SharedString::from(format!("{id}-{i}"));
        // (lane motion) the controls' touch: colours ease in 140 ms micro EASE
        bar = bar.child(crate::ui::kit::presence::hovered(SharedString::from(format!("{opt_id}-touch")), 140, move |ht| {
            let ht = if active { 0. } else { ht };
            let fg = crate::ui::kit::presence::lerp_color(fg, hover_fg, ht);
            hrow()
                .id(opt_id)
                .h(px(30.))
                .px(px(12.))
                .gap(px(6.))
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .whitespace_nowrap()
                .when(active, |d| d.bg(tab_active_bg()))
                .when(!active, |d| d.bg(crate::ui::kit::presence::lerp_color(gpui::transparent_black(), rgba(240, 241, 248, 0.05), ht)))
                .on_click(move |_, window, cx| f(v.clone(), window, cx))
                .when_some(icon, |d, icon| d.child(Icon::new(icon).size(px(16.)).text_color(if active { fg } else { muted_icon })))
                .child(label)
                .into_any_element()
        }));
    }
    bar
}

// ------------------------------------------------------------- select

/// `FloatingSelect`'s trigger: field colours, radius 10, padding 7/12/10,
/// 14px value and a 16px caret in `--z-icon-muted`. The menu is
/// gpui-component's dropdown.
pub fn select(
    p: &Palette,
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    width: f32,
    menu: impl Fn(PopupMenu, &mut Window, &mut gpui::Context<PopupMenu>) -> PopupMenu + 'static,
) -> AnyElement {
    select_el(p, id, value, width, menu).into_any_element()
}

fn select_el(
    p: &Palette,
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    width: f32,
    menu: impl Fn(PopupMenu, &mut Window, &mut gpui::Context<PopupMenu>) -> PopupMenu + 'static,
) -> impl IntoElement {
    // (lane setx) the shown value in its own direction, like the web's MenuItem dir="auto"
    let value: SharedString = crate::ui::dir_text::auto_line(value.into());
    Button::new(id)
        .ghost()
        .w(px(width))
        .h(px(37.))
        .p_0()
        .rounded(px(10.))
        .border_1()
        .border_color(field_border())
        .bg(p.field)
        .child(
            hrow()
                .w_full()
                .h_full()
                .pl(px(if is_rtl() { 10. } else { 12. }))
                .pr(px(if is_rtl() { 12. } else { 10. }))
                .gap(px(8.))
                .items_center()
                .child(start(div().flex_1().min_w_0().truncate().text_size(px(14.)).line_height(px(21.)).text_color(p.fg_primary).child(value)))
                .child(Icon::new(L::ChevronDown).size(px(16.)).text_color(icon_muted())),
        )
        .dropdown_menu(menu)
}

// ------------------------------------------------------------- slider

/// `Slider`: a 6px track (accent up to the value), an 18px white knob with
/// a 2px accent ring, 24 high. Click or drag sets the value (0..1).
pub fn slider(
    p: &Palette,
    id: impl Into<ElementId>,
    fraction: f32,
    width: f32,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> AnyElement {
    slider_el(p, id, fraction, width, on_change).into_any_element()
}

fn slider_el(
    p: &Palette,
    id: impl Into<ElementId>,
    fraction: f32,
    width: f32,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let b1 = bounds.clone();
    let b2 = bounds.clone();
    let b3 = bounds.clone();
    let f = Rc::new(on_change);
    let f2 = f.clone();
    let rtl = is_rtl();
    let at = move |b: Bounds<Pixels>, x: Pixels| {
        let w = f32::from(b.size.width).max(1.);
        let v = (f32::from(x - b.origin.x) / w).clamp(0., 1.);
        if rtl { 1. - v } else { v }
    };
    let fraction = fraction.clamp(0., 1.);
    let knob_x = if rtl { 1. - fraction } else { fraction };
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(24.))
        .cursor_pointer()
        .child(canvas(move |b, _, _| b1.set(b), |_, _, _, _| {}).absolute().size_full())
        .child(
            div()
                .absolute()
                .top(px(9.))
                .left_0()
                .right_0()
                .h(px(6.))
                .rounded(px(3.))
                .bg(p.field)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .when(rtl, |d| d.right_0())
                        .when(!rtl, |d| d.left_0())
                        .w(relative(fraction))
                        .rounded(px(3.))
                        .bg(p.accent),
                ),
        )
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(relative(knob_x))
                .ml(px(-9.))
                .size(px(18.))
                .rounded_full()
                .bg(gpui::white())
                .border_2()
                .border_color(p.accent),
        )
        .on_mouse_down(MouseButton::Left, move |e, window, cx| f(at(b2.get(), e.position.x), window, cx))
        .on_mouse_move(move |e, window, cx| {
            if e.pressed_button == Some(MouseButton::Left) {
                f2(at(b3.get(), e.position.x), window, cx)
            }
        })
}

/// The value beside a slider: 12px `--z-fg-secondary`, 40 wide, end-aligned.
pub fn slider_value(p: &Palette, s: impl Into<SharedString>) -> AnyElement {
    slider_value_el(p, s).into_any_element()
}

fn slider_value_el(p: &Palette, s: impl Into<SharedString>) -> impl IntoElement {
    div().w(px(40.)).text_size(px(12.)).line_height(px(18.)).text_color(p.fg_secondary).when(!is_rtl(), |d| d.text_right()).child(s.into())
}

// ------------------------------------------------------------- tabs

/// `TextTabs`: text tabs on a hairline, gap 24; each 15/500 with 10px
/// below and a 2px underline, accent when chosen.
pub fn text_tabs(
    p: &Palette,
    tabs: &[(&'static str, String)],
    current: &str,
    on_pick: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> AnyElement {
    text_tabs_el(p, tabs, current, on_pick).into_any_element()
}

fn text_tabs_el(
    p: &Palette,
    tabs: &[(&'static str, String)],
    current: &str,
    on_pick: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_pick = Rc::new(on_pick);
    let mut bar = hrow().w_full().gap(px(24.)).border_b_1().border_color(border_subtle()).items_end();
    for (id, label) in tabs {
        let selected = *id == current;
        let id = *id;
        let f = on_pick.clone();
        let hover = p.fg_primary;
        bar = bar.child(
            div()
                .id(SharedString::from(format!("tab-{id}")))
                .mb(px(-1.))
                .pb(px(10.))
                .border_b_2()
                .border_color(if selected { p.accent } else { gpui::transparent_black() })
                .cursor_pointer()
                .text_size(px(15.))
                .line_height(px(22.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if selected { p.fg_primary } else { p.fg_muted })
                .whitespace_nowrap()
                .hover(move |d| d.text_color(hover))
                .on_click(move |_, window, cx| f(id, window, cx))
                .child(label.clone()),
        );
    }
    bar
}

// ------------------------------------------------------------- choices

/// `SettingsChoices`: a legend (13/600 muted) and choice cards, gap 8;
/// each card 14/16 padding, radius 16, the radio first; the chosen one has
/// the accent rim on the field colour.
pub fn choices<T: Clone + PartialEq + 'static>(
    p: &Palette,
    id: &str,
    legend: impl Into<SharedString>,
    value: &T,
    options: Vec<(T, SharedString, SharedString)>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
) -> AnyElement {
    choices_el(p, id, legend, value, options, on_change).into_any_element()
}

fn choices_el<T: Clone + PartialEq + 'static>(
    p: &Palette,
    id: &str,
    legend: impl Into<SharedString>,
    value: &T,
    options: Vec<(T, SharedString, SharedString)>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_change = Rc::new(on_change);
    let mut col = v_flex().w_full().gap(px(8.)).child(start(text(legend, 13., 20., FontWeight::SEMIBOLD, p.fg_muted).px(px(2.)).pb(px(8.)).mb(px(-8.))));
    for (i, (v, title, desc)) in options.into_iter().enumerate() {
        let checked = &v == value;
        let f = on_change.clone();
        let hover = p.card_hover;
        col = col.child(
            hrow()
                .id(SharedString::from(format!("{id}-{i}")))
                .w_full()
                .items_start()
                .gap(px(12.))
                .min_h(px(44.))
                .py(px(14.))
                .px(px(16.))
                .rounded(px(16.))
                .border_1()
                .border_color(if checked { p.accent } else { card_border() })
                .bg(if checked { p.field } else { p.card })
                .cursor_pointer()
                .when(!checked, |d| d.hover(move |d| d.bg(hover)))
                .on_click(move |_, window, cx| f(v.clone(), window, cx))
                .child(
                    div()
                        .mt(px(1.))
                        .flex_none()
                        .size(px(20.))
                        .rounded_full()
                        .border_1()
                        .border_color(if checked { p.accent } else { field_border() })
                        .bg(if checked { p.accent } else { p.field })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(checked, |d| d.child(div().size(px(8.)).rounded_full().bg(gpui::white()))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(start(text(title, 14., 20., FontWeight::MEDIUM, p.fg_primary)))
                        .child(start(text(desc, 13., 18., FontWeight::NORMAL, p.fg_muted))),
                ),
        );
    }
    col
}

/// An empty state inside a panel: icon and one line (the web's
/// `SettingsRow` with only a title, as Ignored / Blocked show it).
pub fn empty_row(id: impl Into<ElementId>, icon: L, title: impl Into<SharedString>) -> Row {
    row(id, title).icon(icon)
}

/// The page column: sections 32 apart (`Column gap="xl"`).
pub fn page() -> gpui::Div {
    v_flex().w_full().gap(px(32.))
}

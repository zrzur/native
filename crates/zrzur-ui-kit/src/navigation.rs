//! `components/navigation`: `NavigationRail` (56 wide, gap 4, padding 8 0;
//! items 48 wide, padding 6 4, radius 10, `--z-fg-muted`, hover the text
//! colour at 8%, selected `--z-nav-selected`; labels 10/12 medium),
//! `SectionNav` (a sidebar column: padding 12 8, gap 4, `--z-bg-nav`, a
//! `--z-border-subtle` line at the end; labels 13 semibold muted with
//! padding 20 10 6; items row-height, padding 0 10, radius 6, 15 medium
//! `--z-fg-secondary`, hover `--z-nav-hover`, active `--z-nav-selected`;
//! a primary item 36 high in the accent; counts 20 high, 11 heavy white on
//! `--z-danger-strong`) and `Breadcrumbs` (steps with a 12px caret).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::{hrow, icon::icon, start, tokens, weight};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `<NavigationRail>`: the column.
pub fn navigation_rail(cx: &App) -> gpui::Div {
    let _ = cx;
    v_flex()
        .flex_none()
        .w(px(56.))
        .gap(px(4.))
        .py(px(8.))
        .items_center()
}

/// A rail item: icon over a label.
pub fn rail_item(
    id: impl Into<ElementId>,
    name: &'static str,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let t = tokens(cx);
    let hover = t.fg_primary.opacity(0.08);
    let fg = if selected { t.fg_primary } else { t.fg_muted };
    v_flex()
        .id(id.into())
        .w(px(48.))
        .py(px(6.))
        .px(px(4.))
        .gap(px(2.))
        .items_center()
        .rounded(px(10.))
        .text_color(fg)
        .cursor_pointer()
        .when(selected, |d| d.bg(t.nav_selected))
        .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
        .child(icon(name, 22., fg))
        .child(
            div()
                .text_size(px(10.))
                .line_height(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .child(label.into()),
        )
        .on_click(on_click)
}

/// `<SectionNav>`: the column.
pub fn section_nav(cx: &App) -> gpui::Div {
    let t = tokens(cx);
    let rtl = super::rtl();
    v_flex()
        .flex_none()
        .w(px(t.sidebar_width))
        .h_full()
        .py(px(12.))
        .px(px(8.))
        .gap(px(4.))
        .bg(t.bg_nav)
        .map(|d| if rtl { d.border_l_1() } else { d.border_r_1() })
        .border_color(t.border_subtle)
        // (lane screens) `@media (max-width: 899px) { display: none }`
        .when(crate::host::screen_width() <= 899., |d| d.hidden())
}

/// A section label.
pub fn section_label(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    start(div())
        .pt(px(20.))
        .px(px(10.))
        .pb(px(6.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.fg_muted)
        .child(text.into())
}

/// A section item.
pub struct SectionItem {
    pub id: ElementId,
    pub label: SharedString,
    pub icon: Option<&'static str>,
    pub active: bool,
    pub primary: bool,
    pub count: Option<u32>,
    pub on_click: Option<OnClick>,
}

impl SectionItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            active: false,
            primary: false,
            count: None,
            on_click: None,
        }
    }
    pub fn icon(mut self, n: &'static str) -> Self {
        self.icon = Some(n);
        self
    }
    pub fn active(mut self, on: bool) -> Self {
        self.active = on;
        self
    }
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }
    pub fn count(mut self, n: u32) -> Self {
        self.count = (n > 0).then_some(n);
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    pub fn render(self, cx: &App) -> AnyElement {
        let t = tokens(cx);
        let hover = t.nav_hover;
        let (fg, ic) = if self.primary {
            (t.accent_text, t.accent_text)
        } else if self.active {
            (t.fg_primary, t.icon_hover)
        } else {
            (t.fg_secondary, t.icon_muted)
        };
        hrow()
            .id(self.id)
            .w_full()
            .h(px(if self.primary { 36. } else { t.row_height }))
            .px(px(10.))
            .gap(px(10.))
            .items_center()
            .rounded(px(6.))
            .text_size(px(15.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .cursor_pointer()
            .when(self.active, |d| d.bg(t.nav_selected))
            .when(!self.active, move |d| d.hover(move |s| s.bg(hover)))
            .when_some(self.icon, |d, n| d.child(icon(n, 20., ic)))
            .child(div().flex_1().min_w_0().truncate().child(self.label))
            .when_some(self.count, |d, n| {
                d.child(
                    div()
                        .flex_none()
                        .h(px(20.))
                        .min_w(px(20.))
                        .px(px(6.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(t.danger_strong)
                        .text_color(gpui::white())
                        .text_size(px(11.))
                        .font_weight(weight(800))
                        .child(if n > 99 {
                            "99+".to_string()
                        } else {
                            n.to_string()
                        }),
                )
            })
            .when_some(self.on_click, |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
            .into_any_element()
    }
}

/// `<Breadcrumbs>`: the steps with a caret between them; the last one in
/// the primary text colour.
pub fn breadcrumbs(steps: Vec<SharedString>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    let caret = if super::rtl() {
        "caret-left"
    } else {
        "caret-right"
    };
    let n = steps.len();
    let mut row = hrow().gap(px(6.)).items_center().text_size(px(14.));
    for (i, s) in steps.into_iter().enumerate() {
        if i > 0 {
            row = row.child(icon(caret, 12., t.fg_muted));
        }
        let last = i + 1 == n;
        row = row.child(
            div()
                .text_color(if last { t.fg_primary } else { t.fg_muted })
                .when(last, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(s),
        );
    }
    row
}

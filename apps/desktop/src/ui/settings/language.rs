//! Language, ported from the web's `settings/user/Language.tsx`
//! (`PickLanguage`: the trigger row and the radio list; `PickDateTime`;
//! the "Contribute a language" row). The seven offered languages are all
//! fully translated, so the list has one group.

use gpui::{Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px};
use gpui_component::{Icon, menu::PopupMenuItem, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{Locale, t};

use super::parts::{self, hrow, row, section, select, text, untitled};
use crate::state::AppState;
use crate::ui::colors;

pub struct LanguagePage {
    state: Entity<AppState>,
    open: bool,
    date: usize,
    time: usize,
}

impl LanguagePage {
    pub fn new(state: Entity<AppState>, _cx: &mut Context<Self>) -> Self {
        Self { state, open: false, date: 0, time: 0 }
    }
}

/// `LanguageFlag` fallback: the language code in a small rounded box.
fn marker(p: &crate::theme::Palette, l: Locale) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .w(px(28.))
        .h(px(20.))
        .rounded(px(4.))
        .bg(p.boxed)
        .flex()
        .items_center()
        .justify_center()
        .child(text(l.code().split('-').next().unwrap_or("").to_uppercase(), 11., 14., FontWeight::BOLD, p.fg_secondary))
}

impl Render for LanguagePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let current = zrzur_i18n::locale();
        let border = parts::border_subtle();

        // `Trigger`: min 52, padding 8/14, gap 12, hover nav-hover
        let trigger = hrow()
            .id("lang-trigger")
            .items_center()
            .gap(px(12.))
            .w_full()
            .min_h(px(52.))
            .px(px(14.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|d| d.bg(p.hover))
            .when(self.open, |d| d.border_b_1().border_color(border))
            .on_click(cx.listener(|this, _, _, cx| {
                this.open = !this.open;
                cx.notify();
            }))
            .child(marker(&p, current))
            .child(div().flex_1().min_w_0().child(text(current.native_name(), 14., 20., FontWeight::MEDIUM, p.fg_primary)))
            .child(text(if self.open { t("Close") } else { t("Change") }, 13., 18., FontWeight::MEDIUM, p.fg_muted))
            .child(Icon::new(if self.open { L::ChevronUp } else { L::ChevronDown }).size(px(16.)).text_color(parts::icon_muted()));

        let mut picker = v_flex().w_full().child(trigger);
        if self.open {
            // `GroupLabel` + `Option`s
            let mut list = v_flex().w_full().pb(px(6.)).child(div().px(px(16.)).pt(px(12.)).pb(px(4.)).child(text(t("Fully translated"), 11., 14., FontWeight::SEMIBOLD, p.fg_muted)));
            for l in Locale::ALL {
                let selected = l == current;
                let st = self.state.clone();
                list = list.child(
                    div().px(px(6.)).child(
                        hrow()
                            .id(SharedString::from(format!("lang-{}", l.code())))
                            .items_center()
                            .gap(px(12.))
                            .min_h(px(44.))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(10.))
                            .cursor_pointer()
                            .when(selected, |d| d.bg(p.selected))
                            .when(!selected, |d| d.hover(|d| d.bg(p.hover)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open = false;
                                st.update(cx, |s, cx| s.set_language(l, cx));
                            }))
                            .child(marker(&p, l))
                            .child(div().flex_1().min_w_0().child(text(l.native_name(), 14., 20., FontWeight::MEDIUM, p.fg_primary)))
                            .child(div().w(px(18.)).flex_shrink_0().when(selected, |d| d.child(Icon::new(L::Check).size(px(16.)).text_color(p.accent)))),
                    ),
                );
            }
            picker = picker.child(list);
        }

        let lang = untitled().description(t("Untranslated text falls back to English.")).child(parts::panel(&p).child(picker));

        // `PickDateTime`
        let dates = [t("Default").into_owned(), format!("{} (DD/MM/YYYY)", t("Day first")), format!("{} (MM/DD/YYYY)", t("Month first")), format!("{} (YYYY-MM-DD)", t("ISO 8601"))];
        let times = [t("Default").into_owned(), format!("13:00 · {}", t("24-hour")), format!("1:00 PM · {}", t("12-hour"))];
        let page = cx.entity();
        let page2 = cx.entity();
        let d_value = dates[self.date].clone();
        let t_value = times[self.time].clone();
        let dt = section(t("Date and time"))
            .row(row("lang-date", t("Date format")).icon(L::Calendar).control(select(&p, "lang-date-s", d_value, 240., move |mut menu, _, _| {
                for (i, label) in dates.iter().enumerate() {
                    let page = page.clone();
                    menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| page.update(cx, |this, cx| {
                        this.date = i;
                        cx.notify();
                    })));
                }
                menu
            })))
            .row(row("lang-time", t("Time format")).icon(L::Clock).control(select(&p, "lang-time-s", t_value, 240., move |mut menu, _, _| {
                for (i, label) in times.iter().enumerate() {
                    let page = page2.clone();
                    menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| page.update(cx, |this, cx| {
                        this.time = i;
                        cx.notify();
                    })));
                }
                menu
            })));

        let contribute = untitled().row(
            row("lang-contribute", t("Contribute a language"))
                .icon(L::Languages)
                .description(t("Help translate Zrzur into an existing or new language"))
                .navigational()
                .control(Icon::new(L::SquareArrowOutUpRight).size(px(16.)).text_color(parts::icon_muted()))
                .on_click(|_, cx| cx.open_url("https://zrzur.com/translate")),
        );

        parts::page().child(lang.render(&p)).child(dt.render(&p)).child(contribute.render(&p))
    }
}

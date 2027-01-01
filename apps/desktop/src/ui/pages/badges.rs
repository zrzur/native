//! (lane pages) Zrzur badges (`/badges`), ported from
//! `src/interface/badgeGuide/BadgeGuide.tsx` and `useBadgeGuide.ts`, with
//! the shared badge texts (`features/profiles/badges/useBadgeText.ts`) and
//! art (`badgeArt.ts`, drawn like `BadgeMark size="xl"`, 48 px). The data
//! is generated into `badge_data.rs`.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::TimeZone;
use gpui::{
    AnyElement, Context, Entity, FontWeight, Image, ImageFormat, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use super::super::home_kit::{hrow, start, tok};
use super::badge_data::{ART, RULES, SECTIONS, TEXTS};
use crate::state::AppState;

pub struct BadgeGuide {
    state: Entity<AppState>,
    /// a badge to point at (`badges <id>`): its card gets the accent rim
    open: Option<String>,
    art: HashMap<&'static str, Arc<Image>>,
}

impl BadgeGuide {
    pub fn new(state: Entity<AppState>, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state,
            open: None,
            art: HashMap::new(),
        }
    }

    pub fn open_badge(&mut self, badge: Option<String>, cx: &mut Context<Self>) {
        self.open = badge;
        cx.notify();
    }

    /// `BadgeMark size="xl"`: the art at 48 px (rendered at 2x, cached).
    fn mark(&mut self, id: &'static str) -> AnyElement {
        let Some((_, body)) = ART.iter().find(|(k, _)| *k == id) else {
            return div().size(px(48.)).into_any_element();
        };
        let pic = self
            .art
            .entry(id)
            .or_insert_with(|| {
                let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 48 48">{body}</svg>"#);
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone();
        img(pic).size(px(48.)).flex_none().into_any_element()
    }
}

/// The badge's shared texts: (name, description, earn, how).
fn text(id: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    TEXTS
        .iter()
        .find(|r| r.0 == id)
        .map(|r| (r.1, r.2, r.3, r.4))
        .unwrap_or(("", "", "", "none"))
}

fn how_label(how: &str) -> String {
    match how {
        "automatic" => t("Automatic"),
        "application" => t("By application"),
        "team" => t("Given by the team"),
        _ => t("Not obtainable"),
    }
    .into_owned()
}

/// A `disc` list: bullets and lines, the bullet 20 px in from the start.
fn bullets(lines: Vec<String>, size: f32, line: f32, gap: f32, color: gpui::Hsla) -> gpui::Div {
    let mut col = v_flex()
        .gap(px(gap))
        .text_size(px(size))
        .line_height(px(line))
        .text_color(color);
    for l in lines {
        col = col.child(
            hrow()
                .items_start()
                .child(
                    div()
                        .w(px(20.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .child("•"),
                )
                .child(start(div().flex_1().min_w_0()).child(crate::ui::dir_text::says(l))),
        );
    }
    col
}

/// `--z-box-*`: radius 16, the card border and background.
fn boxed() -> gpui::Div {
    v_flex()
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .rounded(px(crate::ui::kit::shape::card()))
}

/// `Intl.DateTimeFormat(locale, { dateStyle: "long" })`.
fn long_date(y: i32, m: u32, d: u32) -> String {
    use chrono::Locale as C;
    let Some(date) = chrono::Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).single() else {
        return String::new();
    };
    let (pattern, locale) = match zrzur_i18n::locale().code() {
        "ar" => ("%-d %B %Y", C::ar_SA),
        "de" => ("%-d. %B %Y", C::de_DE),
        "fr" => ("%-d %B %Y", C::fr_FR),
        "es" => ("%-d de %B de %Y", C::es_ES),
        "ru" => ("%-d %B %Y г.", C::ru_RU),
        "zh-Hans" => ("%Y年%-m月%-d日", C::zh_CN),
        _ => ("%-d %B %Y", C::en_GB),
    };
    crate::ui::dir_text::line(date.format_localized(pattern, locale).to_string()).to_string()
}

impl Render for BadgeGuide {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let ar = zrzur_i18n::locale().code() == "ar";

        let section_title = |s: String| {
            start(div())
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(s)
        };

        let head = v_flex()
            .gap(px(8.))
            .child(
                start(div())
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .child(t("Zrzur badges").into_owned()),
            )
            .child(
                start(div())
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .text_color(tok::fg_secondary())
                    .child(crate::ui::dir_text::says(t(
                        "What each badge means and how it is earned.",
                    ))),
            );

        let rules = boxed()
            .gap(px(12.))
            .p(px(24.))
            .child(section_title(t("Rules for every badge").into_owned()))
            .child(bullets(RULES.iter().map(|r| t(r).into_owned()).collect(), 15., if ar { 28. } else { 24. }, 8., tok::fg_primary()))
            .child(
                start(div()).text_size(px(14.)).line_height(px(if ar { 24. } else { 20. })).text_color(tok::fg_secondary()).child(
                    crate::ui::dir_text::says(t("Where a badge is by application, you apply in Settings → Badges when applications are open.")),
                ),
            );

        let mut column = v_flex()
            .w_full()
            .max_w(px(880.))
            .mx_auto()
            .pt(px(40.))
            .px(px(32.))
            .pb(px(64.))
            .gap(px(32.))
            .child(head)
            .child(rules);

        for (sid, title, entries) in SECTIONS {
            let mut list = v_flex().gap(px(12.));
            for (badge, own_name, details) in entries.iter() {
                let (name, description, earn, how) = text(badge);
                let name = if own_name.is_empty() {
                    t(name).into_owned()
                } else {
                    t(own_name).into_owned()
                };
                let mut lines = vec![];
                if !earn.is_empty() {
                    lines.push(t(earn).into_owned());
                }
                lines.extend(details.iter().map(|d| t(d).into_owned()));
                let body = v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        hrow()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(12.))
                            .gap_y(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .max_w_full()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(18.))
                                    .line_height(px(if ar { 28. } else { 24. }))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .min_h(px(24.))
                                    .px(px(8.))
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .rounded(px(999.))
                                    .text_color(tok::fg_secondary())
                                    .bg(tok::bg_raised())
                                    .border_1()
                                    .border_color(tok::card_border())
                                    .child(how_label(how)),
                            ),
                    )
                    .when(!description.is_empty(), |d| {
                        d.child(
                            start(div())
                                .text_size(px(15.))
                                .line_height(px(if ar { 28. } else { 24. }))
                                .child(crate::ui::dir_text::says(t(description))),
                        )
                    })
                    .child(bullets(
                        lines,
                        14.,
                        if ar { 26. } else { 20. },
                        4.,
                        tok::fg_secondary(),
                    ));
                let highlighted = self.open.as_deref() == Some(*badge);
                let mark = self.mark(badge);
                list = list.child(
                    boxed()
                        .id(SharedString::from(format!("badge-guide-{badge}")))
                        .flex_row()
                        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                        .items_start()
                        .gap(px(16.))
                        .py(px(20.))
                        .px(px(24.))
                        .when(highlighted, |d| d.border_color(tok::accent()))
                        .child(
                            div()
                                .size(px(48.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(mark),
                        )
                        .child(body),
                );
            }
            column = column.child(
                v_flex()
                    .id(SharedString::from(format!("badge-guide-{sid}")))
                    .gap(px(12.))
                    .child(section_title(t(title).into_owned()))
                    .child(list),
            );
        }

        column = column.child(
            v_flex()
                .gap(px(4.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(tok::fg_secondary())
                .child(start(div()).child(crate::ui::dir_text::says(t(
                    "Retired badges are not listed here; people who have one keep it.",
                ))))
                .child(
                    start(div()).child(crate::ui::dir_text::says_line(crate::ui::tf(
                        "Criteria last changed on {0}.",
                        &[crate::ui::arg(long_date(2026, 11, 24))],
                    ))),
                ),
        );

        v_flex()
            .size_full()
            .bg(super::super::frame::tok::bg_frame())
            .text_color(tok::fg_primary())
            .child(
                div()
                    .id("badge-guide-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(column),
            )
    }
}

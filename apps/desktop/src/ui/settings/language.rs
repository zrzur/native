//! Language, ported from the web's `settings/user/Language.tsx`
//! (`PickLanguage`: the trigger row and the radio list; `PickDateTime`;
//! the "Contribute a language" row). The seven offered languages are all
//! fully translated, so the list has one group.

use gpui::{Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{Locale, t};

use super::parts::{self, SelectItem, row, section, select, untitled};
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::kit;

pub struct LanguagePage {
    state: Entity<AppState>,
    date: usize,
    time: usize,
}

impl LanguagePage {
    pub fn new(state: Entity<AppState>, _cx: &mut Context<Self>) -> Self {
        Self {
            state,
            date: 0,
            time: 0,
        }
    }
}

/// `LanguageFlag`'s Twemoji flags (CC BY 4.0, the files the web ships in
/// `public/emoji/flags-twemoji-14.0.2`). English is the United Kingdom's
/// flag (Maher, 2026-12-15: the one exception to the no-cross rule).
fn twemoji_flag(l: Locale) -> Option<&'static str> {
    Some(match l {
        Locale::En => include_str!("../../../assets/flags/1f1ec-1f1e7.svg"),
        Locale::De => include_str!("../../../assets/flags/1f1e9-1f1ea.svg"),
        Locale::Fr => include_str!("../../../assets/flags/1f1eb-1f1f7.svg"),
        Locale::Es => include_str!("../../../assets/flags/1f1ea-1f1f8.svg"),
        Locale::Ru => include_str!("../../../assets/flags/1f1f7-1f1fa.svg"),
        Locale::ZhHans => include_str!("../../../assets/flags/1f1e8-1f1f3.svg"),
        Locale::Ar => return None,
    })
}

/// `ArabLeague`: the web's own small drawing of the Arab League's flag.
const ARAB_LEAGUE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 20"><rect width="30" height="20" fill="#007a3d"/><g fill="none" stroke="#fff" stroke-linecap="round"><circle cx="15" cy="9.6" r="4.6" stroke-width="0.9"/><path d="M9.6 6.4c-1.4 2.6-1 5.8 1.4 7.6 1.3 1 2.6 1.4 4 1.4" stroke-width="0.8"/><path d="M20.4 6.4c1.4 2.6 1 5.8-1.4 7.6-1.3 1-2.6 1.4-4 1.4" stroke-width="0.8"/></g><g fill="#fff"><ellipse cx="9.4" cy="8.4" rx="0.5" ry="1" transform="rotate(-20 9.4 8.4)"/><ellipse cx="9.8" cy="11.2" rx="0.5" ry="1" transform="rotate(-50 9.8 11.2)"/><ellipse cx="11.6" cy="13.6" rx="0.5" ry="1" transform="rotate(-70 11.6 13.6)"/><ellipse cx="20.6" cy="8.4" rx="0.5" ry="1" transform="rotate(20 20.6 8.4)"/><ellipse cx="20.2" cy="11.2" rx="0.5" ry="1" transform="rotate(50 20.2 11.2)"/><ellipse cx="18.4" cy="13.6" rx="0.5" ry="1" transform="rotate(70 18.4 13.6)"/><path d="M16.6 6.9a3 3 0 1 0 0 5.4 2.4 2.4 0 1 1 0-5.4Z"/></g></svg>"##;

/// The flag picture of `l`, made once. Twemoji draws its flags 36 wide and
/// 26 high in a 36 square with rounded corners; the web covers its 27x18
/// frame and scales the picture 1.12 so the rounding is cut off. The same
/// crop is done here in the viewBox (32.14 x 21.43 around the centre).
fn flag_image(l: Locale) -> std::sync::Arc<gpui::Image> {
    use std::sync::{Arc, OnceLock};
    static CACHE: OnceLock<Vec<Arc<gpui::Image>>> = OnceLock::new();
    let all = CACHE.get_or_init(|| {
        Locale::ALL
            .iter()
            .map(|&l| {
                let svg = match twemoji_flag(l) {
                    Some(s) => s.replacen(
                        r#"viewBox="0 0 36 36""#,
                        r#"viewBox="1.93 7.29 32.14 21.43" preserveAspectRatio="xMidYMid slice""#,
                        1,
                    ),
                    None => ARAB_LEAGUE.to_owned(),
                };
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Svg,
                    svg.into_bytes(),
                ))
            })
            .collect()
    });
    all[Locale::ALL.iter().position(|&x| x == l).unwrap_or(0)].clone()
}

/// `LanguageFlag`: 27x18, radius 4, a 12 % white hairline over the edge.
fn marker(_p: &crate::theme::Palette, l: Locale) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .relative()
        .w(px(27.))
        .h(px(18.))
        .rounded(px(4.))
        .overflow_hidden()
        .child(
            gpui::img(flag_image(l))
                .absolute()
                .inset_0()
                .size_full()
                .rounded(px(4.)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(4.))
                .border_1()
                .border_color(gpui::hsla(0., 0., 1., 0.12)),
        )
}

impl Render for LanguagePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let current = zrzur_i18n::locale();
        // `PickLanguage` (lane controls): the app's one select, 52 high, the
        // flag before the name; the list opens over the page like every
        // dropdown (it was an expanding box with "Close").
        let st = self.state.clone();
        let mut options = vec![kit::SelectOption::header(t("Fully translated"))];
        options.extend(Locale::ALL.iter().map(|&l| {
            kit::SelectOption::new(l.code(), l.native_name())
                .leading(move |cx| marker(&colors(cx), l).into_any_element())
        }));
        let picker = kit::Select::new("lang-picker", Some(current.code()), options)
            .min_h(52.)
            .on_change(move |code, _, cx| {
                if let Some(l) = Locale::ALL.iter().copied().find(|l| l.code() == &*code) {
                    st.update(cx, |s, cx| s.set_language(l, cx));
                }
            });

        let lang = untitled()
            .description(t("Untranslated text falls back to English."))
            .child(picker);

        // `PickDateTime`
        let dates = [
            t("Default").into_owned(),
            format!("{} (DD/MM/YYYY)", t("Day first")),
            format!("{} (MM/DD/YYYY)", t("Month first")),
            format!("{} (YYYY-MM-DD)", t("ISO 8601")),
        ];
        let times = [
            t("Default").into_owned(),
            format!("13:00 · {}", t("24-hour")),
            format!("1:00 PM · {}", t("12-hour")),
        ];
        let page = cx.entity();
        let page2 = cx.entity();
        let d_value = dates[self.date].clone();
        let t_value = times[self.time].clone();
        let dt = section(t("Date and time"))
            .row(
                row("lang-date", t("Date format"))
                    .icon(L::Calendar)
                    .control(select(
                        &p,
                        "lang-date-s",
                        d_value,
                        240.,
                        move |mut menu, _, _| {
                            for (i, label) in dates.iter().enumerate() {
                                let page = page.clone();
                                menu = menu.item(SelectItem::new(label.clone()).on_click(
                                    move |_, _, cx| {
                                        page.update(cx, |this, cx| {
                                            this.date = i;
                                            cx.notify();
                                        })
                                    },
                                ));
                            }
                            menu
                        },
                    )),
            )
            .row(
                row("lang-time", t("Time format"))
                    .icon(L::Clock)
                    .control(select(
                        &p,
                        "lang-time-s",
                        t_value,
                        240.,
                        move |mut menu, _, _| {
                            for (i, label) in times.iter().enumerate() {
                                let page = page2.clone();
                                menu = menu.item(SelectItem::new(label.clone()).on_click(
                                    move |_, _, cx| {
                                        page.update(cx, |this, cx| {
                                            this.time = i;
                                            cx.notify();
                                        })
                                    },
                                ));
                            }
                            menu
                        },
                    )),
            );

        let contribute = untitled().row(
            row("lang-contribute", t("Contribute a language"))
                .icon(L::Languages)
                .description(t("Help translate Zrzur into an existing or new language"))
                .navigational()
                .control(
                    Icon::new(L::SquareArrowOutUpRight)
                        .size(px(16.))
                        .text_color(parts::icon_muted()),
                )
                .on_click(|_, cx| cx.open_url("https://zrzur.com/translate")),
        );

        parts::page()
            .child(lang.render(&p))
            .child(dt.render(&p))
            .child(contribute.render(&p))
    }
}

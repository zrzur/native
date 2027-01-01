//! (lane setx) `ui/components/design/BirthMonthField.tsx` with
//! `birthMonth.ts` (`yearDigits`, `birthDateProblem`), and the editing part
//! of `settings/user/account/AgeSettings.tsx`: month and year of birth
//! (never the day), the month from a list in the app's language, the year
//! typed as four digits (Arabic-Indic digits are read too). With the month
//! focused, letters pick a month by name (type-ahead, `matchMonth`) and
//! the arrow keys, Home and End move it. Nothing here
//! checks the minimum age: the server decides that.
//!
//! [`open_age_dialog`] is what Account → "Month and year of birth" →
//! Change and the mature-content gate's "Add month and year of birth" open
//! (`PATCH /auth/account/age`).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::rc::Rc;

use chrono::Datelike;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use serde_json::json;
use zrzur_i18n::t;

use super::parts::{self, hrow};
use super::setx_kit::start;
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

/// `OLDEST_AGE`
const OLDEST_AGE: i32 = 120;

/// `yearDigits`: Arabic-Indic and Persian digits read as 0-9, the rest
/// dropped, at most four.
pub fn year_digits(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '\u{0660}'..='\u{0669}' => char::from_digit(c as u32 - 0x0660, 10),
            '\u{06F0}'..='\u{06F9}' => char::from_digit(c as u32 - 0x06F0, 10),
            _ => None,
        })
        .take(4)
        .collect()
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    Format,
    Range,
}

/// `birthDateProblem`: the server's rules, 4 digits, not in the future,
/// not too old.
pub fn birth_date_problem(year: &str, month: u32, now: chrono::NaiveDate) -> Option<Problem> {
    if year.is_empty() {
        return None;
    }
    if year.len() != 4 || !year.bytes().all(|b| b.is_ascii_digit()) {
        return Some(Problem::Format);
    }
    let value: i32 = year.parse().ok()?;
    let this_year = now.year();
    (value > this_year
        || this_year - value > OLDEST_AGE
        || (value == this_year && month > now.month()))
    .then_some(Problem::Range)
}

/// The month's name in the app's language (`month: "long"`).
pub fn month_name(month: u32) -> String {
    use zrzur_i18n::Locale as L;
    // alone, not after a day: chrono's Russian names are "декабря"
    if matches!(zrzur_i18n::locale(), L::Ru) {
        const RU: [&str; 12] = [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ];
        return RU[month.clamp(1, 12) as usize - 1].to_owned();
    }
    let locale = match zrzur_i18n::locale() {
        L::Ar => chrono::Locale::ar_SA,
        L::De => chrono::Locale::de_DE,
        L::Fr => chrono::Locale::fr_FR,
        L::Es => chrono::Locale::es_ES,
        L::Ru => chrono::Locale::ru_RU,
        L::ZhHans => chrono::Locale::zh_CN,
        _ => chrono::Locale::en_GB,
    };
    chrono::NaiveDate::from_ymd_opt(2000, month.clamp(1, 12), 1)
        .map(|d| d.format_localized("%B", locale).to_string())
        .unwrap_or_default()
}

/// `matchMonth`: the month (0-11) whose name starts with what was typed;
/// a new search starts after `current`, a longer one includes it, and one
/// letter typed again and again steps through the months with it.
pub fn match_month(names: &[String], typed: &str, current: usize) -> Option<usize> {
    let lower: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let chars: Vec<char> = typed.chars().collect();
    let repeat = chars.len() > 1 && chars.iter().all(|c| *c == chars[0]);
    let needle: String = if repeat {
        chars[0].to_string()
    } else {
        typed.to_owned()
    };
    let first = if repeat || chars.len() == 1 { 1 } else { 0 };
    (first..=12)
        .map(|step| (current + step) % 12)
        .find(|i| lower[*i].starts_with(&needle))
}

/// `toBirthMonth`
pub fn to_birth_month(year: i32, month: u32) -> String {
    format!("{year:04}-{month:02}")
}

/// `fromBirthMonth`
pub fn from_birth_month(value: &str) -> Option<(i32, u32)> {
    let (y, m) = value.split_once('-')?;
    Some((y.parse().ok()?, m.parse().ok()?))
}

/// `BirthMonthField`: the month list and the year.
pub struct BirthMonthField {
    month: u32,
    year: Entity<InputState>,
    disabled: bool,
    focus: FocusHandle,
    /// type-ahead: the letters so far and when the last came (600 ms)
    typed: String,
    typed_at: Instant,
}

impl BirthMonthField {
    pub fn new(month: u32, year: i32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let year = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("1994");
            if year > 0 {
                s.set_value(year.to_string(), window, cx);
            }
            s
        });
        cx.subscribe_in(&year, window, |_, input, ev: &InputEvent, window, cx| {
            if let InputEvent::Change = ev {
                let now = input.read(cx).value().to_string();
                let clean = year_digits(&now);
                if clean != now {
                    input.update(cx, |s, cx| s.set_value(clean, window, cx));
                }
            }
            cx.notify();
        })
        .detach();
        Self {
            month,
            year,
            disabled: false,
            focus: cx.focus_handle(),
            typed: String::new(),
            typed_at: Instant::now(),
        }
    }

    /// `onKeyDown` on the month (the list closed).
    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let k = &ev.keystroke;
        let current = if self.month == 0 {
            0
        } else {
            self.month as usize - 1
        };
        let next = match k.key.as_str() {
            "down" => Some(if self.month == 0 {
                0
            } else {
                (current + 1).min(11)
            }),
            "up" => Some(current.saturating_sub(1)),
            "home" => Some(0),
            "end" => Some(11),
            "pagedown" => Some((current + 4).min(11)),
            "pageup" => Some(current.saturating_sub(4)),
            _ => {
                let m = &k.modifiers;
                match k
                    .key_char
                    .as_deref()
                    .filter(|c| c.chars().count() == 1 && !m.control && !m.alt && !m.platform)
                {
                    Some(c) => {
                        if self.typed_at.elapsed() > Duration::from_millis(600) {
                            self.typed.clear();
                        }
                        self.typed_at = Instant::now();
                        self.typed.push_str(&c.to_lowercase());
                        let names: Vec<String> = (1..=12).map(month_name).collect();
                        match_month(&names, &self.typed, current)
                    }
                    None => None,
                }
            }
        };
        if let Some(i) = next {
            self.month = i as u32 + 1;
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub fn set_disabled(&mut self, on: bool) {
        self.disabled = on;
    }

    /// (month, year): 0 means not chosen (or not a full year).
    pub fn value(&self, cx: &App) -> (u32, i32) {
        let y = self.year.read(cx).value().to_string();
        let year = if y.len() == 4 {
            y.parse().unwrap_or(0)
        } else {
            0
        };
        (self.month, year)
    }

    pub fn problem(&self, cx: &App) -> Option<Problem> {
        birth_date_problem(
            &self.year.read(cx).value(),
            self.month,
            chrono::Local::now().date_naive(),
        )
    }
}

impl Render for BirthMonthField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let shown = if self.month == 0 {
            t("Month").into_owned()
        } else {
            month_name(self.month)
        };
        let chosen = self.month;
        let month: AnyElement = if self.disabled {
            div()
                .opacity(0.5)
                .child(parts::select(&p, "birth-month", shown, 200., |m, _, _| m))
                .into_any_element()
        } else {
            parts::select(&p, "birth-month", shown, 200., move |mut menu, _, _| {
                for m in 1..=12u32 {
                    let me = me.clone();
                    menu = menu.item(
                        SelectItem::new(month_name(m))
                            .checked(chosen == m)
                            .on_click(move |_, _, cx| {
                                me.update(cx, |this, cx| {
                                    this.month = m;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
        };
        let problem = self.problem(cx).map(|pr| match pr {
            Problem::Format => t("Enter the year with 4 digits, for example 1994."),
            Problem::Range => t("Check the month and year of birth."),
        });
        // (lane inputs) the app's one field look; a year reads left to right
        let year = crate::ui::kit::text_field::field_box(
            "birth-year",
            &self.year,
            crate::ui::kit::text_field::FieldLook::default()
                .invalid(problem.is_some())
                .disabled(self.disabled),
            true,
            window,
            cx,
        )
        .w(px(120.))
        .min_h(px(40.))
        .rounded(px(crate::ui::kit::text_field::field_radius(40.)));
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                hrow()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .id("birth-month-box")
                            .track_focus(&self.focus)
                            .rounded(px(10.))
                            .when(self.focus.is_focused(window), |d| {
                                d.border_1().border_color(p.accent)
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.focus.clone().focus(window, cx);
                                    cx.notify();
                                }),
                            )
                            .on_key_down(
                                cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)),
                            )
                            .child(month),
                    )
                    .child(year),
            )
            .when_some(problem, |d, pr| {
                d.child(start(div().text_size(px(13.)).text_color(p.danger)).child(pr.into_owned()))
            })
    }
}

/// The age dialog (`AgeSettings` editing): the field, the current password
/// when a month is already stored, Save.
pub struct AgeDialog {
    state: Entity<AppState>,
    field: Entity<BirthMonthField>,
    password: Entity<InputState>,
    has_birth: bool,
    busy: bool,
    error: Option<String>,
    changed: Rc<dyn Fn(Option<String>, &mut App)>,
}

/// Opens the dialog. `current`: the stored `YYYY-MM`, if any; `changed`
/// gets the saved value.
pub fn open_age_dialog(
    state: &Entity<AppState>,
    current: Option<String>,
    changed: Rc<dyn Fn(Option<String>, &mut App)>,
    window: &mut Window,
    cx: &mut App,
) {
    let (year, month) = current
        .as_deref()
        .and_then(from_birth_month)
        .unwrap_or((0, 0));
    let state = state.clone();
    let view = cx.new(|cx| {
        let field = cx.new(|cx| BirthMonthField::new(month, year, window, cx));
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        cx.subscribe(&password, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        AgeDialog {
            state,
            field,
            password,
            has_birth: current.is_some(),
            busy: false,
            error: None,
            changed,
        }
    });
    frame::open(window, cx, Size::Md, false, view);
}

/// What the mature-content gate's "Add month and year of birth" opens;
/// after saving, the age is loaded again so the gate opens.
pub fn set_gate_prompt(state: &Entity<AppState>, cx: &mut App) {
    let state = state.clone();
    crate::ui::gates::set_age_prompt(cx, move |window, cx| {
        let st = state.clone();
        let changed: Rc<dyn Fn(Option<String>, &mut App)> =
            Rc::new(move |_, cx| crate::ui::gates::refresh_age(&st, cx));
        open_age_dialog(&state, None, changed, window, cx);
    });
}

impl AgeDialog {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (month, year) = self.field.read(cx).value(cx);
        if month == 0 || year == 0 || self.busy {
            return;
        }
        let value = to_birth_month(year, month);
        let password = self.password.read(cx).value().to_string();
        let mut body = json!({ "birth_month": value });
        if !password.is_empty() {
            body["current_password"] = json!(password);
        }
        self.busy = true;
        self.error = None;
        self.field.update(cx, |f, _| f.set_disabled(true));
        crate::ui::modals::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.set_account_age(&body).await },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                this.field.update(cx, |f, _| f.set_disabled(false));
                match r {
                    Ok(_) => {
                        (this.changed)(Some(value.clone()), cx);
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}

impl Render for AgeDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let (month, year) = self.field.read(cx).value(cx);
        let bad = self.field.read(cx).problem(cx).is_some();
        let need_password = self.has_birth && self.password.read(cx).value().is_empty();
        let ok = !self.busy && month != 0 && year != 0 && !bad && !need_password;
        let w = cx.entity().downgrade();
        let mut body = v_flex()
            .w_full()
            .gap(px(16.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    
                    .child(self.field.clone())
                    .child(
                        start(div().text_size(px(12.)).line_height(px(16.)).text_color(p.fg_muted))
                            .child(crate::ui::dir_text::says(t("Younger any time; older only once, within your age group. Anything else: privacy@zrzur.com."))),
                    ),
            );
        if self.has_birth {
            body = body.child(
                crate::ui::modals::kit::field("age-password", &self.password)
                    .label(t("Current password").into_owned())
                    .password()
                    .disabled(self.busy)
                    .render(window, cx),
            );
        }
        Frame::new("age-dialog")
            .title(t("Month and year of birth").into_owned())
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(t("Save").into_owned())
                    .disabled(!ok)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = w.update(cx, |this, cx| this.save(window, cx));
                    }),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_and_problems() {
        assert_eq!(year_digits("١٩٩٤"), "1994");
        assert_eq!(year_digits("19a945"), "1994");
        let now = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        assert_eq!(birth_date_problem("", 0, now), None);
        assert_eq!(birth_date_problem("199", 1, now), Some(Problem::Format));
        assert_eq!(birth_date_problem("2026", 7, now), Some(Problem::Range));
        assert_eq!(birth_date_problem("1900", 1, now), Some(Problem::Range));
        assert_eq!(birth_date_problem("1994", 3, now), None);
        assert_eq!(from_birth_month("1994-03"), Some((1994, 3)));
        assert_eq!(to_birth_month(1994, 3), "1994-03");
        let names: Vec<String> = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(match_month(&names, "j", 0), Some(5));
        assert_eq!(match_month(&names, "jj", 5), Some(6));
        assert_eq!(match_month(&names, "ma", 0), Some(2));
        assert_eq!(match_month(&names, "x", 0), None);
    }
}

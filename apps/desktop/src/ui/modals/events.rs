//! Calendar and server event dialogs (lane dlgmsg), ported one to one from
//! `components/modal/modals/`:
//!
//! | web                         | here                               |
//! |-----------------------------|------------------------------------|
//! | `CalendarEntry.tsx`         | [`open_calendar_entry`]            |
//! | `ServerEventEditor.tsx`     | [`open_server_event_editor`]       |
//! | `design/DateTimeField.tsx`  | [`date_time_field`] + [`DatePick`] |
//! | `events/MemberPicker.tsx`   | [`MemberPicker`]                   |
//! | `events/eventCovers.tsx`    | [`cover_svg`], [`drawn_cover`]     |

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{
    DateTime, Datelike, Local, NaiveDate, SecondsFormat, TimeZone, Timelike, Utc, Weekday,
};
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, Focusable, FontWeight, Image,
    ImageFormat, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, WeakEntity, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Map, Value, json};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can, has, server_permissions};
use zrzur_i18n::{t, t_ctx};

use super::community::act;
use super::event_parts;
use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

/// chrono's locale for the app's language.
pub fn chrono_locale() -> chrono::Locale {
    use chrono::Locale as L;
    match zrzur_i18n::locale().code() {
        "ar" => L::ar_SA,
        "de" => L::de_DE,
        "fr" => L::fr_FR,
        "es" => L::es_ES,
        "ru" => L::ru_RU,
        "zh-Hans" => L::zh_CN,
        _ => L::en_US,
    }
}

fn iso(d: DateTime<Local>) -> String {
    d.with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_time(s: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Local))
}

fn js<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn fmt(d: DateTime<Local>, pattern: &str) -> String {
    let pattern = crate::ui::time::intl_pattern(pattern);
    crate::ui::dir_text::line(crate::ui::time::intl_tidy(
        d.format_localized(&pattern, chrono_locale())
            .to_string()
            .trim()
            .to_owned(),
    ))
    .to_string()
}

fn noon(d: NaiveDate) -> Option<DateTime<Local>> {
    Local
        .from_local_datetime(&d.and_hms_opt(12, 0, 0)?)
        .earliest()
}

/// Text aligned to the start side.
fn start(d: gpui::Div) -> gpui::Div {
    if is_rtl() { d.text_right() } else { d }
}

/// `TextField` with `rows`: the label row with its counter, the text box
/// (at least 72 high) and the helper under it, as `kit::field` draws it.
fn textarea_field(
    id: &'static str,
    state: &Entity<TextareaState>,
    label: String,
    max: usize,
    helper: Option<String>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let p = colors(cx);
    let st = state.read(cx);
    let len = st.value().chars().count();
    let field = crate::ui::kit::text_field::textarea_field(
        id,
        state,
        crate::ui::kit::text_field::FieldLook::default(),
        window,
        cx,
    );
    event_parts::text_part(&p, label, false, (len, max), field, None)
        .when_some(helper, |d, h| d.child(frame::helper(&p, h)))
        .into_any_element()
}

// ------------------------------------------------------- date and time

/// `TIME_STEP`: the time list is quarter hours.
const TIME_STEP: u32 = 15;

/// `weekStartFor`: Saturday in Arabic, Sunday in English and Chinese,
/// Monday elsewhere.
fn week_start() -> Weekday {
    match zrzur_i18n::locale().code() {
        "ar" => Weekday::Sat,
        "en" | "zh-Hans" => Weekday::Sun,
        _ => Weekday::Mon,
    }
}

/// `atMinutes`: that day at that many minutes after midnight, here.
fn at_minutes(day: NaiveDate, minutes: u32) -> DateTime<Local> {
    let naive = day
        .and_hms_opt(minutes / 60 % 24, minutes % 60, 0)
        .unwrap_or_default();
    Local
        .from_local_datetime(&naive)
        .earliest()
        // a clock change skipped this time: the hour after it
        .or_else(|| {
            Local
                .from_local_datetime(&(naive + chrono::Duration::hours(1)))
                .earliest()
        })
        .unwrap_or_else(Local::now)
}

fn minutes_of(d: DateTime<Local>) -> u32 {
    d.hour() * 60 + d.minute()
}

/// `roundUp`: the next whole step (the time itself when it is one).
fn round_up(d: DateTime<Local>, step: u32) -> DateTime<Local> {
    let exact = d.second() == 0 && d.nanosecond() == 0;
    let minutes = minutes_of(d) + if exact { 0 } else { 1 };
    let next = minutes.div_ceil(step) * step;
    if next >= 24 * 60 {
        at_minutes(d.date_naive() + chrono::Duration::days(1), next - 24 * 60)
    } else {
        at_minutes(d.date_naive(), next)
    }
}

/// The calendar of a [`date_time_field`]: open or not, and the month on
/// screen. The owning view keeps one per field.
#[derive(Clone, Copy)]
pub struct DatePick {
    pub open: bool,
    pub cursor: NaiveDate,
    /// closed by a press beside it: when that press was on the field's own
    /// button, it does not open it again
    shut: Option<std::time::Instant>,
}

impl DatePick {
    pub fn new(value: Option<DateTime<Local>>) -> Self {
        Self {
            open: false,
            shut: None,
            cursor: value
                .map(|d| d.date_naive())
                .unwrap_or_else(|| Local::now().date_naive()),
        }
    }
}

fn add_months(d: NaiveDate, months: i32) -> NaiveDate {
    let total = d.year() * 12 + d.month0() as i32 + months;
    NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
}

/// `monthGrid`: six full weeks from the week start, so the grid never
/// changes height.
fn month_grid(cursor: NaiveDate) -> Vec<NaiveDate> {
    let first = cursor.with_day(1).unwrap_or(cursor);
    let offset =
        (first.weekday().num_days_from_sunday() + 7 - week_start().num_days_from_sunday()) % 7;
    let start = first - chrono::Duration::days(offset as i64);
    (0..42).map(|i| start + chrono::Duration::days(i)).collect()
}

/// The zone line: "GMT+1 · Europe/Vienna".
fn zone_label(at: DateTime<Local>) -> String {
    let secs = at.offset().local_minus_utc();
    let sign = if secs < 0 { '-' } else { '+' };
    let (h, m) = (secs.abs() / 3600, secs.abs() % 3600 / 60);
    let abbr = match (h, m) {
        (0, 0) => "GMT".to_owned(),
        (h, 0) => format!("GMT{sign}{h}"),
        (h, m) => format!("GMT{sign}{h}:{m:02}"),
    };
    match iana_time_zone::get_timezone() {
        Ok(id) => format!("{abbr} · {id}"),
        Err(_) => abbr,
    }
}

/// What a [`date_time_field`] shows.
pub struct DateFieldProps {
    pub id: &'static str,
    pub label: String,
    pub value: Option<DateTime<Local>>,
    pub min: Option<DateTime<Local>>,
    pub disabled: bool,
    pub helper: Option<String>,
    pub error: Option<String>,
    pub pick: DatePick,
}

/// `DateTimeField`: a day button with its own calendar and a list of
/// quarter hours, the time zone named under them. No system date picker:
/// it reads dates in the wrong order in Arabic. `pick` finds the field's
/// [`DatePick`] in the view; `on_change` takes the new moment.
pub fn date_time_field<V: 'static>(
    p: &Palette,
    props: DateFieldProps,
    me: WeakEntity<V>,
    pick: fn(&mut V) -> &mut DatePick,
    on_change: fn(&mut V, DateTime<Local>, &mut Window, &mut Context<V>),
) -> AnyElement {
    date_time_look(p, props, When::Plain, me, pick, on_change)
}

/// [`date_time_field`] in a creation card: the large name over the day and
/// the time, two fields of the same width. The time zone is said once, under
/// the field that asks for it (`zone`).
pub fn date_time_card<V: 'static>(
    p: &Palette,
    props: DateFieldProps,
    zone: bool,
    me: WeakEntity<V>,
    pick: fn(&mut V) -> &mut DatePick,
    on_change: fn(&mut V, DateTime<Local>, &mut Window, &mut Context<V>),
) -> AnyElement {
    date_time_look(p, props, When::Card { zone }, me, pick, on_change)
}

/// A time beside its day: half of the row, less in a narrow window, where
/// the day needs the room for its name.
fn time_width() -> f32 {
    if event_parts::tight() {
        104.
    } else {
        event_parts::HALF
    }
}

/// How a day and its time stand together.
enum When {
    Plain,
    Card {
        zone: bool,
    },
    /// Two fields with their own names
    Halves(String, String),
}

/// [`date_time_field`] as the steps of an event show it: the day and the
/// time are two fields with their own names (`halves`), 40 high.
fn date_time_look<V: 'static>(
    p: &Palette,
    props: DateFieldProps,
    look: When,
    me: WeakEntity<V>,
    pick: fn(&mut V) -> &mut DatePick,
    on_change: fn(&mut V, DateTime<Local>, &mut Window, &mut Context<V>),
) -> AnyElement {
    let split = !matches!(look, When::Plain);
    let zone = match &look {
        When::Plain => true,
        When::Card { zone } => *zone,
        // side by side the zone is said once, under the start
        When::Halves(..) => props.id != "server-event-end",
    };
    let id = props.id;
    let value = props.value;
    let min = props.min;
    let disabled = props.disabled;
    let state = props.pick;
    let field_hover = parts::field_border_hover();

    // the day button (44 high, field style, calendar icon)
    let day_label = match value {
        Some(d) => fmt(d, "%a, %-d %b %Y"),
        None => t("Choose a day").into_owned(),
    };
    let toggle = {
        let me = me.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |v, cx| {
                let pk = pick(v);
                if pk.open {
                    pk.open = false;
                } else if pk
                    .shut
                    .take()
                    .is_none_or(|at| at.elapsed() > Duration::from_millis(400))
                {
                    pk.open = true;
                    pk.cursor = value
                        .or(min)
                        .map(|d| d.date_naive())
                        .unwrap_or_else(|| Local::now().date_naive());
                }
                cx.notify();
            });
        }
    };
    let day_button = hrow()
        .id(SharedString::from(format!("{id}-day")))
        .flex_1()
        .min_w_0()
        .h(px(if split { 40. } else { 44. }))
        .px(px(if split { 12. } else { 14. }))
        .gap(px(10.))
        .items_center()
        .rounded(px(crate::ui::kit::shape::field()))
        .bg(p.field)
        .border_1()
        .border_color(if state.open {
            p.accent
        } else {
            parts::field_border()
        })
        .text_size(px(15.))
        .text_color(if value.is_some() {
            p.fg_primary
        } else {
            p.fg_muted
        })
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |d| d.border_color(field_hover))
                .on_click(toggle)
        })
        .when(!split, |d| {
            d.child(
                Icon::new(L::Calendar)
                    .size(px(18.))
                    .text_color(p.fg_secondary),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(crate::ui::dir_text::name_one(day_label)),
        )
        .when(split, |d| {
            d.child(
                Icon::new(L::Calendar)
                    .size(px(18.))
                    .text_color(p.fg_secondary),
            )
        });

    // the time list: every quarter hour, and the value's own time if it is
    // off them (an older event), so it is shown and kept
    let own = value.map(minutes_of);
    let mut slots: Vec<u32> = (0..24 * 60 / TIME_STEP).map(|i| i * TIME_STEP).collect();
    if let Some(m) = own
        && !slots.contains(&m)
    {
        slots.push(m);
        slots.sort_unstable();
    }
    let time_label = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
    let current = own.map(time_label).unwrap_or_default();
    let base = value.or(min);
    let time = {
        let me = me.clone();
        let menu = move |menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
            let mut menu = menu.scrollable(true).max_h(px(288.));
            for m in slots.iter().copied() {
                let me = me.clone();
                menu = menu.item(
                    SelectItem::new(time_label(m))
                        .checked(own == Some(m))
                        .on_click(move |_, window, cx| {
                            let day = base
                                .map(|d| d.date_naive())
                                .unwrap_or_else(|| Local::now().date_naive());
                            let _ = me.update(cx, |v, cx| {
                                on_change(v, at_minutes(day, m), window, cx);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        };
        div()
            .flex_none()
            .when(disabled, |d| d.opacity(0.5))
            .child(parts::select(
                p,
                SharedString::from(format!("{id}-time")),
                current,
                if split && !event_parts::tight() {
                    event_parts::HALF
                } else {
                    104.
                },
                menu,
            ))
    };

    // in a card the calendar hangs under the day, over what follows: opening
    // it does not push the rest of the step out of sight
    let hanging = (split && state.open && !disabled).then(|| {
        let under = if matches!(look, When::Halves(..)) {
            28. + 44.
        } else {
            44.
        };
        let away = me.clone();
        let days = calendar(p, id, state.cursor, value, min, me.clone(), pick, on_change);
        event_parts::hanging(
            under,
            div()
                .id(SharedString::from(format!("{id}-days")))
                .on_mouse_down_out(move |_, _, cx| {
                    let _ = away.update(cx, |v, cx| {
                        let pk = pick(v);
                        pk.open = false;
                        pk.shut = Some(std::time::Instant::now());
                        cx.notify();
                    });
                })
                .child(days),
        )
    });
    let mut col = v_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .map(|d| match look {
            When::Halves(day, at) => d.child(
                hrow()
                    .relative()
                    .w_full()
                    .gap(px(16.))
                    .items_start()
                    .child(
                        event_parts::labelled(p, day, true, hrow().w_full().child(day_button))
                            .flex_1(),
                    )
                    .child(
                        event_parts::labelled(p, at, true, time)
                            .w(px(time_width()))
                            .flex_none(),
                    )
                    .children(hanging),
            ),
            When::Card { .. } => d.child(event_parts::label(p, props.label, false)).child(
                hrow()
                    .relative()
                    .w_full()
                    .gap(px(16.))
                    .items_center()
                    .child(day_button)
                    .child(div().w(px(time_width())).flex_none().child(time))
                    .children(hanging),
            ),
            When::Plain => d
                .child(
                    start(div())
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(FontWeight(650.))
                        .text_color(p.fg_muted)
                        .child(props.label),
                )
                .child(
                    hrow()
                        .w_full()
                        .gap(px(8.))
                        .items_center()
                        .child(day_button)
                        .child(time),
                ),
        })
        .when(zone, |d| {
            d.child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(p.fg_muted)
                    .child(Icon::new(L::Globe).size(px(14.)))
                    .child(zone_label(value.unwrap_or_else(Local::now))),
            )
        });

    if !split && state.open && !disabled {
        col = col.child(calendar(
            p,
            id,
            state.cursor,
            value,
            min,
            me,
            pick,
            on_change,
        ));
    }
    if let Some(e) = props.error {
        col = col.child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.error)
                .child(e),
        );
    } else if let Some(h) = props.helper {
        col = col.child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.fg_muted)
                .child(h),
        );
    }
    col.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn calendar<V: 'static>(
    p: &Palette,
    id: &'static str,
    cursor: NaiveDate,
    value: Option<DateTime<Local>>,
    min: Option<DateTime<Local>>,
    me: WeakEntity<V>,
    pick: fn(&mut V) -> &mut DatePick,
    on_change: fn(&mut V, DateTime<Local>, &mut Window, &mut Context<V>),
) -> AnyElement {
    let days = month_grid(cursor);
    let today = Local::now().date_naive();
    let chosen = value.map(|d| d.date_naive());
    let min_day = min.map(|d| d.date_naive());
    let hover = p.hover;
    let nav = |key: &str, icon: L, step: i32| {
        let me = me.clone();
        div()
            .id(SharedString::from(format!("{id}-{key}")))
            .flex_none()
            .size(px(36.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(p.fg_secondary)
            .hover(move |d| d.bg(hover))
            .on_click(move |_, _, cx| {
                let _ = me.update(cx, |v, cx| {
                    let pk = pick(v);
                    pk.cursor = add_months(pk.cursor, step);
                    cx.notify();
                });
            })
            .child(Icon::new(icon).size(px(18.)))
    };
    // the arrows point the way the months go on the reading side
    let (back, forward) = if is_rtl() {
        (L::ChevronRight, L::ChevronLeft)
    } else {
        (L::ChevronLeft, L::ChevronRight)
    };
    let month_title = noon(cursor)
        .map(|d| crate::ui::time::month_title(d.year(), d.month()))
        .unwrap_or_default();
    let mut grid = v_flex()
        .w_full()
        .gap(px(2.))
        .child(hrow().w_full().children(days[..7].iter().map(|d| {
            div()
                .flex_1()
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .child(noon(*d).map(|d| fmt(d, "%a")).unwrap_or_default())
        })));
    for week in days.chunks(7) {
        let mut line = hrow().w_full().gap(px(2.));
        for day in week.iter().copied() {
            let outside = day.month() != cursor.month();
            let selected = chosen == Some(day);
            let early = min_day.is_some_and(|m| day < m);
            let me = me.clone();
            let accent = p.accent;
            line = line.child(
                div()
                    .id(SharedString::from(format!("{id}-d-{day}")))
                    .flex_1()
                    .h(px(36.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .text_color(if selected {
                        gpui::white()
                    } else if outside {
                        p.fg_muted
                    } else {
                        p.fg_primary
                    })
                    .when(day == today && !selected, |d| {
                        d.border_1().border_color(accent.opacity(0.7))
                    })
                    .when(selected, |d| d.bg(accent).font_weight(FontWeight::SEMIBOLD))
                    .when(early, |d| d.opacity(0.35))
                    .when(!early && !selected, |d| {
                        d.cursor_pointer().hover(move |d| d.bg(hover))
                    })
                    .when(!early, |d| {
                        d.on_click(move |_, window, cx| {
                            let minutes = value.map(minutes_of).unwrap_or(18 * 60);
                            let _ = me.update(cx, |v, cx| {
                                on_change(v, at_minutes(day, minutes), window, cx);
                                pick(v).open = false;
                                cx.notify();
                            });
                        })
                    })
                    .child(day.day().to_string()),
            );
        }
        grid = grid.child(line);
    }
    v_flex()
        .w_full()
        .p(px(12.))
        .gap(px(8.))
        .rounded(px(14.))
        .bg(p.card)
        .border_1()
        .border_color(parts::card_border())
        .child(
            hrow()
                .w_full()
                .items_center()
                .justify_between()
                .child(nav("prev", back, -1))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(month_title),
                )
                .child(nav("next", forward, 1)),
        )
        .child(grid)
        .into_any_element()
}

// ---------------------------------------------------------------- covers

/// `COVER_KINDS`: the ready covers, in the editor's order.
pub const COVER_KINDS: [&str; 5] = ["cup", "pad", "pen", "book", "shield"];

const COVER_W: u32 = 640;
const COVER_H: u32 = 360;

/// ground, pattern line, figure
const COVER_COLOURS: [(&str, &str, &str); 5] = [
    ("#1E2C58", "#2F4284", "#8DB4FF"),
    ("#1B3F3B", "#2A5F58", "#79E0BD"),
    ("#452039", "#6A3257", "#FFADD4"),
    ("#473318", "#6B4E25", "#FFD66B"),
    ("#2A2D44", "#40445F", "#B4B9CC"),
];

const COVER_FIGURES: [&str; 5] = [
    "M-40-52h80v32a40 40 0 0 1-80 0zM-40-42h-18a20 20 0 0 0 20 32M40-42h18a20 20 0 0 1-20 32M0 20v26M-26 56h52",
    "M-58-28H58a26 26 0 0 1 26 26v12a24 24 0 0 1-43 14L32 14h-64l-9 10a24 24 0 0 1-43-14V-2a26 26 0 0 1 26-26ZM-42-14v22M-53-3h22M32-12h4M48 2h4",
    "M-14 56-30-8 0-56 30-8 14 56ZM0-56v48M-8 2a8 8 0 1 0 16 0a8 8 0 1 0-16 0",
    "M0-40c-16-10-40-10-56-4v80c16-6 40-6 56 4 16-10 40-10 56-4v-80c-16-6-40-6-56 4ZM0-40v84",
    "M0-56 50-38v36c0 30-22 48-50 60-28-12-50-30-50-60v-36ZM-20 0l14 14 26-28",
];

/// A calendar leaf: the figure of an event whose organiser chose no cover.
const PLAIN: &str = "M-46-34h92v84h-92ZM-46-8h92M-22-50v28M22-50v28M-22 18h12M10 18h12";

fn cover_pattern(kind: usize) -> String {
    let (w, h) = (COVER_W as i32, COVER_H as i32);
    let mut s = String::new();
    match kind {
        0 => {
            for k in 0..13 {
                let (a, b) = (k * 80 - 240, k * 80 - 60);
                s.push_str(&format!(r#"<path d="M{a} {h} {b} 0M{b} {h} {a} 0"/>"#));
            }
        }
        1 => {
            for k in 0..9 {
                let (a, b) = (k * 80 - 40, k * 80 - 20);
                s.push_str(&format!(
                    r#"<path d="M{a} {h}v-170a40 40 0 0 1 80 0v170M{b} {h}v-165a20 20 0 0 1 40 0v165"/>"#
                ));
            }
        }
        2 => {
            for k in 0..11 {
                s.push_str(&format!(
                    r#"<circle cx="{w}" cy="{h}" r="{}"/>"#,
                    60 + k * 60
                ));
            }
        }
        3 => {
            for k in 0..9 {
                for j in 0..6 {
                    s.push_str(&format!(
                        r#"<path d="M{} {}l28 28-28 28-28-28z"/>"#,
                        k * 80 + (j % 2) * 40 - 40,
                        j * 70 - 10
                    ));
                }
            }
        }
        _ => {
            for k in 0..10 {
                let zig: String = (0..34)
                    .map(|j| format!("l20 {}", if j % 2 == 1 { -20 } else { 20 }))
                    .collect();
                s.push_str(&format!(r#"<path d="M-20 {}{zig}"/>"#, k * 40));
            }
        }
    }
    s
}

/// `coverSvg`: the drawing of a ready cover (16:9). `plain`: the ground
/// and pattern with a calendar leaf, for an event without a cover.
/// Artwork: its colours are its own and do not follow the theme.
pub fn cover_svg(kind: usize, plain: bool) -> String {
    let kind = kind % COVER_KINDS.len();
    let (ground, line, figure) = COVER_COLOURS[kind];
    let d = if plain { PLAIN } else { COVER_FIGURES[kind] };
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" preserveAspectRatio="xMidYMid slice">"#,
            r#"<rect width="{w}" height="{h}" fill="{ground}"/>"#,
            r#"<g fill="none" stroke="{line}" stroke-width="2">{pattern}</g>"#,
            r#"<g transform="translate(170 {half}) scale(1.35)" fill="none" stroke="{figure}" stroke-width="5" stroke-linejoin="round" stroke-linecap="round"><path d="{d}"/></g>"#,
            "</svg>"
        ),
        w = COVER_W,
        h = COVER_H,
        half = COVER_H / 2,
        ground = ground,
        line = line,
        pattern = cover_pattern(kind),
        figure = figure,
        d = d,
    )
}

/// `coverKindFor`: the drawn cover an event without a picture shows,
/// the same one every time.
pub fn cover_kind_for(event: &str) -> usize {
    let mut sum: u32 = 0;
    for unit in event.encode_utf16() {
        sum = sum.wrapping_mul(31).wrapping_add(unit as u32);
    }
    sum as usize % COVER_KINDS.len()
}

thread_local! {
    static DRAWN: RefCell<HashMap<(usize, bool), Arc<Image>>> = RefCell::new(HashMap::new());
}

/// `DrawnCover`: one drawn cover filling its box (made once, then kept).
pub fn drawn_cover(kind: usize, plain: bool) -> gpui::Img {
    let image = DRAWN.with(|cache| {
        cache
            .borrow_mut()
            .entry((kind % COVER_KINDS.len(), plain))
            .or_insert_with(|| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    cover_svg(kind, plain).into_bytes(),
                ))
            })
            .clone()
    });
    img(image).size_full().object_fit(ObjectFit::Cover)
}

/// `coverFile`: a ready cover drawn at twice its size as a PNG, to upload
/// as the event's cover (so every client shows what the organiser chose).
pub fn cover_png(kind: usize) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(&cover_svg(kind, false), &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(COVER_W * 2, COVER_H * 2)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(2., 2.),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().ok()
}

/// `ALLOWED_IMAGE_TYPES` by their first bytes: PNG, JPEG, GIF, WebP.
fn picture_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

// ----------------------------------------------------------- MemberPicker

/// One person found.
#[derive(Clone)]
struct Found {
    id: String,
    name: String,
    username: String,
    avatar: Option<String>,
}

/// `MemberPicker`: the people chosen as chips, a search field, and what
/// the search found (non-bots, eight at most). The owner reads
/// [`MemberPicker::value`] when it saves.
pub struct MemberPicker {
    state: Entity<AppState>,
    server: String,
    label: String,
    pub value: Vec<String>,
    max: usize,
    exclude: Vec<String>,
    input: Entity<InputState>,
    found: Vec<Found>,
    known: HashMap<String, Found>,
    searching: bool,
    failed: bool,
    asked: u64,
    /// in a creation card: the large name
    card: bool,
    _sub: Subscription,
}

impl MemberPicker {
    /// As a field of a creation card.
    pub fn card(mut self) -> Self {
        self.card = true;
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        state: &Entity<AppState>,
        server: &str,
        label: String,
        value: Vec<String>,
        max: usize,
        exclude: Vec<String>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Type a name or username").into_owned())
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, input, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.search(text, window, cx);
                }
            },
        );
        Self {
            state: state.clone(),
            server: server.to_owned(),
            label,
            value,
            max,
            exclude,
            input,
            found: vec![],
            known: HashMap::new(),
            searching: false,
            failed: false,
            asked: 0,
            card: false,
            _sub: sub,
        }
    }

    fn person(&self, s: &AppState, u: &v0::User) -> Found {
        let avatar = u
            .avatar
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f))
            .or_else(|| crate::ui::avatar::user_avatar(s, &u.id, Some(&self.server)));
        Found {
            id: u.id.clone(),
            name: u
                .display_name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| u.username.clone()),
            username: u.username.clone(),
            avatar,
        }
    }

    /// One request after the typing rests 250 ms; only the last answer counts.
    pub fn search(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.asked += 1;
        let mine = self.asked;
        let name = text.trim().to_owned();
        // only marks would match everyone: that is no search yet
        if !name.chars().any(char::is_alphanumeric) {
            self.found.clear();
            self.searching = false;
            cx.notify();
            return;
        }
        self.searching = true;
        cx.notify();
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let server = self.server.clone();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            if this
                .read_with(cx, |this, _| this.asked != mine)
                .unwrap_or(true)
            {
                return;
            }
            let q = name.clone();
            let r = crate::runtime::run(async move { api.query_members(&server, &q).await }).await;
            let _ = this.update(cx, |this, cx| {
                if this.asked != mine {
                    return;
                }
                this.searching = false;
                match r {
                    Ok(Ok(found)) => {
                        let s = this.state.read(cx);
                        // the people this device already knows in the
                        // server first, then the server's answer
                        let low = name.to_lowercase();
                        let mut list: Vec<Found> = vec![];
                        for u in s.store.users.values() {
                            let matches = u.username.to_lowercase().contains(&low)
                                || u.display_name
                                    .as_deref()
                                    .is_some_and(|n| n.to_lowercase().contains(&low));
                            if u.bot.is_none()
                                && matches
                                && s.store.member(&this.server, &u.id).is_some()
                            {
                                list.push(this.person(s, u));
                            }
                        }
                        for u in found.users.iter().filter(|u| u.bot.is_none()) {
                            if !list.iter().any(|f| f.id == u.id) {
                                list.push(this.person(s, u));
                            }
                        }
                        list.truncate(8);
                        for f in &list {
                            this.known.insert(f.id.clone(), f.clone());
                        }
                        this.failed = false;
                        this.found = list;
                    }
                    _ => {
                        this.failed = true;
                        this.found.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.value.len() >= self.max || self.value.contains(&id) {
            return;
        }
        self.value.push(id);
        self.asked += 1;
        self.input
            .update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.found.clear();
        self.searching = false;
        cx.notify();
    }

    fn name_of(&self, id: &str, cx: &App) -> (String, Option<String>) {
        if let Some(f) = self.known.get(id) {
            return (f.name.clone(), f.avatar.clone());
        }
        let s = self.state.read(cx);
        match s.store.user(id) {
            Some(_) => (
                crate::ui::people::name_in(&s.store, id, Some(&self.server)),
                crate::ui::avatar::user_avatar(s, id, Some(&self.server)),
            ),
            None => (
                t("Member").into_owned(),
                crate::ui::avatar::user_avatar(s, id, None),
            ),
        }
    }
}

impl Render for MemberPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let full = self.value.len() >= self.max;
        let query = self.input.read(cx).value().trim().to_owned();
        let choices: Vec<Found> = self
            .found
            .iter()
            .filter(|f| !self.value.contains(&f.id) && !self.exclude.contains(&f.id))
            .cloned()
            .collect();
        let hover = p.hover;
        let (pad_start, pad_end) = if is_rtl() { (10., 4.) } else { (4., 10.) };
        let mut col = v_flex().w_full().gap(px(8.));
        let mut field_box = div().relative().w_full();
        if !self.value.is_empty() {
            let mut chips = hrow().w_full().flex_wrap().gap(px(6.));
            for id in self.value.clone() {
                let (name, avatar) = self.name_of(&id, cx);
                let me = me.clone();
                let gone = id.clone();
                chips = chips.child(
                    hrow()
                        .id(SharedString::from(format!("chip-{id}")))
                        .h(px(28.))
                        .pl(px(pad_start))
                        .pr(px(pad_end))
                        .gap(px(6.))
                        .items_center()
                        .rounded_full()
                        .bg(p.bg_input)
                        .text_size(px(13.))
                        .text_color(p.fg_primary)
                        .cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .on_click(move |_, _, cx| {
                            let gone = gone.clone();
                            let _ = me.update(cx, |this, cx| {
                                this.value.retain(|v| *v != gone);
                                cx.notify();
                            });
                        })
                        .child(crate::ui::avatar::avatar(avatar, 20., &p, None))
                        .child(div().max_w(px(160.)).truncate().child(name))
                        .child(Icon::new(L::X).size(px(12.)).text_color(p.fg_muted)),
                );
            }
            // many people: their names scroll by themselves
            col = col.child(event_parts::own_list("picker-chips", 62., chips));
        }
        if full {
            field_box = field_box.child(frame::helper(
                &p,
                tf(
                    "That is the most you can choose here: {0}.",
                    &[arg(self.max.to_string())],
                ),
            ));
        } else {
            let field = kit::field(
                SharedString::from(format!("picker-{}", self.label)),
                &self.input,
            )
            .label(self.label.clone());
            let field = if self.card { field.card() } else { field }.render(window, cx);
            field_box = field_box.child(field);
        }
        let mut found_box = None;
        if !full && !query.is_empty() {
            let hint = |s: String| {
                div()
                    .px(px(8.))
                    .py(px(8.))
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .child(s)
            };
            let body: AnyElement = if self.searching {
                hint(t("Searching…").into_owned()).into_any_element()
            } else if self.failed {
                hint(t("The search did not work. Try again.").into_owned()).into_any_element()
            } else if choices.is_empty() {
                hint(t("No member with this name.").into_owned()).into_any_element()
            } else {
                v_flex()
                    .children(choices.into_iter().map(|f| {
                        let me = me.clone();
                        let id = f.id.clone();
                        hrow()
                            .id(SharedString::from(format!("found-{}", f.id)))
                            .w_full()
                            .h(px(36.))
                            .px(px(8.))
                            .gap(px(8.))
                            .items_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(move |d| d.bg(hover))
                            .on_click(move |_, window, cx| {
                                let id = id.clone();
                                let _ = me.update(cx, |this, cx| this.add(id, window, cx));
                            })
                            .child(crate::ui::avatar::avatar(f.avatar.clone(), 24., &p, None))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .text_color(p.fg_primary)
                                    .child(f.name.clone()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(p.fg_muted)
                                    .child(format!("@{}", f.username)),
                            )
                    }))
                    .into_any_element()
            };
            let list = div()
                .id("picker-results")
                .w_full()
                .p(px(6.))
                .rounded(px(if self.card { 14. } else { 6. }))
                .when(self.card, |d| d.border_1().border_color(frame::border()))
                .when(!self.card, |d| d.bg(p.bg_input))
                .max_h(px(176.))
                .overflow_y_scroll()
                .child(body);
            found_box = Some(list);
        }
        // in a card who was found hangs under the field, over what follows
        match found_box {
            Some(list) if self.card => {
                col.child(field_box.child(event_parts::hanging(28. + 48., list)))
            }
            Some(list) => col.child(field_box).child(list),
            None => col.child(field_box),
        }
    }
}

// --------------------------------------------------------- CalendarEntry

const ENTRY_TITLE_MAX: usize = 100;
const ENTRY_NOTE_MAX: usize = 500;

/// `newEntryId`: "p" and base 36 of the time and some randomness.
fn new_entry_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    fn base36(mut n: u64) -> String {
        let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut out = vec![];
        loop {
            out.push(digits[(n % 36) as usize]);
            n /= 36;
            if n == 0 {
                break;
            }
        }
        out.reverse();
        String::from_utf8(out).unwrap_or_default()
    }
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    let mut id = format!(
        "p{}{}",
        base36(Utc::now().timestamp_millis() as u64),
        base36(h.finish())
    );
    id.truncate(25);
    id
}

/// Your own calendar entry: add one (on `day`, at the next whole hour) or
/// change or remove entry `id`. Kept in the synced setting `calendar`,
/// seen by nobody else.
pub fn open_calendar_entry(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    id: Option<String>,
    day: Option<NaiveDate>,
) -> Entity<CalendarEntry> {
    // a new entry starts at the next whole hour of the chosen day
    let now = Local::now();
    let starts = at_minutes(
        day.unwrap_or_else(|| now.date_naive()),
        ((now.hour() + 1) % 24) * 60,
    );
    let view = cx.new(|cx| {
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Dentist, a match with friends, a birthday…").into_owned())
        });
        let note = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 6)
        });
        let subs = vec![
            cx.subscribe_in(
                &title,
                window,
                |_: &mut CalendarEntry, _, _: &InputEvent, _, cx| cx.notify(),
            ),
            cx.subscribe_in(
                &note,
                window,
                |_: &mut CalendarEntry, _, _: &InputEvent, _, cx| cx.notify(),
            ),
        ];
        CalendarEntry {
            state: state.clone(),
            id,
            existing: false,
            calendar: None,
            title,
            note,
            starts,
            ends: None,
            start_pick: DatePick::new(Some(starts)),
            end_pick: DatePick::new(None),
            tried: false,
            busy: false,
            error: None,
            _subs: subs,
        }
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    let st = state.clone();
    view.update(cx, |_, cx| {
        super::call(
            &st,
            window,
            cx,
            |api| async move { api.fetch_settings(&["calendar"]).await },
            |this: &mut CalendarEntry, r, window, cx| {
                let stored = match r {
                    Ok(settings) => settings
                        .get("calendar")
                        .and_then(|(_, json)| serde_json::from_str::<Value>(json).ok())
                        .filter(Value::is_object)
                        .unwrap_or_else(|| json!({ "tournaments": {}, "entries": {} })),
                    Err(e) => {
                        this.error = Some(e);
                        cx.notify();
                        return;
                    }
                };
                if let Some(id) = &this.id
                    && let Some(item) = stored.get("entries").and_then(|e| e.get(id))
                {
                    this.existing = true;
                    let title = js(item, "title").to_owned();
                    let note = js(item, "note").to_owned();
                    this.title
                        .update(cx, |s, cx| s.set_value(title, window, cx));
                    this.note.update(cx, |s, cx| s.set_value(note, window, cx));
                    if let Some(s) = parse_time(js(item, "starts_at")) {
                        this.starts = s;
                        this.start_pick = DatePick::new(Some(s));
                    }
                    this.ends = parse_time(js(item, "ends_at")).filter(|e| *e > this.starts);
                    this.end_pick = DatePick::new(this.ends);
                }
                this.calendar = Some(stored);
                cx.notify();
            },
        );
    });
    super::dev_view(cx, &view, CalendarEntry::dev);
    view
}

pub struct CalendarEntry {
    state: Entity<AppState>,
    id: Option<String>,
    existing: bool,
    /// the synced `calendar` as it was read; none until then
    calendar: Option<Value>,
    title: Entity<InputState>,
    note: Entity<TextareaState>,
    starts: DateTime<Local>,
    ends: Option<DateTime<Local>>,
    start_pick: DatePick,
    end_pick: DatePick,
    tried: bool,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CalendarEntry {
    /// `type <title>`, `note <text>`, `end`, `pick`, `ok`, `remove`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .title
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "note" => self
                .note
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "end" => self.ends = Some(self.starts + chrono::Duration::hours(1)),
            "pick" => self.start_pick.open = !self.start_pick.open,
            "ok" => self.save(window, cx),
            "remove" => self.remove(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn title_missing(&self, cx: &App) -> bool {
        self.title.read(cx).value().trim().is_empty()
    }

    fn end_too_early(&self) -> bool {
        self.ends.is_some_and(|e| e <= self.starts)
    }

    fn store(&mut self, calendar: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let mut values = Map::new();
        values.insert("calendar".into(), Value::String(calendar.to_string()));
        let now = Utc::now().timestamp_millis();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.set_settings(&values, Some(now)).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tried = true;
        cx.notify();
        if self.busy || self.title_missing(cx) || self.end_too_early() {
            return;
        }
        let Some(mut calendar) = self.calendar.clone() else {
            return;
        };
        let title: String = self
            .title
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(ENTRY_TITLE_MAX)
            .collect();
        let note: String = self
            .note
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(ENTRY_NOTE_MAX)
            .collect();
        let mut item = json!({ "title": title, "starts_at": iso(self.starts) });
        if let Some(e) = self.ends.filter(|e| *e > self.starts) {
            item["ends_at"] = json!(iso(e));
        }
        if !note.is_empty() {
            item["note"] = json!(note);
        }
        let id = self
            .id
            .clone()
            .filter(|_| self.existing)
            .unwrap_or_else(new_entry_id);
        if !calendar.get("entries").is_some_and(Value::is_object) {
            calendar["entries"] = json!({});
        }
        calendar["entries"][id] = item;
        self.store(calendar, window, cx);
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(mut calendar)) = (self.id.clone(), self.calendar.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        if let Some(entries) = calendar.get_mut("entries").and_then(Value::as_object_mut) {
            entries.remove(&id);
        }
        self.store(calendar, window, cx);
    }

    fn set_starts(&mut self, value: DateTime<Local>, _: &mut Window, _: &mut Context<Self>) {
        // an end keeps its length when the start moves
        let length = self.ends.map(|e| e - self.starts);
        self.starts = value;
        if let Some(l) = length.filter(|l| *l > chrono::Duration::zero()) {
            self.ends = Some(value + l);
        }
    }

    fn set_ends(&mut self, value: DateTime<Local>, _: &mut Window, _: &mut Context<Self>) {
        self.ends = Some(value);
    }
}

impl Render for CalendarEntry {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let weak = me.downgrade();
        let missing = self.tried && self.title_missing(cx);
        let mut body = v_flex()
            .w_full()
            .gap(px(16.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(
                        kit::field("calendar-entry-title", &self.title)
                            .label(t("What").into_owned())
                            .card()
                            .counter(ENTRY_TITLE_MAX)
                            .invalid(missing)
                            .render(window, cx),
                    )
                    .when(missing, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(p.error)
                                .child(t("Give it a name.").into_owned()),
                        )
                    }),
            )
            .child(date_time_card(
                &p,
                DateFieldProps {
                    id: "calendar-entry-starts",
                    label: t("Starts").into_owned(),
                    value: Some(self.starts),
                    min: None,
                    disabled: false,
                    helper: None,
                    error: None,
                    pick: self.start_pick,
                },
                true,
                weak.clone(),
                |v: &mut Self| &mut v.start_pick,
                Self::set_starts,
            ));
        match self.ends {
            None => {
                let link = p.link;
                body = body.child(
                    div().flex().when(is_rtl(), |d| d.justify_end()).child(
                        div()
                            .id("calendar-entry-add-end")
                            .cursor_pointer()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(link)
                            .hover(|d| d.underline())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ends = Some(this.starts + chrono::Duration::hours(1));
                                this.end_pick = DatePick::new(this.ends);
                                cx.notify();
                            }))
                            .child(t("Add an end time").into_owned()),
                    ),
                );
            }
            Some(ends) => {
                let error = (self.tried && self.end_too_early())
                    .then(|| t("It has to end after it starts.").into_owned());
                body = body.child(date_time_card(
                    &p,
                    DateFieldProps {
                        id: "calendar-entry-ends",
                        label: t("Ends").into_owned(),
                        value: Some(ends),
                        min: Some(self.starts),
                        disabled: false,
                        helper: None,
                        error,
                        pick: self.end_pick,
                    },
                    false,
                    weak,
                    |v: &mut Self| &mut v.end_pick,
                    Self::set_ends,
                ));
            }
        }
        body = body.child(textarea_field(
            "calendar-entry-note",
            &self.note,
            t("Note (optional)").into_owned(),
            ENTRY_NOTE_MAX,
            None,
            window,
            cx,
        ));
        let editing = self.id.is_some() && self.existing;
        let mut f = Frame::new("calendar-entry")
            .title(
                if editing {
                    t("Your calendar entry")
                } else {
                    t("Add to your calendar")
                }
                .into_owned(),
            )
            .description(t("Only you see what you add here.").into_owned())
            .creation()
            .error(self.error.clone())
            .disabled(self.busy)
            .child(body)
            .action(Action::cancel());
        if editing {
            f = f.action(
                Action::new(t("Remove").into_owned())
                    .icon(L::Trash)
                    .variant(ActionVariant::Destructive)
                    .on_click(act(&me, Self::remove)),
            );
        }
        f.action(
            Action::new(t("Save").into_owned())
                .loading(self.busy)
                .disabled(self.calendar.is_none())
                .on_click(act(&me, Self::save)),
        )
    }
}

// ----------------------------------------------------- ServerEventEditor

/// Invited people and helpers an event can have at most (the server's limits).
const MAX_INVITED: usize = 200;
const MAX_HELPERS: usize = 10;
/// Seats an event can have at most.
const MAX_SEATS: i64 = 10000;
/// How far ahead an event can start (the server's MAX_DAYS_AHEAD).
const MAX_DAYS_AHEAD: i64 = 365;
/// `REMINDER_CHOICES`, `DEFAULT_REMINDERS`, `MAX_REMINDERS`
const REMINDER_CHOICES: [u32; 4] = [15, 60, 1440, 10080];
const DEFAULT_REMINDERS: [u32; 2] = [1440, 15];
const MAX_REMINDERS: usize = 3;

/// `EVENT_TEMPLATES`: id, place, hours, repeat, seats.
const TEMPLATES: [(&str, Place, i64, &str, Option<i64>); 5] = [
    ("game-night", Place::Voice, 3, "Weekly", None),
    ("tournament", Place::Voice, 4, "None", Some(16)),
    ("watch-party", Place::Voice, 2, "None", None),
    ("questions", Place::Text, 1, "None", None),
    ("hangout", Place::Voice, 2, "None", None),
];

/// The words of a ready start, in the person's language.
fn template_text(id: &str) -> (String, String) {
    let (a, b) = match id {
        "game-night" => (
            "Game night",
            "We play together in voice. Bring a game you like, or join the one that is running.",
        ),
        "tournament" => (
            "Tournament",
            "Sign up with Going to take a place. The rules and the brackets come before the start.",
        ),
        "watch-party" => (
            "Watch party",
            "We watch together and talk about it in voice. Come a few minutes early.",
        ),
        "questions" => (
            "Questions and answers",
            "Ask anything. Write your questions in the channel before the start.",
        ),
        "hangout" => ("Voice hangout", "No plan. Drop in and talk."),
        _ => return (String::new(), String::new()),
    };
    (t(a).into_owned(), t(b).into_owned())
}

const REPEATS: [(&str, &str); 5] = [
    ("None", "Does not repeat"),
    ("Daily", "Every day"),
    ("Weekly", "Every week"),
    ("EveryTwoWeeks", "Every 2 weeks"),
    ("Monthly", "Every month"),
];

const ATTENDEE_LISTS: [(&str, &str); 3] = [
    ("Organisers", "Organisers only"),
    ("Participants", "People taking part"),
    ("Everyone", "Everyone who sees the event"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Voice,
    Text,
    External,
}

impl Place {
    fn key(self) -> &'static str {
        match self {
            Place::Voice => "Voice",
            Place::Text => "Text",
            Place::External => "External",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Visibility {
    Place,
    Roles,
    Invited,
}

impl Visibility {
    fn key(self) -> &'static str {
        match self {
            Visibility::Place => "Place",
            Visibility::Roles => "Roles",
            Visibility::Invited => "Invited",
        }
    }
}

/// `reminderSpan`: "15 minutes", "1 hour", "1 day", "7 days".
fn reminder_span(minutes: u32) -> String {
    match minutes {
        60 => t("1 hour").into_owned(),
        1440 => t("1 day").into_owned(),
        10080 => t("7 days").into_owned(),
        n => zrzur_i18n::t_args(
            "{n, plural, one {# minute} other {# minutes}}",
            &[("n", zrzur_i18n::Arg::Int(n as i64))],
        ),
    }
}

/// `eventTimeProblem`: what the server would refuse, before anything is sent.
pub fn event_time_problem(
    start: Option<DateTime<Local>>,
    end: Option<DateTime<Local>>,
    now: DateTime<Local>,
    start_changed: bool,
) -> Option<&'static str> {
    let Some(start) = start else {
        return Some("start-missing");
    };
    if start_changed && start < now - chrono::Duration::minutes(5) {
        return Some("start-past");
    }
    if start_changed && start > now + chrono::Duration::days(MAX_DAYS_AHEAD) {
        return Some("start-far");
    }
    if let Some(end) = end {
        if end <= start {
            return Some("end-before");
        }
        if end - start > chrono::Duration::days(31) {
            return Some("end-long");
        }
        if end <= now {
            return Some("end-past");
        }
    }
    None
}

/// `locationIsSafe`: any text, but a link only http or https.
pub fn location_is_safe(location: &str) -> bool {
    let lower = location.trim().to_lowercase();
    let Some(colon) = lower.find(':') else {
        return true;
    };
    let (scheme, rest) = (&lower[..colon], &lower[colon + 1..]);
    let mut chars = scheme.chars();
    let scheme_like = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '.' | '-'));
    if !scheme_like || scheme == "http" || scheme == "https" {
        return true;
    }
    let dangerous = [
        "javascript",
        "data",
        "vbscript",
        "file",
        "blob",
        "about",
        "intent",
    ]
    .contains(&scheme);
    !(dangerous || rest.starts_with("//") || !rest.starts_with(' '))
}

fn problem_text(code: &str) -> String {
    match code {
        "start-missing" => t("Choose when it starts.").into_owned(),
        "start-past" => t("The start time has passed. Choose a later time.").into_owned(),
        "start-far" => t("An event can start up to a year from now.").into_owned(),
        "end-past" => t("The end time has passed. Choose a later time.").into_owned(),
        "title" => t("Write a title.").into_owned(),
        "location" => t("A link here starts with http:// or https://.").into_owned(),
        "end-before" => t("The end must be after the start.").into_owned(),
        "end-long" => t("An event can last up to 31 days.").into_owned(),
        "place" => t("Choose where it takes place.").into_owned(),
        "roles" => t("Choose at least one role that sees this event.").into_owned(),
        "invited" => t("Choose at least one person to invite.").into_owned(),
        "cover" => t("No cover yet").into_owned(),
        "seats" => zrzur_i18n::t_args(
            "The seat limit is a number from 1 to {MAX_SEATS}.",
            &[(
                "MAX_SEATS",
                arg(zrzur_i18n::current().format_number(zrzur_i18n::Arg::Int(MAX_SEATS))),
            )],
        ),
        _ => String::new(),
    }
}

/// The cover: the event's own (stored), a picked picture, a ready one, or none.
#[derive(Clone, PartialEq)]
enum Cover {
    None,
    Stored(String),
    Picked(PathBuf),
    Ready(usize),
}

/// Schedule a server event (`event` none) or change one (`event` is the
/// event as the API gives it).
pub fn open_server_event_editor(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    event: Option<Value>,
) -> Entity<ServerEventEditor> {
    let view = cx.new(|cx| ServerEventEditor::new(window, cx, state, server, event));
    frame::open(
        window,
        cx,
        Size::Px(event_parts::DIALOG),
        true,
        view.clone(),
    );
    super::dev_view(cx, &view, ServerEventEditor::dev);
    view
}

/// The steps (Maher 2026-12-22: each fits its card, nothing is further down):
/// the place, what it is about, when it is, who sees it, the seats and
/// reminders, and last the review.
const LAST_STEP: usize = 5;

pub struct ServerEventEditor {
    state: Entity<AppState>,
    server: String,
    existing: Option<Value>,
    initial_start: DateTime<Local>,
    start: Option<DateTime<Local>>,
    end: Option<DateTime<Local>>,
    has_end: bool,
    start_pick: DatePick,
    end_pick: DatePick,
    kind: Place,
    channel: String,
    repeat: String,
    invited_only: bool,
    visibility: Visibility,
    roles: Vec<String>,
    invited: Entity<MemberPicker>,
    helpers: Entity<MemberPicker>,
    limited: bool,
    seats: Entity<InputState>,
    waitlist: bool,
    attendee_list: String,
    reminders: Vec<u32>,
    cover: Cover,
    /// (lane events) the dialog body's scroll (dev `scroll <px>`)
    scroll: gpui::ScrollHandle,
    cover_too_big: bool,
    cover_wrong_type: bool,
    template: String,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    location: Entity<InputState>,
    problem: Option<&'static str>,
    error: Option<String>,
    saving: bool,
    /// the clash question last asked, and its answer (event titles)
    clash_key: String,
    clashes: Vec<String>,
    clash_asked: u64,
    /// where the person is: the place, the event, the review
    step: usize,
    /// the furthest step they have been to
    reached: usize,
    /// a kind of place was chosen (nothing is chosen for a new event)
    placed: bool,
    _subs: Vec<Subscription>,
}

impl ServerEventEditor {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        state: &Entity<AppState>,
        server: &str,
        event: Option<Value>,
    ) -> Self {
        let ex = event.as_ref();
        let initial_start = ex
            .and_then(|e| parse_time(js(e, "starts_at")))
            .unwrap_or_else(|| round_up(Local::now() + chrono::Duration::minutes(60), 30));
        let has_end = ex.is_none_or(|e| !js(e, "ends_at").is_empty());
        let end = ex
            .and_then(|e| parse_time(js(e, "ends_at")))
            .or(Some(initial_start + chrono::Duration::hours(2)));
        let place = ex.and_then(|e| e.get("place"));
        let kind = match place.map(|p| js(p, "type")) {
            Some("Text") => Place::Text,
            Some("External") => Place::External,
            _ => Place::Voice,
        };
        let channel = place
            .filter(|_| kind != Place::External)
            .map(|p| js(p, "channel").to_owned())
            .unwrap_or_default();
        let location_text = place
            .filter(|_| kind == Place::External)
            .map(|p| js(p, "location").to_owned())
            .unwrap_or_default();
        let visibility = match ex.map(|e| js(e, "visibility")) {
            Some("Roles") => Visibility::Roles,
            Some("Invited") => Visibility::Invited,
            _ => Visibility::Place,
        };
        // the invited people reach only organisers: an event whose list did
        // not come with it keeps who sees it as it is
        let invited_only = visibility == Visibility::Invited
            && ex.is_some_and(|e| e.get("invited").is_none_or(Value::is_null));
        let ids = |k: &str| -> Vec<String> {
            ex.and_then(|e| e.get(k))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let server_roles: Vec<String> = state
            .read(cx)
            .store
            .servers
            .get(server)
            .map(|s| s.roles.keys().cloned().collect())
            .unwrap_or_default();
        // a role deleted since is no longer offered, and is not sent back
        let roles: Vec<String> = ids("visible_roles")
            .into_iter()
            .filter(|r| server_roles.contains(r))
            .collect();
        let capacity = ex.and_then(|e| e.get("capacity")).and_then(Value::as_i64);
        let reminders = match ex {
            Some(e) => e
                .get("reminders")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_u64().map(|n| n as u32))
                        .collect()
                })
                .unwrap_or_default(),
            None => DEFAULT_REMINDERS.to_vec(),
        };
        let cover = {
            let s = state.read(cx);
            ex.and_then(|e| e.get("cover"))
                .and_then(|c| serde_json::from_value::<v0::File>(c.clone()).ok())
                .and_then(|f| crate::ui::avatar::file_url(s, &f))
                .map(Cover::Stored)
                // every event has its cover: a new one starts with a ready
                // one, so the steps go on without choosing a picture
                .unwrap_or(if ex.is_some() {
                    Cover::None
                } else {
                    Cover::Ready(1)
                })
        };
        let me_id = state.read(cx).store.me.clone().unwrap_or_default();
        let creator = ex
            .map(|e| js(e, "creator").to_owned())
            .filter(|c| !c.is_empty())
            .unwrap_or(me_id);
        let invited_ids = ids("invited");
        let helper_ids = ids("co_organisers");
        let st = state.clone();
        let sv = server.to_owned();
        let invited = cx.new(|cx| {
            MemberPicker::new(
                window,
                cx,
                &st,
                &sv,
                t("Invite people").into_owned(),
                invited_ids,
                MAX_INVITED,
                vec![],
            )
            .card()
        });
        let helpers = cx.new(|cx| {
            MemberPicker::new(
                window,
                cx,
                &st,
                &sv,
                t("Add a helper").into_owned(),
                helper_ids,
                MAX_HELPERS,
                vec![creator],
            )
            .card()
        });

        let title_text = ex.map(|e| js(e, "title").to_owned()).unwrap_or_default();
        let description_text = ex
            .map(|e| js(e, "description").to_owned())
            .unwrap_or_default();
        let title = cx.new(|cx| InputState::new(window, cx).default_value(title_text));
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(3)
                .default_value(description_text)
        });
        let location = cx.new(|cx| InputState::new(window, cx).default_value(location_text));
        let seats_text = capacity.unwrap_or(20).to_string();
        let seats = cx.new(|cx| InputState::new(window, cx).default_value(seats_text));
        let notify = |_: &mut Self,
                      _: &Entity<InputState>,
                      _: &InputEvent,
                      _: &mut Window,
                      cx: &mut Context<Self>| cx.notify();
        let subs = vec![
            cx.subscribe_in(&title, window, notify),
            cx.subscribe_in(
                &description,
                window,
                |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
            ),
            cx.subscribe_in(&location, window, notify),
            cx.subscribe_in(&seats, window, notify),
            cx.observe(&invited, |_, _, cx| cx.notify()),
            cx.observe(&helpers, |_, _, cx| cx.notify()),
        ];
        Self {
            state: state.clone(),
            server: server.to_owned(),
            initial_start,
            start: Some(initial_start),
            end,
            has_end,
            start_pick: DatePick::new(Some(initial_start)),
            end_pick: DatePick::new(end),
            kind,
            channel,
            repeat: ex
                .map(|e| js(e, "repeat").to_owned())
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| "None".into()),
            invited_only,
            visibility,
            roles,
            invited,
            helpers,
            limited: capacity.is_some(),
            seats,
            waitlist: ex.and_then(|e| e.get("waitlist")).and_then(Value::as_bool) != Some(false),
            attendee_list: ex
                .map(|e| js(e, "attendee_list").to_owned())
                .filter(|a| !a.is_empty())
                .unwrap_or_else(|| "Organisers".into()),
            reminders,
            cover,
            scroll: gpui::ScrollHandle::new(),
            cover_too_big: false,
            cover_wrong_type: false,
            template: "blank".into(),
            title,
            description,
            location,
            problem: None,
            error: None,
            saving: false,
            clash_key: String::new(),
            clashes: vec![],
            clash_asked: 0,
            step: 0,
            reached: if event.is_some() { LAST_STEP } else { 0 },
            placed: event.is_some(),
            _subs: subs,
            existing: event,
        }
    }

    /// `title <text>`, `template <n|blank>`, `kind voice|text|external`,
    /// `end on|off`, `cover <0-4|none>`, `vis place|roles|invited`,
    /// `seats on|off`, `pick`, `ok`, `draft`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "title" => self
                .title
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "template" => {
                let id = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| TEMPLATES.get(i))
                    .map(|t| t.0)
                    .unwrap_or("blank");
                self.use_template(id, window, cx);
            }
            "kind" => self.change_kind(match arg {
                "text" => Place::Text,
                "external" => Place::External,
                _ => Place::Voice,
            }),
            "end" => self.has_end = arg != "off",
            // `step <1-6>`, `next`
            "step" => self.go(arg.parse::<usize>().unwrap_or(1).saturating_sub(1), cx),
            "next" => self.next(window, cx),
            "cover" => {
                self.cover = arg
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < 5)
                    .map(Cover::Ready)
                    .unwrap_or(Cover::None)
            }
            "vis" => {
                self.visibility = match arg {
                    "roles" => Visibility::Roles,
                    "invited" => Visibility::Invited,
                    _ => Visibility::Place,
                }
            }
            "seats" => self.limited = arg != "off",
            "pick" => self.start_pick.open = !self.start_pick.open,
            "ok" => self.submit(false, window, cx),
            // (lane events) `scroll <px>`: look further down the dialog
            "scroll" => self
                .scroll
                .set_offset(gpui::point(px(0.), px(-arg.parse::<f32>().unwrap_or(0.)))),
            "draft" => self.submit(true, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn can_manage(&self, cx: &App) -> bool {
        has(
            server_permissions(&self.state.read(cx).store, &self.server),
            Permission::ManageEvents,
        )
    }

    fn active(&self) -> bool {
        self.existing
            .as_ref()
            .is_some_and(|e| js(e, "status") == "Active")
    }

    /// The server's channels of the place's kind that the person sees.
    fn channels(&self, cx: &App) -> Vec<(String, String)> {
        let s = self.state.read(cx);
        let Some(server) = s.store.servers.get(&self.server) else {
            return vec![];
        };
        server
            .channels
            .iter()
            .filter_map(|id| match s.store.channels.get(id) {
                Some(v0::Channel::TextChannel { name, voice, .. })
                    if (self.kind == Place::Voice) == voice.is_some()
                        && can(&s.store, id, Permission::ViewChannel) =>
                {
                    Some((id.clone(), name.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// Another kind of place starts again from that kind's first channel.
    fn change_kind(&mut self, next: Place) {
        if next != self.kind {
            self.channel.clear();
        }
        self.kind = next;
        self.placed = true;
    }

    /// The first channel of the kind, until one is picked; an event's own
    /// channel that was deleted or hidden since is not swapped in silence.
    fn chosen_channel(&self, cx: &App) -> String {
        let channels = self.channels(cx);
        if channels.iter().any(|(id, _)| *id == self.channel) {
            return self.channel.clone();
        }
        if self.channel.is_empty() {
            channels
                .first()
                .map(|(id, _)| id.clone())
                .unwrap_or_default()
        } else {
            String::new()
        }
    }

    fn place(&self, cx: &App) -> Option<Value> {
        if self.kind == Place::External {
            let location = self.location.read(cx).value().trim().to_owned();
            return (!location.is_empty())
                .then(|| json!({ "type": "External", "location": location }));
        }
        let id = self.chosen_channel(cx);
        (!id.is_empty()).then(|| json!({ "type": self.kind.key(), "channel": id }))
    }

    /// Fill the form from a ready start; what the person wrote stays.
    fn use_template(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (old_title, old_description) = template_text(&self.template);
        self.template = id.to_owned();
        let (title, description) = template_text(id);
        let untouched = |value: &str, ready: &str| value.trim().is_empty() || value == ready;
        if untouched(&self.title.read(cx).value(), &old_title) {
            self.title
                .update(cx, |s, cx| s.set_value(title, window, cx));
        }
        if untouched(&self.description.read(cx).value(), &old_description) {
            self.description
                .update(cx, |s, cx| s.set_value(description, window, cx));
        }
        let Some(&(_, place, hours, repeat, seats)) = TEMPLATES.iter().find(|t| t.0 == id) else {
            return;
        };
        self.change_kind(place);
        self.repeat = repeat.to_owned();
        self.has_end = true;
        let from = self.start.unwrap_or(self.initial_start);
        self.end = Some(from + chrono::Duration::hours(hours));
        self.end_pick = DatePick::new(self.end);
        self.limited = seats.is_some();
        if let Some(n) = seats {
            self.seats
                .update(cx, |s, cx| s.set_value(n.to_string(), window, cx));
        }
    }

    fn seat_count(&self, cx: &App) -> Option<i64> {
        self.seats
            .read(cx)
            .value()
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=MAX_SEATS).contains(n))
    }

    fn set_start(&mut self, value: DateTime<Local>, _: &mut Window, _: &mut Context<Self>) {
        // keep the length when the start moves
        let length = match (self.start, self.end) {
            (Some(s), Some(e)) => e - s,
            _ => chrono::Duration::zero(),
        };
        self.start = Some(value);
        if length > chrono::Duration::zero() {
            self.end = Some(value + length);
        }
    }

    fn set_end(&mut self, value: DateTime<Local>, _: &mut Window, _: &mut Context<Self>) {
        self.end = Some(value);
    }

    fn publish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(false, window, cx);
    }

    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(true, window, cx);
    }

    fn start_changed(&self) -> bool {
        match &self.existing {
            None => true,
            Some(e) => {
                self.start.map(|s| s.timestamp_millis())
                    != parse_time(js(e, "starts_at")).map(|s| s.timestamp_millis())
            }
        }
    }

    /// What is missing in a step, before anything is sent.
    fn problem_at(&self, step: usize, cx: &App) -> Option<&'static str> {
        if step == 0 {
            return if self.kind == Place::External
                && !location_is_safe(&self.location.read(cx).value())
            {
                Some("location")
            } else if !self.placed || self.place(cx).is_none() {
                Some("place")
            } else {
                None
            };
        }
        match step {
            1 => {
                if self.title.read(cx).value().trim().is_empty() {
                    Some("title")
                } else if self.cover == Cover::None {
                    // (lane events, Maher 2026-12-15) every event has its cover, like a
                    // Discover listing: an own picture or a ready one
                    Some("cover")
                } else {
                    None
                }
            }
            2 => {
                let ends = if self.has_end { self.end } else { None };
                event_time_problem(self.start, ends, Local::now(), self.start_changed())
            }
            3 if self.invited_only => None,
            3 if self.visibility == Visibility::Roles && self.roles.is_empty() => Some("roles"),
            3 if self.visibility == Visibility::Invited
                && self.invited.read(cx).value.is_empty() =>
            {
                Some("invited")
            }
            4 if self.limited && self.seat_count(cx).is_none() => Some("seats"),
            _ => None,
        }
    }

    fn go(&mut self, step: usize, cx: &mut Context<Self>) {
        self.step = step.min(LAST_STEP);
        self.reached = self.reached.max(self.step);
        self.problem = None;
        self.start_pick.open = false;
        self.end_pick.open = false;
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = self.problem_at(self.step, cx);
        match self.problem {
            Some(_) => {}
            None if self.step == LAST_STEP => return self.publish(window, cx),
            None => {
                self.go(self.step + 1, cx);
                if self.step == 1 && self.title.read(cx).value().is_empty() {
                    self.title.update(cx, |s, cx| s.focus(window, cx));
                }
            }
        }
        cx.notify();
    }

    fn back(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.go(self.step.saturating_sub(1), cx);
    }

    /// `save`: the checks in plain words first, then the cover upload and
    /// the create or edit call. One press, one event.
    fn submit(&mut self, draft: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.error = None;
        // the first step with something missing opens, and says it
        if let Some((step, code)) =
            (0..LAST_STEP).find_map(|n| self.problem_at(n, cx).map(|c| (n, c)))
        {
            self.go(step, cx);
            self.problem = Some(code);
            return;
        }
        self.problem = None;
        let starts = self.start;
        let ends = if self.has_end { self.end } else { None };
        let start_changed = self.start_changed();
        let Some(starts) = starts else { return };
        let where_ = self.place(cx).unwrap_or(Value::Null);
        let title = self.title.read(cx).value().trim().to_owned();
        let description = self.description.read(cx).value().trim().to_owned();
        let repeat = (self.repeat != "None").then(|| self.repeat.clone());
        let invited = self.invited.read(cx).value.clone();
        let helpers = self.helpers.read(cx).value.clone();
        let can_manage = self.can_manage(cx);
        let seats = self.seat_count(cx);
        let visibility = self.visibility.key();

        let body = match &self.existing {
            Some(e) => {
                let mut remove: Vec<&str> = vec![];
                let mut c = json!({ "title": title, "place": where_ });
                if !description.is_empty() {
                    c["description"] = json!(description);
                } else if !js(e, "description").is_empty() {
                    remove.push("Description");
                }
                // a draft moves too; only a running event keeps its start
                if start_changed && js(e, "status") != "Active" {
                    c["starts_at"] = json!(iso(starts));
                }
                match ends {
                    Some(end) => c["ends_at"] = json!(iso(end)),
                    None if !js(e, "ends_at").is_empty() => remove.push("EndsAt"),
                    None => {}
                }
                match &repeat {
                    Some(r) => c["repeat"] = json!(r),
                    None if !js(e, "repeat").is_empty() => remove.push("Repeat"),
                    None => {}
                }
                if self.cover == Cover::None && e.get("cover").is_some_and(|c| !c.is_null()) {
                    remove.push("Cover");
                }
                if !self.invited_only {
                    c["visibility"] = json!(visibility);
                    c["visible_roles"] = json!(if self.visibility == Visibility::Roles {
                        self.roles.clone()
                    } else {
                        vec![]
                    });
                    c["invited"] = json!(if self.visibility == Visibility::Invited {
                        invited.clone()
                    } else {
                        vec![]
                    });
                }
                let before: Vec<String> = e
                    .get("co_organisers")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if can_manage
                    && (helpers.len() != before.len()
                        || helpers.iter().any(|h| !before.contains(h)))
                {
                    c["co_organisers"] = json!(helpers);
                }
                c["reminders"] = json!(self.reminders);
                c["attendee_list"] = json!(self.attendee_list);
                if self.limited {
                    c["capacity"] = json!(seats);
                    c["waitlist"] = json!(self.waitlist);
                } else if e.get("capacity").is_some_and(|c| !c.is_null()) {
                    remove.push("Capacity");
                }
                c["remove"] = json!(remove);
                c
            }
            None => {
                let mut c = json!({
                    "title": title,
                    "starts_at": iso(starts),
                    "place": where_,
                    // repeats keep this wall-clock time where it is planned
                    "time_zone": iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into()),
                    "visibility": visibility,
                    "attendee_list": self.attendee_list,
                    "reminders": self.reminders,
                });
                if !description.is_empty() {
                    c["description"] = json!(description);
                }
                if let Some(end) = ends {
                    c["ends_at"] = json!(iso(end));
                }
                if let Some(r) = &repeat {
                    c["repeat"] = json!(r);
                }
                if draft {
                    c["draft"] = json!(true);
                }
                if self.visibility == Visibility::Roles {
                    c["visible_roles"] = json!(self.roles);
                }
                if self.visibility == Visibility::Invited {
                    c["invited"] = json!(invited);
                }
                if can_manage && !helpers.is_empty() {
                    c["co_organisers"] = json!(helpers);
                }
                if self.limited {
                    c["capacity"] = json!(seats);
                    c["waitlist"] = json!(self.waitlist);
                }
                c
            }
        };

        // the cover to upload: a ready one drawn now, or the picked file
        // (checked again: it may have changed since it was chosen)
        let upload = match &self.cover {
            Cover::Ready(k) => cover_png(*k).map(|b| {
                Some((
                    b,
                    format!("event-cover-{}.png", COVER_KINDS[*k]),
                    "image/png",
                ))
            }),
            Cover::Picked(path) => std::fs::read(path).ok().and_then(|b| {
                picture_type(&b).map(|(mime, ext)| Some((b, format!("cover.{ext}"), mime)))
            }),
            _ => Some(None),
        };
        let Some(upload) = upload else {
            self.cover_wrong_type = true;
            cx.notify();
            return;
        };
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let server = self.server.clone();
        let event = self.existing.as_ref().map(|e| js(e, "_id").to_owned());
        self.saving = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                let mut body = body;
                if let Some((bytes, name, mime)) = upload {
                    let id = api.upload(&files, "banners", &name, &bytes, mime).await?;
                    body["cover"] = json!(id);
                }
                match event {
                    Some(id) => api.edit_server_event(&server, &id, &body).await,
                    None => api.create_server_event(&server, &body).await,
                }
            },
            |this: &mut Self, r, window, cx| {
                this.saving = false;
                match r {
                    Ok(created) => {
                        window.close_dialog(cx);
                        if this.existing.is_none() {
                            let server = this.server.clone();
                            let event =
                                Some(js(&created, "_id").to_owned()).filter(|e| !e.is_empty());
                            this.state.update(cx, |s, cx| {
                                s.navigate(Route::ServerEvents { server, event }, cx)
                            });
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn pick_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Upload a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.cover_wrong_type = false;
                    this.cover_too_big = false;
                    let head = std::fs::File::open(&path).ok().and_then(|mut f| {
                        use std::io::Read;
                        let mut b = [0u8; 16];
                        f.read(&mut b).ok().map(|n| b[..n].to_vec())
                    });
                    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    let limit = crate::ui::settings::server::layout::upload_limit(
                        this.state.read(cx),
                        "banners",
                    );
                    if head.as_deref().and_then(picture_type).is_none() {
                        this.cover_wrong_type = true;
                    } else if limit > 0 && size > limit {
                        this.cover_too_big = true;
                    } else {
                        this.cover = Cover::Picked(path);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Other events of the server at this time and place, asked once the
    /// typing rests: a warning, never a block.
    fn check_clashes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let location = self.location.read(cx).value().trim().to_owned();
        let where_ = if self.kind == Place::External {
            (!location.is_empty()).then_some((None, Some(location)))
        } else {
            let id = self.chosen_channel(cx);
            (!id.is_empty()).then_some((Some(id), None))
        };
        let (Some(start), Some((channel, location))) = (self.start, where_) else {
            self.clash_key.clear();
            self.clashes.clear();
            return;
        };
        let ends = if self.has_end {
            self.end.map(iso)
        } else {
            None
        };
        let exclude = self.existing.as_ref().map(|e| js(e, "_id").to_owned());
        let pairs: Vec<(&'static str, Option<String>)> = vec![
            ("starts_at", Some(iso(start))),
            ("ends_at", ends),
            ("channel", channel),
            ("location", location),
            ("exclude", exclude),
        ];
        let key = format!("{pairs:?}");
        if key == self.clash_key {
            return;
        }
        self.clash_key = key;
        self.clash_asked += 1;
        let mine = self.clash_asked;
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let server = self.server.clone();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            if this
                .read_with(cx, |this, _| this.clash_asked != mine)
                .unwrap_or(true)
            {
                return;
            }
            let r =
                crate::runtime::run(async move { api.server_event_clashes(&server, &pairs).await })
                    .await;
            let _ = this.update(cx, |this, cx| {
                if this.clash_asked != mine {
                    return;
                }
                // the warning is a help, never a reason to stop
                let list = match r {
                    Ok(Ok(v)) => v
                        .as_array()
                        .cloned()
                        .or_else(|| v.get("events").and_then(Value::as_array).cloned())
                        .unwrap_or_default(),
                    _ => vec![],
                };
                this.clashes = list
                    .iter()
                    .map(|e| js(e, "title").to_owned())
                    .filter(|t| !t.is_empty())
                    .collect();
                cx.notify();
            });
        })
        .detach();
    }
}

fn select_menu<V: 'static>(
    me: WeakEntity<V>,
    options: Vec<(String, String)>,
    current: String,
    on_pick: fn(&mut V, String, &mut Window, &mut Context<V>),
) -> impl Fn(SelectMenu, &mut Window, &mut gpui::App) -> SelectMenu + 'static {
    move |menu, _, _| {
        let mut menu = menu.scrollable(true).max_h(px(320.));
        for (value, label) in options.iter().cloned() {
            let me = me.clone();
            let checked = value == current;
            menu = menu.item(SelectItem::new(label).checked(checked).on_click(
                move |_, window, cx| {
                    let value = value.clone();
                    let _ = me.update(cx, |v, cx| {
                        on_pick(v, value, window, cx);
                        cx.notify();
                    });
                },
            ));
        }
        menu
    }
}

fn flip<V: 'static>(me: &WeakEntity<V>, f: fn(&mut V)) -> impl Fn(&mut Window, &mut App) + 'static {
    let me = me.clone();
    move |_, cx| {
        let _ = me.update(cx, |v, cx| {
            f(v);
            cx.notify();
        });
    }
}

fn set_flag<V: 'static>(
    me: &WeakEntity<V>,
    f: fn(&mut V, bool),
) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    let me = me.clone();
    move |on, _, cx| {
        let _ = me.update(cx, |v, cx| {
            f(v, on);
            cx.notify();
        });
    }
}

impl Render for ServerEventEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.check_clashes(window, cx);
        let p = colors(cx);
        let me = cx.entity();
        let weak = me.downgrade();
        let existing = self.existing.is_some();
        let body = match self.step {
            0 => self.place_step(&p, &weak, window, cx),
            1 => self.info_step(&p, &weak, window, cx),
            2 => self.when_step(&p, &weak),
            3 => self.who_step(&p, &weak, cx),
            4 => self.seats_step(&p, &weak, window, cx),
            _ => self.review_step(&p, cx),
        };
        let failure = |text: String| {
            hrow()
                .w_full()
                .items_start()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(frame::BOX_RADIUS))
                .bg(frame::box_bg())
                .border_1()
                .border_color(frame::box_border())
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_primary)
                .child(Icon::new(L::CircleAlert).size(px(18.)).text_color(p.danger))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::ui::dir_text::says(text)),
                )
        };
        let body = body
            .when_some(self.problem, |d, code| d.child(failure(problem_text(code))))
            .when_some(self.error.clone(), |d, e| d.child(failure(e)));

        let ready = match self.step {
            0 => self.placed && self.place(cx).is_some(),
            _ => !self.title.read(cx).value().trim().is_empty(),
        };
        let w = weak.clone();
        let line = event_parts::steps_line(
            &p,
            vec![
                t("Location").into_owned(),
                t("Event info").into_owned(),
                t("Date and time").into_owned(),
                t("Who sees it").into_owned(),
                t("Seats and reminders").into_owned(),
                t("Review").into_owned(),
            ],
            self.step,
            self.reached,
            move |step, _, cx| {
                let _ = w.update(cx, |this, cx| this.go(step, cx));
            },
        );
        let last = self.step == LAST_STEP;
        let mut f = Frame::new("server-event-editor")
            .steps(line)
            .track_scroll(&self.scroll)
            .max_height(708.)
            .disabled(self.saving)
            .child(body);
        if self.step > 0 {
            f = f.action(
                Action::new(t("Back").into_owned())
                    .variant(ActionVariant::Text)
                    .start()
                    .on_click(act(&me, Self::back)),
            );
        }
        f = if last && !existing {
            f.action(
                Action::new(t_ctx("event editor", "Save draft").into_owned())
                    .variant(ActionVariant::Secondary)
                    .on_click(act(&me, Self::save_draft)),
            )
        } else {
            f.action(Action::cancel().variant(ActionVariant::Secondary))
        };
        f.action(
            Action::new(
                if !last {
                    t("Next")
                } else if existing {
                    t("Save")
                } else {
                    t("Create event")
                }
                .into_owned(),
            )
            .disabled(!ready)
            .loading(self.saving)
            .on_click(act(&me, Self::next)),
        )
    }
}

impl ServerEventEditor {
    /// Another event at this time and place: a warning, never a block.
    fn clash_line(&self, p: &Palette) -> Option<gpui::Div> {
        if self.clashes.is_empty() {
            return None;
        }
        let names = self
            .clashes
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        Some(
            hrow()
                .w_full()
                .items_start()
                .gap(px(8.))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_secondary)
                .child(
                    Icon::new(L::TriangleAlert)
                        .size(px(16.))
                        .text_color(p.warning),
                )
                .child(div().flex_1().min_w_0().child(crate::ui::dir_text::says(tf(
                    "At this time there is another event: {0}.",
                    &[arg(names)],
                )))),
        )
    }

    /// Step 1: where it is.
    fn place_step(
        &mut self,
        p: &Palette,
        weak: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let wide = event_parts::WIDE;
        let hint = |s: String| {
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_muted)
                .child(crate::ui::dir_text::says(s))
        };
        let mut col = v_flex()
            .w_full()
            .gap(px(16.))
            .child(div().w_full().mb(px(8.)).child(event_parts::heading(
                p,
                t("Where is your event?").into_owned(),
                t("So no one gets lost on where to go.").into_owned(),
            )));
        let mut places = v_flex().w_full().gap(px(8.));
        for (kind, id, icon, name, line) in [
            (
                Place::Voice,
                "place-voice",
                L::Volume2,
                t("Voice channel"),
                t("Talk together with voice, video and screen sharing."),
            ),
            (
                Place::Text,
                "place-text",
                L::Hash,
                t("Text channel"),
                t("Meet in the chat, for questions and announcements."),
            ),
            (
                Place::External,
                "place-else",
                L::Globe,
                t("Somewhere else"),
                t("A link, another app or a place in person."),
            ),
        ] {
            let on = self.placed && self.kind == kind;
            let w = weak.clone();
            places = places.child(event_parts::choice(
                p,
                id,
                icon,
                name.into_owned(),
                line.into_owned(),
                on,
                move |_, cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.change_kind(kind);
                        this.problem = None;
                        cx.notify();
                    });
                },
            ));
            if !on {
                continue;
            }
            // what this place needs, right under it
            let channels = self.channels(cx);
            places = places.child(if kind == Place::External {
                event_parts::labelled(
                    p,
                    t("Address or link").into_owned(),
                    true,
                    kit::field("server-event-location", &self.location).render(window, cx),
                )
            } else if channels.is_empty() {
                v_flex().w_full().child(hint(
                    if kind == Place::Voice {
                        t("This server has no voice channel you can see.")
                    } else {
                        t("This server has no text channel you can see.")
                    }
                    .into_owned(),
                ))
            } else {
                let chosen = self.chosen_channel(cx);
                let current = channels
                    .iter()
                    .find(|(id, _)| *id == chosen)
                    .map(|(_, n)| n.clone())
                    .unwrap_or_default();
                frame::select_field(
                    p,
                    "server-event-channel",
                    None,
                    current,
                    wide,
                    select_menu(weak.clone(), channels, chosen, |v: &mut Self, id, _, _| {
                        v.channel = id
                    }),
                )
            });
        }
        col = col.child(places);
        if self.existing.is_none() {
            let mut options = vec![("blank".to_owned(), t("An empty event").into_owned())];
            options.extend(
                TEMPLATES
                    .iter()
                    .map(|t| (t.0.to_owned(), template_text(t.0).0)),
            );
            let current = options
                .iter()
                .find(|(v, _)| *v == self.template)
                .map(|(_, l)| l.clone())
                .unwrap_or_default();
            col = col.child(event_parts::labelled(
                p,
                t("Start from").into_owned(),
                false,
                frame::select_field(
                    p,
                    "server-event-template",
                    None,
                    current,
                    wide,
                    select_menu(
                        weak.clone(),
                        options,
                        self.template.clone(),
                        |v: &mut Self, id, window, cx| v.use_template(&id, window, cx),
                    ),
                ),
            ));
        }
        col
    }

    /// Step 2: what it is about, and its picture.
    fn info_step(
        &mut self,
        p: &Palette,
        _weak: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = p.clone();
        let hint = |s: String| {
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_muted)
                .child(crate::ui::dir_text::says(s))
        };
        let length = self.title.read(cx).value().chars().count();

        let col = v_flex()
            .w_full()
            .gap(px(16.))
            .child(event_parts::heading(
                &p,
                t("What's your event about?").into_owned(),
                t("Fill out the details of your event.").into_owned(),
            ))
            .child(
                event_parts::labelled(
                    &p,
                    t("Event topic").into_owned(),
                    true,
                    kit::field("server-event-title", &self.title).render(window, cx),
                )
                // the count shows when the end is near
                .when(length > 80, |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(if length >= 90 { p.warning } else { p.fg_muted })
                            .child(format!("{length}/100")),
                    )
                }),
            )
            .child(event_parts::labelled(
                &p,
                t("Description").into_owned(),
                false,
                crate::ui::kit::text_field::textarea_field(
                    "server-event-description",
                    &self.description,
                    crate::ui::kit::text_field::FieldLook::default(),
                    window,
                    cx,
                ),
            ));

        // Cover: an own picture or a ready one, never both
        let has_cover = self.cover != Cover::None;
        let dashed = p.fg_primary.opacity(0.22);
        let dashed_hover = p.fg_primary.opacity(0.4);
        let cover_el = |cover: &Cover| -> AnyElement {
            match cover {
                // (lane detailA) the field's corners: GPUI clips children square
                Cover::Ready(k) => drawn_cover(*k, false)
                    .rounded(px(crate::ui::kit::shape::field()))
                    .into_any_element(),
                Cover::Stored(url) => img(SharedString::from(url.clone()))
                    .size_full()
                    .rounded(px(crate::ui::kit::shape::field()))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                Cover::Picked(path) => img(path.clone())
                    .size_full()
                    .rounded(px(crate::ui::kit::shape::field()))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                Cover::None => v_flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .child(Icon::new(L::Image).size(px(28.)))
                    .child(t("No cover yet").into_owned())
                    .into_any_element(),
            }
        };
        let own = matches!(self.cover, Cover::Picked(_) | Cover::Stored(_));
        let mut covers = hrow().w_full().gap(px(8.));
        for (i, kind) in COVER_KINDS.iter().enumerate() {
            let chosen = self.cover == Cover::Ready(i);
            covers = covers.child(
                div()
                    .id(SharedString::from(format!("server-event-cover-{kind}")))
                    .flex_1()
                    .min_w_0()
                    .p(px(2.))
                    .rounded(px(8.))
                    .border_2()
                    .border_color(if chosen {
                        p.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cover = if this.cover == Cover::Ready(i) {
                            Cover::None
                        } else {
                            Cover::Ready(i)
                        };
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w_full()
                            .h(px(40.))
                            .rounded(px(6.))
                            .overflow_hidden()
                            .bg(p.bg_input)
                            .child(drawn_cover(i, false).rounded(px(6.))),
                    ),
            );
        }
        // the picture beside its buttons, the ready ones in a row under it
        let mut cover_panel = v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                hrow()
                    .w_full()
                    .gap(px(if event_parts::tight() {
                        12.
                    } else {
                        event_parts::WIDE - 2. * event_parts::HALF
                    }))
                    .items_center()
                    // no room for the buttons beside it: under it
                    .when(event_parts::tight(), |d| {
                        if is_rtl() {
                            d.flex_col().items_end()
                        } else {
                            d.flex_col().items_start()
                        }
                    })
                    .child(
                        div()
                            .id("server-event-cover-preview")
                            .w(px(event_parts::half()))
                            .h(px(event_parts::half() * 9. / 16.))
                            .flex_none()
                            .rounded(px(crate::ui::kit::shape::field()))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.bg_input)
                            .cursor_pointer()
                            .when(!has_cover, |d| {
                                d.border_1()
                                    .border_dashed()
                                    .border_color(dashed)
                                    .hover(move |d| d.border_color(dashed_hover))
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick_cover(window, cx)),
                            )
                            .child(cover_el(&self.cover)),
                    )
                    .child(
                        v_flex()
                            .map(|d| {
                                if event_parts::tight() {
                                    d.w_full()
                                } else {
                                    d.flex_1()
                                }
                            })
                            .min_w_0()
                            .gap(px(8.))
                            .child(hint(
                                t("We recommend an image at least 1280 px wide and 720 px tall.")
                                    .into_owned(),
                            ))
                            .child(
                                hrow()
                                    .flex_wrap()
                                    .gap(px(4.))
                                    .items_center()
                                    .child(
                                        parts::button(
                                            &p,
                                            "server-event-cover-upload",
                                            if own {
                                                t("Change picture")
                                            } else {
                                                t("Upload a picture")
                                            }
                                            .into_owned(),
                                            parts::Variant::Tonal,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.pick_cover(window, cx)
                                            }),
                                        ),
                                    )
                                    .when(has_cover, |d| {
                                        d.child(
                                            parts::icon_button(
                                                &p,
                                                "server-event-cover-remove",
                                                L::Trash,
                                                t("Remove").into_owned(),
                                                parts::Variant::Text,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.cover = Cover::None;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                    }),
                            ),
                    ),
            )
            .child(covers);
        if self.cover_wrong_type {
            cover_panel = cover_panel.child(hint(
                t("This file is not a picture. Choose a PNG, JPEG, GIF or WebP file.").into_owned(),
            ));
        }
        if self.cover_too_big {
            cover_panel = cover_panel.child(hint(
                t("This picture is too large. Choose a smaller one.").into_owned(),
            ));
        }
        col.child(event_parts::labelled(
            &p,
            t("Cover image").into_owned(),
            true,
            cover_panel,
        ))
    }

    /// Step 3: when it is, and whether it comes again.
    fn when_step(&mut self, p: &Palette, weak: &WeakEntity<Self>) -> gpui::Div {
        let p = p.clone();
        let weak = weak.clone();
        let wide = event_parts::WIDE;
        let active = self.active();
        let mut col = v_flex()
            .w_full()
            .gap(px(16.))
            .child(event_parts::heading(
                &p,
                t("When is it?").into_owned(),
                t("The start, the end and how often it comes again.").into_owned(),
            ))
            .child(date_time_look(
                &p,
                DateFieldProps {
                    id: "server-event-start",
                    label: String::new(),
                    value: self.start,
                    min: (!active).then(Local::now),
                    disabled: active,
                    helper: active
                        .then(|| t("It has started, so the start stays as it is.").into_owned()),
                    error: None,
                    pick: self.start_pick,
                },
                When::Halves(t("Start date").into_owned(), t("Start time").into_owned()),
                weak.clone(),
                |v: &mut Self| &mut v.start_pick,
                Self::set_start,
            ));
        if self.has_end {
            col = col.child(date_time_look(
                &p,
                DateFieldProps {
                    id: "server-event-end",
                    label: String::new(),
                    value: self.end,
                    min: self.start,
                    disabled: false,
                    helper: None,
                    error: None,
                    pick: self.end_pick,
                },
                When::Halves(t("End date").into_owned(), t("End time").into_owned()),
                weak.clone(),
                |v: &mut Self| &mut v.end_pick,
                Self::set_end,
            ));
        }
        let mut end_row = parts::row("server-event-has-end", t("Set an end time").into_owned())
            .on_click(flip(&weak, |v: &mut Self| v.has_end = !v.has_end))
            .control(parts::toggle(
                &p,
                "server-event-has-end-toggle",
                self.has_end,
                set_flag(&weak, |v: &mut Self, on| v.has_end = on),
            ));
        if !self.has_end {
            end_row = end_row.description(
                t("Without an end time it ends 12 hours after it starts, or when a manager ends it.").into_owned(),
            );
        }
        let repeats: Vec<(String, String)> = REPEATS
            .iter()
            .map(|(v, l)| (v.to_string(), t(l).into_owned()))
            .collect();
        let repeat_label = repeats
            .iter()
            .find(|(v, _)| *v == self.repeat)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        col.child(parts::untitled().row(end_row).render(&p))
            .child(event_parts::labelled(
                &p,
                t("Event frequency").into_owned(),
                true,
                frame::select_field(
                    &p,
                    "server-event-repeat",
                    None,
                    repeat_label,
                    wide,
                    select_menu(
                        weak.clone(),
                        repeats,
                        self.repeat.clone(),
                        |v: &mut Self, r, _, _| v.repeat = r,
                    ),
                ),
            ))
    }

    /// Step 4: who sees it, and who helps with it.
    fn who_step(
        &mut self,
        p: &Palette,
        weak: &WeakEntity<Self>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = p.clone();
        let weak = weak.clone();
        let mut col = v_flex().w_full().gap(px(16.)).child(event_parts::heading(
            &p,
            t("Who sees your event?").into_owned(),
            t("Everyone, some roles, or only the people you invite.").into_owned(),
        ));
        if self.invited_only {
            col = col.child(event_parts::hint(
                &p,
                t("Only the invited people see this event.").into_owned(),
            ));
        } else {
            let options = [
                (
                    Visibility::Place,
                    t("Everyone who sees its place"),
                    t("Members who can open the channel."),
                ),
                (
                    Visibility::Roles,
                    t("Some roles"),
                    t("The roles you choose, and the organisers."),
                ),
                (
                    Visibility::Invited,
                    t("Invited only"),
                    t(
                        "Only they and the organisers see this event. Nobody else learns that it exists.",
                    ),
                ),
            ];
            let (now, line) = options
                .iter()
                .find(|(v, ..)| *v == self.visibility)
                .map(|(_, name, line)| (name.to_string(), line.to_string()))
                .unwrap_or_default();
            let names = options
                .iter()
                .map(|(v, name, _)| (v.key().to_owned(), name.to_string()))
                .collect();
            col = col.child(
                event_parts::labelled(
                    &p,
                    t("Who sees it").into_owned(),
                    true,
                    frame::select_field(
                        &p,
                        "server-event-visibility",
                        None,
                        now,
                        event_parts::WIDE,
                        select_menu(
                            weak.clone(),
                            names,
                            self.visibility.key().to_owned(),
                            |v: &mut Self, key, _, _| {
                                v.visibility = match key.as_str() {
                                    "Roles" => Visibility::Roles,
                                    "Invited" => Visibility::Invited,
                                    _ => Visibility::Place,
                                };
                                v.problem = None;
                            },
                        ),
                    ),
                )
                .child(event_parts::hint(&p, line)),
            );
            if self.visibility == Visibility::Invited {
                col = col.child(self.invited.clone());
            }
            if self.visibility == Visibility::Roles {
                let mut roles: Vec<(String, String, i64)> = self
                    .state
                    .read(cx)
                    .store
                    .servers
                    .get(&self.server)
                    .map(|sv| {
                        sv.roles
                            .iter()
                            .map(|(id, r)| (id.clone(), r.name.clone(), r.rank))
                            .collect()
                    })
                    .unwrap_or_default();
                roles.sort_by_key(|r| r.2);
                let mut list = v_flex()
                    .id("server-event-roles")
                    .w_full()
                    .gap(px(4.))
                    .max_h(px(124.))
                    .overflow_y_scroll();
                for (id, name, _) in roles {
                    let checked = self.roles.contains(&id);
                    let w = weak.clone();
                    list = list.child(kit::checkbox(
                        SharedString::from(format!("role-{id}")),
                        checked,
                        false,
                        name,
                        cx,
                        move |on, _, cx| {
                            let id = id.clone();
                            let _ = w.update(cx, |this, cx| {
                                this.roles.retain(|r| *r != id);
                                if on {
                                    this.roles.push(id);
                                }
                                cx.notify();
                            });
                        },
                    ));
                }
                col = col.child(list);
            }
        }
        col.when(self.can_manage(cx), |d| {
            d.child(
                event_parts::labelled(
                    &p,
                    t("Helpers").into_owned(),
                    false,
                    event_parts::hint(
                        &p,
                        t("Helpers can change this event and manage who comes, without managing the server's other events.").into_owned(),
                    ),
                )
                .child(self.helpers.clone()),
            )
        })
    }

    /// Step 5: how many can come, who sees their names, and when they are
    /// reminded.
    fn seats_step(
        &mut self,
        p: &Palette,
        weak: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = p.clone();
        let weak = weak.clone();
        let lists: Vec<(String, String)> = ATTENDEE_LISTS
            .iter()
            .map(|(v, l)| (v.to_string(), t(l).into_owned()))
            .collect();
        let list_label = lists
            .iter()
            .find(|(v, _)| *v == self.attendee_list)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        let limit = parts::untitled().row(
            parts::row("server-event-limited", t("Seat limit").into_owned())
                .description(t("After it, people join a waiting list in order.").into_owned())
                .on_click(flip(&weak, |v: &mut Self| v.limited = !v.limited))
                .control(parts::toggle(
                    &p,
                    "server-event-limited-toggle",
                    self.limited,
                    set_flag(&weak, |v: &mut Self, on| v.limited = on),
                )),
        );
        // the number and its waiting list side by side
        let seats = self.limited.then(|| {
            hrow()
                .w_full()
                .items_end()
                .gap(px(event_parts::WIDE - 2. * event_parts::HALF))
                .child(
                    div().w(px(event_parts::half())).flex_none().child(
                        kit::field("server-event-seats", &self.seats)
                            .label(t("Seats").into_owned())
                            .card()
                            .render(window, cx),
                    ),
                )
                .child(
                    hrow()
                        .id("server-event-waitlist")
                        .flex_1()
                        .min_w_0()
                        .h(px(44.))
                        .gap(px(8.))
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .on_click({
                            let f = flip(&weak, |v: &mut Self| v.waitlist = !v.waitlist);
                            move |_, window, cx| f(window, cx)
                        })
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .text_color(p.fg_primary)
                        .child(
                            div()
                                .min_w_0()
                                .child(crate::ui::dir_text::says(t("Waiting list"))),
                        )
                        .child(parts::toggle(
                            &p,
                            "server-event-waitlist-toggle",
                            self.waitlist,
                            set_flag(&weak, |v: &mut Self, on| v.waitlist = on),
                        )),
                )
        });
        // Reminders: the chosen ones have the accent border
        let mut reminders = vec![];
        for minutes in REMINDER_CHOICES {
            let on = self.reminders.contains(&minutes);
            let full = !on && self.reminders.len() >= MAX_REMINDERS;
            let w = weak.clone();
            reminders.push(event_parts::tile(
                &p,
                SharedString::from(format!("server-event-reminder-{minutes}")),
                None,
                tf("{0} before", &[arg(reminder_span(minutes))]),
                on,
                full,
                None,
                move |_, cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.reminders.retain(|m| *m != minutes);
                        if !on && this.reminders.len() < MAX_REMINDERS {
                            this.reminders.push(minutes);
                        }
                        cx.notify();
                    });
                },
            ));
        }
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(event_parts::heading(
                &p,
                t("How many can come?").into_owned(),
                t("Seats, names and reminders. It can stay as it is.").into_owned(),
            ))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .child(limit.render(&p))
                    .children(seats),
            )
            .child(event_parts::labelled(
                &p,
                t("Who sees the names of the people coming").into_owned(),
                false,
                frame::select_field(
                    &p,
                    "server-event-attendee-list",
                    None,
                    list_label,
                    event_parts::WIDE,
                    select_menu(
                        weak.clone(),
                        lists,
                        self.attendee_list.clone(),
                        |v: &mut Self, a, _, _| v.attendee_list = a,
                    ),
                ),
            ))
            .child(
                event_parts::labelled(
                    &p,
                    t("Remind the people who are coming").into_owned(),
                    false,
                    event_parts::hint(
                        &p,
                        t("Up to 3. Each person can switch reminders off for themselves.")
                            .into_owned(),
                    ),
                )
                .child(event_parts::tiles(reminders)),
            )
    }

    /// The last step: the event as its members will see it.
    fn review_step(&mut self, p: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let start = self.start.unwrap_or(self.initial_start);
        let ends = if self.has_end { self.end } else { None };
        let when = crate::ui::pages::events::event_when(&json!({
            "starts_at": iso(start),
            "ends_at": ends.map(iso),
        }));
        let (place_icon, place) = if self.kind == Place::External {
            (L::Globe, self.location.read(cx).value().trim().to_owned())
        } else {
            let id = self.chosen_channel(cx);
            let name = self
                .channels(cx)
                .into_iter()
                .find(|(c, _)| *c == id)
                .map(|(_, n)| n)
                .unwrap_or_default();
            (
                if self.kind == Place::Voice {
                    L::Volume2
                } else {
                    L::Hash
                },
                name,
            )
        };
        let title = self.title.read(cx).value().trim().to_owned();
        let description = self.description.read(cx).value().trim().to_owned();
        let sees = match self.visibility {
            Visibility::Place => t("Everyone who sees its place"),
            Visibility::Roles => t("Some roles"),
            Visibility::Invited => t("Invited only"),
        };
        let mut facts = v_flex()
            .w_full()
            .gap(px(6.))
            .child(event_parts::fact(p, place_icon, place));
        if self.repeat != "None" {
            let word = REPEATS
                .iter()
                .find(|(v, _)| *v == self.repeat)
                .map(|(_, l)| t(l).into_owned())
                .unwrap_or_default();
            facts = facts.child(event_parts::fact(p, L::RefreshCw, word));
        }
        facts = facts.child(event_parts::fact(p, L::Eye, sees.into_owned()));
        if let Some(n) = self.seat_count(cx).filter(|_| self.limited) {
            facts = facts.child(event_parts::fact(
                p,
                L::Users,
                format!(
                    "{}: {}",
                    t("Seats"),
                    zrzur_i18n::current().format_number(zrzur_i18n::Arg::Int(n))
                ),
            ));
        }
        let radius = px(frame::BOX_RADIUS);
        let picture: AnyElement = match &self.cover {
            Cover::Ready(k) => drawn_cover(*k, false).rounded_t(radius).into_any_element(),
            Cover::Stored(url) => img(SharedString::from(url.clone()))
                .size_full()
                .rounded_t(radius)
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Cover::Picked(path) => img(path.clone())
                .size_full()
                .rounded_t(radius)
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Cover::None => div().into_any_element(),
        };
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(event_parts::heading(
                p,
                t("Here's a preview of your event.").into_owned(),
                t("This is how members will see it.").into_owned(),
            ))
            .child(
                v_flex()
                    .w_full()
                    .rounded(radius)
                    .bg(frame::box_bg())
                    .border_1()
                    .border_color(frame::box_border())
                    .child(
                        div()
                            .w_full()
                            .flex_none()
                            .h(px(event_parts::COVER))
                            .overflow_hidden()
                            .child(picture),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .p(px(16.))
                            .gap(px(8.))
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(14.))
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_text)
                                    .child(crate::ui::dir_text::says_line(when)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(20.))
                                    .line_height(px(26.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.header_primary)
                                    .child(crate::ui::dir_text::auto_at(title, is_rtl())),
                            )
                            .when(!description.is_empty(), |d| {
                                d.child(
                                    div()
                                        .w_full()
                                        .text_size(px(14.))
                                        .line_height(px(20.))
                                        .text_color(p.fg_secondary)
                                        .line_clamp(3)
                                        .child(crate::ui::dir_text::auto_at(description, is_rtl())),
                                )
                            })
                            .child(facts),
                    ),
            )
            .children(self.clash_line(p))
    }
}

// ------------------------------------------------------------ dev

/// `modal calendar-entry [entry-id]`, `modal event-editor <server> [event]`.
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    match name {
        "calendar-entry" => {
            open_calendar_entry(window, cx, state, args.first().cloned(), None);
        }
        "events-window" => super::events_window::open(
            window,
            cx,
            state,
            &args.first().cloned().unwrap_or_default(),
        ),
        "event-editor" => {
            let server = args.first().cloned().unwrap_or_default();
            match args.get(1).cloned() {
                None => {
                    open_server_event_editor(window, cx, state, &server, None);
                }
                Some(event) => {
                    let Some(api) = state.read(cx).api.clone() else {
                        return true;
                    };
                    let state = state.clone();
                    let handle = window.window_handle();
                    cx.spawn(async move |cx| {
                        let sv = server.clone();
                        let r =
                            crate::runtime::run(async move { api.server_event(&sv, &event).await })
                                .await;
                        let event = match r {
                            Ok(Ok(v)) => Some(v.get("event").cloned().unwrap_or(v)),
                            _ => None,
                        };
                        let _ = handle.update(cx, |_, window, cx| {
                            open_server_event_editor(window, cx, &state, &server, event);
                        });
                    })
                    .detach();
                }
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert!(location_is_safe("Room 5: second floor"));
        assert!(location_is_safe("https://example.org"));
        assert!(!location_is_safe("javascript:alert(1)"));
        assert!(!location_is_safe("mailto:x@y"));
    }

    #[test]
    fn covers_draw() {
        assert!(cover_png(0).is_some_and(|b| b.starts_with(b"\x89PNG")));
        assert_eq!(cover_kind_for("01ABC"), cover_kind_for("01ABC"));
    }
}

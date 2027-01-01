//! (lane pages) The month and week calendar of events, ported from
//! `src/interface/events/EventCalendar.tsx` and `calendarDays.ts`.
//!
//! One [`EventCalendar`] entity per page: a server's events
//! (`GET /servers/:id/events?from&to`) or yours in every server
//! (`GET /users/@me/events?from&to&limit=200`).

use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::super::home_kit::{self as kit, hrow, tok};
use super::super::settings::parts::{self, Row, Variant, untitled};
use super::events::{self, EventStore, js, starts_ms, status};
use crate::state::AppState;

/// At most this many events in a day of the month view
const CELL_EVENTS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Month,
    Week,
}

/// Whose events the calendar shows.
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    Server(String),
    Mine,
}

/// `weekStartsOn`: what `Intl.Locale(…).weekInfo` says for the app's
/// languages: Sunday in English, Saturday in Arabic, Monday elsewhere.
pub fn week_starts_on() -> u32 {
    match zrzur_i18n::locale().code() {
        "en" => 0,
        "ar" => 6,
        _ => 1,
    }
}

fn weekday0(d: NaiveDate) -> u32 {
    d.weekday().num_days_from_sunday()
}

/// `weekOf`
fn week_of(d: NaiveDate, start: u32) -> Vec<NaiveDate> {
    let back = (weekday0(d) + 7 - start) % 7;
    let first = d - Duration::days(back as i64);
    (0..7).map(|i| first + Duration::days(i)).collect()
}

/// `monthWeeks`: whole weeks that cover the month.
fn month_weeks(d: NaiveDate, start: u32) -> Vec<Vec<NaiveDate>> {
    let first = d.with_day(1).unwrap_or(d);
    let next = if first.month() == 12 {
        NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1)
    }
    .unwrap_or(first);
    let last = next - Duration::days(1);
    let mut weeks = vec![];
    let mut week = week_of(first, start);
    while week[0] <= last {
        let next_start = week[0] + Duration::days(7);
        weeks.push(week);
        week = week_of(next_start, start);
    }
    weeks
}

fn chrono_locale() -> chrono::Locale {
    use chrono::Locale as C;
    match zrzur_i18n::locale().code() {
        "ar" => C::ar_SA,
        "de" => C::de_DE,
        "fr" => C::fr_FR,
        "es" => C::es_ES,
        "ru" => C::ru_RU,
        "zh-Hans" => C::zh_CN,
        _ => C::en_GB,
    }
}

fn f(d: NaiveDate, pattern: &str) -> String {
    let pattern = crate::ui::time::intl_pattern(pattern);
    crate::ui::dir_text::line(crate::ui::time::intl_tidy(
        d.format_localized(&pattern, chrono_locale())
            .to_string()
            .trim()
            .to_owned(),
    ))
    .to_string()
}

/// `calendarTitle`: "November 2026", or a week "16 – 22 Nov 2026".
fn title(view: View, anchor: NaiveDate, start: u32) -> String {
    let zh = zrzur_i18n::locale().code() == "zh-Hans";
    match view {
        View::Month => crate::ui::time::month_title(anchor.year(), anchor.month()),
        View::Week => {
            let w = week_of(anchor, start);
            if zh {
                format!("{} – {}", f(w[0], "%Y年%-m月%-d日"), f(w[6], "%-m月%-d日"))
            } else if w[0].month() == w[6].month() {
                format!("{} – {}", f(w[0], "%-d"), f(w[6], "%-d %b %Y"))
            } else {
                format!("{} – {}", f(w[0], "%-d %b"), f(w[6], "%-d %b %Y"))
            }
        }
    }
}

/// `longDay`: "Monday, 16 November".
pub(crate) fn long_day(d: NaiveDate) -> String {
    match zrzur_i18n::locale().code() {
        "zh-Hans" => f(d, "%-m月%-d日%A"),
        "de" => f(d, "%A, %-d. %B"),
        "es" => f(d, "%A, %-d de %B"),
        "en" => f(d, "%A %-d %B"),
        _ => f(d, "%A %-d %B"),
    }
}

fn day_of(v: &Value) -> NaiveDate {
    events::local(starts_ms(v)).date_naive()
}

pub struct EventCalendar {
    state: Entity<AppState>,
    store: Entity<EventStore>,
    source: Source,
    view: View,
    anchor: NaiveDate,
    chosen: NaiveDate,
    /// the range asked for and the ids it gave
    asked: Option<(NaiveDate, NaiveDate)>,
    ids: Vec<String>,
    loading: bool,
    error: Option<String>,
    /// filter from the page's search (`eventMatches`)
    pub filter: Option<std::rc::Rc<dyn Fn(&Value) -> bool>>,
    /// what is typed in the page's search: tournaments follow it too
    pub search: String,
    /// your own entries and the tournaments you added (synced `calendar`)
    extras: Vec<Extra>,
    extras_asked: bool,
}

/// `CalendarExtra`: a tournament you added, or an entry of your own.
#[derive(Clone)]
struct Extra {
    id: String,
    personal: bool,
    starts: i64,
    title: String,
    detail: Option<String>,
    server: Option<String>,
}

/// The synced `calendar`: tournaments (for your own calendar only) and
/// your own entries.
fn read_extras(json: &str, tournaments: bool) -> Vec<Extra> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return vec![];
    };
    let mut out = vec![];
    if tournaments && let Some(map) = v.get("tournaments").and_then(Value::as_object) {
        for (id, item) in map {
            let Some(starts) = events::parse_ms(js(item, "starts_at")) else {
                continue;
            };
            out.push(Extra {
                id: id.clone(),
                personal: false,
                starts,
                title: js(item, "name").unwrap_or_default().to_owned(),
                detail: js(item, "game")
                    .filter(|g| !g.is_empty())
                    .map(str::to_owned),
                server: js(item, "server").map(str::to_owned),
            });
        }
    }
    if let Some(map) = v.get("entries").and_then(Value::as_object) {
        for (id, item) in map {
            let Some(starts) = events::parse_ms(js(item, "starts_at")) else {
                continue;
            };
            out.push(Extra {
                id: id.clone(),
                personal: true,
                starts,
                title: js(item, "title").unwrap_or_default().to_owned(),
                detail: js(item, "note")
                    .filter(|g| !g.is_empty())
                    .map(str::to_owned),
                server: None,
            });
        }
    }
    out
}

impl EventCalendar {
    pub fn new(state: Entity<AppState>, source: Source, cx: &mut Context<Self>) -> Self {
        let store = events::shared_store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let today = Local::now().date_naive();
        Self {
            state,
            store,
            source,
            view: View::Month,
            anchor: today,
            chosen: today,
            asked: None,
            ids: vec![],
            loading: false,
            error: None,
            filter: None,
            search: String::new(),
            extras: vec![],
            extras_asked: false,
        }
    }

    /// Reads the synced `calendar` again (after an entry was added or changed).
    fn load_extras(&mut self, cx: &mut Context<Self>) {
        self.extras_asked = true;
        let tournaments = matches!(self.source, Source::Mine);
        kit::load(
            &self.state,
            cx,
            |api| async move { api.fetch_settings(&["calendar"]).await },
            move |this: &mut Self, r, cx| {
                if let Ok(settings) = r {
                    this.extras = settings
                        .get("calendar")
                        .map(|(_, json)| read_extras(json, tournaments))
                        .unwrap_or_default();
                    cx.notify();
                }
            },
        );
    }

    /// `openExtra` / `addOn`: the calendar entry dialog; the extras are read
    /// again when it closes.
    fn open_entry(
        &mut self,
        id: Option<String>,
        day: Option<NaiveDate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry =
            crate::ui::modals::events::open_calendar_entry(window, cx, &self.state, id, day);
        cx.observe_release(&entry, |this, _, cx| this.load_extras(cx))
            .detach();
    }

    fn open_extra(&mut self, extra: &Extra, window: &mut Window, cx: &mut Context<Self>) {
        if extra.personal {
            self.open_entry(Some(extra.id.clone()), None, window, cx);
        } else if let Some(server) = extra.server.clone() {
            super::tournaments::open_tournament(&self.state, &server, &extra.id, cx);
        }
    }

    fn extras_on(&self, day: NaiveDate) -> Vec<Extra> {
        let q = self.search.trim().to_lowercase();
        let mut list: Vec<Extra> = self
            .extras
            .iter()
            .filter(|e| events::local(e.starts).date_naive() == day)
            .filter(|e| e.personal || q.is_empty() || e.title.to_lowercase().contains(&q))
            .cloned()
            .collect();
        list.sort_by_key(|e| e.starts);
        list
    }

    pub fn set_source(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source != source {
            self.source = source;
            self.asked = None;
            self.ids.clear();
            self.extras_asked = false;
            cx.notify();
        }
    }

    fn range(&self) -> (Vec<NaiveDate>, NaiveDate, NaiveDate) {
        let start = week_starts_on();
        let days: Vec<NaiveDate> = match self.view {
            View::Week => week_of(self.anchor, start),
            View::Month => month_weeks(self.anchor, start)
                .into_iter()
                .flatten()
                .collect(),
        };
        let from = days[0];
        let to = days[days.len() - 1] + Duration::days(1);
        (days, from, to)
    }

    fn ensure(&mut self, cx: &mut Context<Self>) {
        if !self.extras_asked {
            self.load_extras(cx);
        }
        let (_, from, to) = self.range();
        if self.asked == Some((from, to)) {
            return;
        }
        self.asked = Some((from, to));
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some((from, to)) = self.asked else { return };
        let iso = |d: NaiveDate| {
            let t = Local
                .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default())
                .earliest()
                .unwrap_or_else(Local::now);
            t.with_timezone(&chrono::Utc)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        };
        let (from_s, to_s) = (iso(from), iso(to));
        let server = match &self.source {
            Source::Server(s) => Some(s.clone()),
            Source::Mine => None,
        };
        self.loading = true;
        self.error = None;
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                match server {
                    Some(s) => api.server_events_between(&s, &from_s, &to_s).await,
                    None => api.my_events_between(&from_s, &to_s, 200).await,
                }
            },
            move |this: &mut Self, r, cx| {
                this.loading = false;
                if this.asked != Some((from, to)) {
                    return;
                }
                match r {
                    Ok(list) => {
                        this.ids = this.store.update(cx, |s, cx| {
                            cx.notify();
                            s.apply_range(&list)
                        })
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `moveAnchor` and the chosen day following into the new span.
    fn step(&mut self, step: i32, cx: &mut Context<Self>) {
        let next = match self.view {
            View::Week => self.anchor + Duration::days(7 * step as i64),
            View::Month => {
                let m0 = self.anchor.year() * 12 + self.anchor.month0() as i32 + step;
                NaiveDate::from_ymd_opt(m0.div_euclid(12), (m0.rem_euclid(12) + 1) as u32, 1)
                    .unwrap_or(self.anchor)
            }
        };
        self.anchor = next;
        let (days, ..) = self.range();
        if !days.contains(&self.chosen) {
            self.chosen = match self.view {
                View::Week => next,
                View::Month => next.with_day(1).unwrap_or(next),
            };
        }
        cx.notify();
    }

    /// The events in the range, without drafts, through the filter.
    fn events(&self, from: NaiveDate, to: NaiveDate, cx: &Context<Self>) -> Vec<Value> {
        let store = self.store.read(cx);
        let s = self.state.read(cx);
        let mut ids: Vec<String> = self.ids.clone();
        // events made after the load show too
        let known: Vec<Value> = match &self.source {
            Source::Server(sv) => store.for_server(sv),
            Source::Mine => s
                .store
                .servers
                .keys()
                .flat_map(|sv| store.for_server(sv))
                .collect(),
        };
        for e in &known {
            let d = day_of(e);
            if d >= from && d < to {
                ids.push(js(e, "_id").unwrap_or_default().to_owned());
            }
        }
        ids.sort();
        ids.dedup();
        let mut list: Vec<Value> = ids
            .iter()
            .filter_map(|id| store.get(id).cloned())
            .filter(|e| status(e) != "Draft")
            .filter(|e| match &self.source {
                Source::Mine => js(e, "server").is_some_and(|sv| s.store.servers.contains_key(sv)),
                Source::Server(_) => true,
            })
            .filter(|e| self.filter.as_ref().is_none_or(|f| f(e)))
            .collect();
        list.sort_by_key(starts_ms);
        list
    }
}

impl Render for EventCalendar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure(cx);
        let p = crate::ui::colors(cx);
        let start = week_starts_on();
        let (days, from, to) = self.range();
        let events = self.events(from, to, cx);
        let today = Local::now().date_naive();
        let this = cx.entity().downgrade();
        let rtl = crate::ui::is_rtl();
        let line = tok::rgba(240, 241, 248, 0.06);

        // the bar: arrows, the month, then Add, Today and Month/Week
        let arrow = |id: &'static str, icon: &'static str, step: i32| {
            let this = this.clone();
            parts::button(&p, id, "", Variant::Text)
                .child(kit::icon(icon, 16., tok::fg_secondary()))
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| v.step(step, cx));
                })
        };
        // the drawn carets turn round in right-to-left on their own
        let (back, fwd) = ("caret-left", "caret-right");
        let today_btn = {
            let this = this.clone();
            parts::button(
                &p,
                "calendar-today",
                t_ctx("calendar", "Today").into_owned(),
                Variant::Text,
            )
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |v, cx| {
                    v.anchor = Local::now().date_naive();
                    v.chosen = v.anchor;
                    cx.notify();
                });
            })
        };
        let add_btn = {
            let this = this.clone();
            let chosen = self.chosen;
            parts::icon_button(
                &p,
                "calendar-add",
                gpui_kit_assets::IconName::Plus,
                t("Add to this day").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, window, cx| {
                let _ = this.update(cx, |v, cx| v.open_entry(None, Some(chosen), window, cx));
            })
        };
        let seg_this = this.clone();
        let segmented = parts::segmented(
            &p,
            "calendar-view",
            &self.view,
            vec![
                (
                    View::Month,
                    t_ctx("calendar", "Month").into_owned().into(),
                    None,
                ),
                (
                    View::Week,
                    t_ctx("calendar", "Week").into_owned().into(),
                    None,
                ),
            ],
            move |v, _, cx| {
                let _ = seg_this.update(cx, |c, cx| {
                    c.view = v;
                    cx.notify();
                });
            },
        );
        let bar = hrow()
            .items_center()
            .gap(px(8.))
            .min_w_0()
            .child(
                hrow()
                    .flex_none()
                    .gap(px(2.))
                    .child(arrow("calendar-previous", back, -1))
                    .child(arrow("calendar-next", fwd, 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(18.))
                    .line_height(px(28.))
                    .font_weight(FontWeight(650.))
                    .text_color(tok::header_primary())
                    .child(title(self.view, self.anchor, start)),
            )
            .child(
                hrow()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(add_btn)
                    .child(today_btn)
                    .child(segmented),
            );

        // the grid
        let weeks: Vec<&[NaiveDate]> = days.chunks(7).collect();
        let mut grid = v_flex()
            .rounded(px(crate::ui::kit::shape::card()))
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::card_border())
            .shadow(kit::card_lift())
            .overflow_hidden()
            .when(self.loading, |d| d.opacity(0.7));
        let mut head = hrow();
        for d in weeks[0] {
            head = head.child(
                kit::start(div())
                    .flex_1()
                    .min_w_0()
                    .pt(px(10.))
                    .px(px(10.))
                    .pb(px(8.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_muted())
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(f(*d, "%a")),
            );
        }
        grid = grid.child(head);
        for week in weeks {
            let mut row = hrow().border_t_1().border_color(line);
            for (i, d) in week.iter().enumerate() {
                let key = *d;
                let list: Vec<&Value> = events.iter().filter(|e| day_of(e) == key).collect();
                let outside = self.view == View::Month && d.month() != self.anchor.month();
                let chosen = self.chosen == key;
                let is_today = today == key;
                let extras = self.extras_on(key);
                let total = list.len() + extras.len();
                // events and extras together, by time
                let mut items: Vec<(i64, Option<&Value>, Option<Extra>)> = list
                    .iter()
                    .map(|e| (starts_ms(e), Some(*e), None))
                    .chain(extras.into_iter().map(|x| (x.starts, None, Some(x))))
                    .collect();
                items.sort_by_key(|i| i.0);
                if self.view == View::Month {
                    items.truncate(CELL_EVENTS);
                }
                let mut chips = v_flex().gap(px(3.)).min_w_0();
                for (_, ev, extra) in items {
                    if let Some(x) = extra {
                        chips = chips.child(self.extra_chip(x, this.clone()));
                        continue;
                    }
                    let Some(e) = ev else { continue };
                    let id = js(e, "_id").unwrap_or_default().to_owned();
                    let server = js(e, "server").unwrap_or_default().to_owned();
                    let mine = self
                        .store
                        .read(cx)
                        .answer_of(&id)
                        .is_some_and(|a| a.answer != "NotGoing");
                    let live = status(e) == "Active";
                    let off = status(e) == "Cancelled";
                    let st = self.state.clone();
                    let week_view = self.view == View::Week;
                    let time = div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_color(tok::fg_muted())
                        .when(live, |d| {
                            d.child(div().size(px(6.)).rounded_full().bg(tok::success()))
                        })
                        .child(events::fmt(starts_ms(e), "%H:%M"));
                    let name = div()
                        .min_w_0()
                        .overflow_hidden()
                        .when(!week_view, |d| d.text_ellipsis().whitespace_nowrap())
                        .when(week_view, |d| d.line_clamp(3))
                        .font_weight(if mine {
                            FontWeight(650.)
                        } else {
                            FontWeight::MEDIUM
                        })
                        .when(off, |d| d.line_through().text_color(tok::fg_muted()))
                        .child(js(e, "title").unwrap_or_default().to_owned());
                    let chip = div()
                        .id(SharedString::from(format!("calendar-event-{id}")))
                        .flex()
                        .when(!week_view, |d| {
                            d.flex_row()
                                .items_baseline()
                                .gap(px(6.))
                                .py(px(3.))
                                .px(px(6.))
                        })
                        .when(week_view, |d| {
                            d.flex_col().gap(px(2.)).py(px(6.)).px(px(8.))
                        })
                        .when(rtl && !week_view, |d| d.flex_row_reverse())
                        .min_w_0()
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(tok::fg_primary())
                        .bg(tok::rgba(240, 241, 248, 0.07))
                        .hover(|d| d.bg(tok::rgba(240, 241, 248, 0.12)))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| events::open_event(&st, &server, Some(&id), cx))
                        .child(time)
                        .child(name);
                    chips = chips.child(chip);
                }
                if self.view == View::Month && total > CELL_EVENTS {
                    let this = this.clone();
                    chips = chips.child(
                        kit::start(div())
                            .id(SharedString::from(format!("calendar-more-{key}")))
                            .px(px(6.))
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_muted())
                            .hover(|d| d.text_color(tok::fg_primary()))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = this.update(cx, |v, cx| {
                                    v.chosen = key;
                                    cx.notify();
                                });
                            })
                            .child(crate::ui::dir_text::says_line(crate::ui::tf(
                                "{0} more",
                                &[(total - CELL_EVENTS).into()],
                            ))),
                    );
                }
                let this2 = this.clone();
                let day_button = div()
                    .id(SharedString::from(format!("calendar-day-{key}")))
                    .group(SharedString::from(format!("day-{key}")))
                    .flex_none()
                    // the day number at the start of the cell: the right in Arabic
                    .when(!rtl, |d| d.self_start())
                    .when(rtl, |d| d.self_end())
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = this2.update(cx, |v, cx| {
                            v.chosen = key;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .min_w(px(26.))
                            .h(px(26.))
                            .px(px(4.))
                            .rounded(px(999.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .line_height(px(16.))
                            .when(is_today, |d| {
                                d.bg(tok::accent())
                                    .text_color(gpui::white())
                                    .font_weight(FontWeight::BOLD)
                            })
                            .when(!is_today, |d| {
                                d.font_weight(if outside {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::SEMIBOLD
                                })
                                .text_color(if outside {
                                    tok::fg_muted()
                                } else {
                                    tok::fg_secondary()
                                })
                                .group_hover(
                                    SharedString::from(format!("day-{key}")),
                                    |d| {
                                        d.text_color(tok::fg_primary())
                                            .bg(tok::rgba(240, 241, 248, 0.07))
                                    },
                                )
                            })
                            .child(d.day().to_string()),
                    );
                row = row.child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .min_h(px(if self.view == View::Week { 260. } else { 108. }))
                        .p(px(6.))
                        .when(i > 0, |d| if rtl { d.border_r_1() } else { d.border_l_1() })
                        .border_color(line)
                        .when(chosen, |d| d.bg(tok::rgba(240, 241, 248, 0.04)))
                        .when(outside, |d| d.opacity(0.85))
                        .child(day_button)
                        .child(chips),
                );
            }
            grid = grid.child(row);
        }

        // the chosen day's list
        let chosen_events: Vec<Value> = events
            .iter()
            .filter(|e| day_of(e) == self.chosen)
            .cloned()
            .collect();
        let chosen_extras = self.extras_on(self.chosen);
        let extra_rows = (!chosen_extras.is_empty()).then(|| {
            let mut col = v_flex().gap(px(8.));
            for x in chosen_extras.iter().cloned() {
                col = col.child(self.extra_row(x, this.clone()));
            }
            col
        });
        let day_list: AnyElement = if !chosen_events.is_empty() {
            let show_server = matches!(self.source, Source::Mine);
            let store = self.store.read(cx);
            let rows: Vec<Row> = chosen_events
                .iter()
                .map(|e| {
                    events::event_card(&self.state, store, e, events::now_ms(), show_server, cx)
                })
                .collect();
            untitled().rows(rows).render(&p)
        } else if self.loading && self.ids.is_empty() {
            quiet(t("Loading events").into_owned()).into_any_element()
        } else if !chosen_extras.is_empty() {
            div().into_any_element()
        } else {
            quiet(t("Nothing on this day.").into_owned()).into_any_element()
        };
        let day_section = v_flex()
            .gap(px(10.))
            .child(
                kit::start(div())
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .font_weight(FontWeight(650.))
                    .text_color(tok::fg_primary())
                    .child(long_day(self.chosen)),
            )
            .children(extra_rows)
            .child(day_list);

        let problem = self.error.clone().map(|e| {
            let this = this.clone();
            hrow()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(tok::danger())
                .child(e)
                .child(
                    parts::button(
                        &p,
                        "calendar-retry",
                        t("Try again").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.load(cx));
                    }),
                )
        });

        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(16.))
            .child(bar)
            .children(problem)
            .child(grid)
            .child(day_section)
    }
}

impl EventCalendar {
    /// The colour of an extra: the premium colour for a tournament, green for your own.
    fn extra_color(personal: bool) -> gpui::Hsla {
        if personal {
            tok::hex(0x2fbf9b)
        } else {
            tok::hex(0xf5b94a)
        }
    }

    fn extra_chip(&self, x: Extra, this: gpui::WeakEntity<Self>) -> AnyElement {
        let color = Self::extra_color(x.personal);
        let week_view = self.view == View::Week;
        let icon = if x.personal { "note-pencil" } else { "trophy" };
        let time = hrow()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .text_color(tok::fg_muted())
            .child(kit::icon(icon, 11., color))
            .child(events::fmt(x.starts, "%H:%M"));
        let name = div()
            .min_w_0()
            .overflow_hidden()
            .when(!week_view, |d| d.text_ellipsis().whitespace_nowrap())
            .when(week_view, |d| d.line_clamp(3))
            .font_weight(FontWeight(650.))
            .child(x.title.clone());
        let id = SharedString::from(format!("calendar-extra-{}", x.id));
        div()
            .id(id)
            .flex()
            .when(!week_view, |d| {
                d.flex_row()
                    .items_baseline()
                    .gap(px(6.))
                    .py(px(3.))
                    .px(px(6.))
            })
            .when(week_view, |d| {
                d.flex_col().gap(px(2.)).py(px(6.)).px(px(8.))
            })
            .min_w_0()
            .rounded(px(6.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_primary())
            .bg(color.opacity(0.16))
            .hover(move |d| d.bg(color.opacity(0.24)))
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                let _ = this.update(cx, |v, cx| v.open_extra(&x, window, cx));
            })
            .child(time)
            .child(name)
            .into_any_element()
    }

    /// `ExtraList` row: icon, title, time and detail, then a caret.
    fn extra_row(&self, x: Extra, this: gpui::WeakEntity<Self>) -> AnyElement {
        let color = Self::extra_color(x.personal);
        let icon = if x.personal { "note-pencil" } else { "trophy" };
        let caret = "caret-right";
        let mut small = events::fmt(x.starts, "%H:%M");
        if let Some(d) = &x.detail {
            small = format!("{small} · {d}");
        }
        hrow()
            .id(SharedString::from(format!("calendar-extra-row-{}", x.id)))
            .items_center()
            .gap(px(12.))
            .min_h(px(56.))
            .py(px(10.))
            .px(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .shadow(kit::card_lift())
            .hover(|d| d.bg(tok::card_bg_hover()))
            .cursor_pointer()
            .on_click({
                let x = x.clone();
                move |_, window, cx| {
                    let _ = this.update(cx, |v, cx| v.open_extra(&x, window, cx));
                }
            })
            // bare icon, no tile (Maher 2026-12-15)
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(kit::icon(icon, 18., color)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        kit::auto_dir(&x.title)
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary()),
                    )
                    .child(
                        kit::auto_dir(&small)
                            .text_size(px(12.))
                            .text_color(tok::fg_secondary()),
                    ),
            )
            .child(kit::icon(caret, 16., tok::fg_muted()))
            .into_any_element()
    }
}

fn quiet(text: String) -> gpui::Div {
    kit::start(div())
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(text)
}

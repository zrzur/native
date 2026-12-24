//! Insights, ported from the web's `insights/InsightsPage.tsx` and
//! `insightsData.ts`: how the server is doing, as daily totals. One
//! request per range, kept while the page is open. The bars run in the
//! reading direction (in Arabic from the right, oldest, to the left).

use std::collections::HashMap;

use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_args, t_ctx};

use super::super::layout::{anchor, box_bg, page_stack, start};
use super::channel_label;
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, text};
use crate::ui::{api_call, colors};

const RANGES: [u32; 3] = [7, 30, 90];
/// Height of a day with 1 to 4 ("fewer than 5"): a small bar, never 0
const FEW: f32 = 6.;

/// A count as sent: `None` missing (0), `Some(None)` hidden 1 to 4,
/// `Some(Some(n))` the number.
type Count = Option<Option<i64>>;

fn count(v: &Value, key: &str) -> Count {
    match v.get(key) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(x) => Some(x.as_i64()),
    }
}

/// `barHeights(values, fromMin)`
fn bar_heights(values: &[Count], from_min: bool) -> Vec<f32> {
    if values.is_empty() {
        return vec![];
    }
    let known: Vec<f32> = values
        .iter()
        .map(|v| v.flatten().unwrap_or(0) as f32)
        .collect();
    let max = known.iter().cloned().fold(f32::MIN, f32::max);
    let min = if from_min {
        known.iter().cloned().fold(f32::MAX, f32::min)
    } else {
        0.
    };
    let span = max - min;
    values
        .iter()
        .map(|raw| {
            if matches!(raw, Some(None)) {
                return FEW;
            }
            let value = raw.flatten().unwrap_or(0) as f32;
            if span <= 0. {
                return if value > 0. {
                    if from_min { 60. } else { 100. }
                } else {
                    0.
                };
            }
            let h = (value - min) / span * 100.;
            if from_min {
                (20. + h * 0.8).round()
            } else if value > 0. {
                h.round().max(4.)
            } else {
                0.
            }
        })
        .collect()
}

/// `shares(counts)`
fn shares(counts: &[Option<i64>]) -> Vec<f32> {
    let sum: i64 = counts.iter().map(|n| n.unwrap_or(0)).sum();
    counts
        .iter()
        .map(|n| match n {
            None => 3.,
            Some(n) if sum > 0 => (*n as f32 / sum as f32 * 100.).round(),
            _ => 0.,
        })
        .collect()
}

fn chrono_locale() -> chrono::Locale {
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

/// `formatDay(day, locale, withYear)`: `YYYY-MM-DD` as "3 Dec".
fn format_day(day: &str, with_year: bool) -> String {
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(d) => crate::ui::dir_text::line(
            d.format_localized(&crate::ui::time::intl_pattern(if with_year { "%-d %b %Y" } else { "%-d %b" }), chrono_locale()).to_string(),
        )
        .to_string(),
        Err(_) => day.to_owned(),
    }
}

fn number(n: i64) -> String {
    zrzur_i18n::current().format_number(n)
}

/// `formatMinutes(minutes)`: hours and minutes in the narrow units of
/// `Intl.NumberFormat` for each language.
fn format_minutes(minutes: i64) -> String {
    let (h_unit, m_unit, gap) = match zrzur_i18n::locale().code() {
        "ar" => (" س", " د", " "),
        "de" => (" Std.", " Min.", " "),
        "fr" | "es" => ("h", "min", " "),
        "ru" => (" ч", " мин", " "),
        "zh-Hans" => ("小时", "分钟", ""),
        _ => ("h", "m", " "),
    };
    let (h, m) = (minutes / 60, minutes % 60);
    if h == 0 {
        format!("{}{m_unit}", number(m))
    } else if m == 0 {
        format!("{}{h_unit}", number(h))
    } else {
        format!("{}{h_unit}{gap}{}{m_unit}", number(h), number(m))
    }
}

/// A count that can be hidden: `null` is 1 to 4.
fn maybe(n: Count, f: impl Fn(i64) -> String) -> String {
    match n {
        Some(None) => t("fewer than 5").into_owned(),
        x => f(x.flatten().unwrap_or(0)),
    }
}

fn signed(v: i64) -> String {
    if v > 0 {
        format!("+{}", number(v))
    } else {
        number(v)
    }
}

enum Load {
    Loading,
    Failed(String),
    Ready,
}

pub struct InsightsPage {
    state: Entity<AppState>,
    server: String,
    range: u32,
    cache: HashMap<u32, Value>,
    load: Load,
}

impl InsightsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // debug: `insights-range 7|30|90`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, _, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name == "insights-range"
                    && let Ok(n) = cmd.arg.trim().parse::<u32>()
                {
                    this.set_range(n, cx);
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            server,
            range: 30,
            cache: HashMap::new(),
            load: Load::Loading,
        };
        this.fetch(cx);
        this
    }

    fn set_range(&mut self, days: u32, cx: &mut Context<Self>) {
        if !RANGES.contains(&days) || days == self.range {
            return;
        }
        self.range = days;
        self.fetch(cx);
    }

    /// `server.fetchInsights({ days, utcOffset })`: the days start at the
    /// viewer's midnight (east of UTC positive).
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let days = self.range;
        if self.cache.contains_key(&days) {
            self.load = Load::Ready;
            cx.notify();
            return;
        }
        self.load = Load::Loading;
        cx.notify();
        let offset = chrono::Local::now().offset().local_minus_utc() / 60;
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_insights(&server, days as u32, offset).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.cache.insert(days, v);
                        if this.range == days {
                            this.load = Load::Ready;
                        }
                    }
                    Err(e) => {
                        if this.range == days {
                            this.load = Load::Failed(e);
                        }
                    }
                }
                cx.notify();
            },
        );
    }
}

/// The 16 padded box every card of the page is (`Card`).
fn card(p: &crate::theme::Palette) -> gpui::Div {
    v_flex()
        .min_w_0()
        .gap(px(8.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(parts::card_border())
        .bg(box_bg())
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(p.fg_primary)
}

fn heading(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 14., 20., FontWeight::SEMIBOLD, p.fg_secondary))
}

fn muted(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 13., 20., FontWeight::NORMAL, p.fg_muted)).min_w_0()
}

/// `Stat`: one number with its bars, a bar per day.
#[allow(clippy::too_many_arguments)]
fn stat(
    p: &crate::theme::Palette,
    id: &str,
    title: String,
    value: String,
    detail: String,
    rows: &[Value],
    series: &str,
    from_min: bool,
) -> gpui::Div {
    let values: Vec<Count> = rows.iter().map(|r| count(r, series)).collect();
    let heights = bar_heights(&values, from_min);
    let ink = p.fg_secondary;
    let mut bars = hrow()
        .h(px(48.))
        .mt(px(4.))
        .items_end()
        .gap(px(1.))
        .border_b_1()
        .border_color(p.border_soft);
    for (i, h) in heights.iter().enumerate() {
        bars = bars.child(
            div()
                .id(SharedString::from(format!("bar-{id}-{i}")))
                .flex_1()
                .min_w(px(1.))
                .h(px(48. * h / 100.))
                .rounded_t(px(2.))
                .bg(ink)
                .opacity(0.85)
                .hover(|d| d.opacity(1.)),
        );
    }
    let day = |r: Option<&Value>| {
        r.and_then(|r| r.get("day"))
            .and_then(Value::as_str)
            .map(|d| format_day(d, false))
            .unwrap_or_default()
    };
    card(p)
        .flex_grow(1.)
        .flex_basis(px(220.))
        .child(heading(p, title))
        .child(start(text(
            value,
            24.,
            32.,
            FontWeight::SEMIBOLD,
            p.fg_primary,
        )))
        .child(muted(p, detail))
        .child(bars)
        .child(
            hrow()
                .w_full()
                .justify_between()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.fg_muted)
                .child(day(rows.first()))
                .child(day(rows.last())),
        )
}

impl Render for InsightsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        // the settings column: up to 920 wide less its 40px sides, beside the
        // settings sidebar and the close column
        let content = (f32::from(window.viewport_size().width) - 510.).clamp(220., 840.);
        let columns = (((content + 12.) / 232.).floor() as usize).max(1);
        let value = self
            .cache
            .get(&self.range)
            .filter(|_| matches!(self.load, Load::Ready))
            .cloned();

        // ------------------------------------------------ toolbar
        let zone = value
            .as_ref()
            .and_then(|v| v.get("time_zone"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| "UTC".into());
        let mut toolbar = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(parts::segmented(
                &p,
                "insights-range",
                &self.range,
                RANGES
                    .iter()
                    .map(|d| {
                        (
                            *d,
                            t_args(
                                "{days, plural, one {# day} other {# days}}",
                                &[("days", (*d).into())],
                            )
                            .into(),
                            None,
                        )
                    })
                    .collect(),
                move |v, _, cx| page.update(cx, |this, cx| this.set_range(v, cx)),
            ))
            .child(muted(
                &p,
                t_args(
                    "Days in your time ({0}). Updated every hour.",
                    &[("0", zone.into())],
                ),
            ));
        if let Some(since) = value
            .as_ref()
            .and_then(|v| v.get("counted_since"))
            .and_then(Value::as_str)
        {
            toolbar = toolbar.child(muted(
                &p,
                t_args(
                    "Counted since {0}.",
                    &[("0", format_day(since, true).into())],
                ),
            ));
        }

        let mut body = v_flex().w_full().gap(px(16.)).child(toolbar);
        match (&self.load, value) {
            (Load::Failed(e), _) => {
                let page = cx.entity();
                body = body.child(
                    card(&p)
                        .gap(px(12.))
                        .text_color(p.error)
                        .child(start(div().child(e.clone())))
                        .child(
                            hrow().child(
                                parts::button(
                                    &p,
                                    "insights-retry",
                                    t("Try again").into_owned(),
                                    Variant::Tonal,
                                )
                                .on_click(move |_, _, cx| {
                                    page.update(cx, |this, cx| this.fetch(cx))
                                }),
                            ),
                        ),
                );
            }
            (_, None) => body = body.child(muted(&p, t("Loading insights…").into_owned())),
            (_, Some(v)) => {
                let rows: Vec<Value> = v
                    .get("rows")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let totals = v.get("totals").cloned().unwrap_or(Value::Null);
                let members_of = |r: Option<&Value>| {
                    r.and_then(|r| r.get("members"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                };
                let members_now = members_of(rows.last());
                let members_change = members_now - members_of(rows.first());
                let some = |c: Count| matches!(c, Some(None)) || c.flatten().unwrap_or(0) > 0;
                let active = rows.iter().any(|r| {
                    [
                        "joins",
                        "leaves",
                        "messages",
                        "active_members",
                        "voice_minutes",
                    ]
                    .iter()
                    .any(|k| some(count(r, k)))
                });
                if !active {
                    body = body.child(card(&p).child(start(div().child(crate::ui::dir_text::says(t("Nothing counted yet. Joins show at once, messages within an hour."))))));
                }
                let total = |k: &str| count(&totals, k);
                let messages = total("messages");
                let per_day = match messages {
                    Some(None) => Some(None),
                    m => {
                        let n = m.flatten().unwrap_or(0);
                        Some(Some(if rows.is_empty() {
                            0
                        } else {
                            (n as f64 / rows.len() as f64).round() as i64
                        }))
                    }
                };
                // `Grid`: repeat(auto-fill, minmax(220px, 1fr)), gap 12
                let grid = Cells::default()
                    .child(stat(
                        &p,
                        "members",
                        t_ctx("server insights", "Members").into_owned(),
                        number(members_now),
                        t_args("{0} in this range", &[("0", signed(members_change).into())]),
                        &rows,
                        "members",
                        true,
                    ))
                    .child(stat(
                        &p,
                        "joins",
                        t_ctx("server insights", "Joined").into_owned(),
                        maybe(total("joins"), number),
                        t_args("Left: {0}", &[("0", maybe(total("leaves"), number).into())]),
                        &rows,
                        "joins",
                        false,
                    ))
                    .child(stat(
                        &p,
                        "messages",
                        t_ctx("server insights", "Messages").into_owned(),
                        maybe(messages, number),
                        t_args(
                            "{0} a day on average",
                            &[("0", maybe(per_day, number).into())],
                        ),
                        &rows,
                        "messages",
                        false,
                    ))
                    .child(stat(
                        &p,
                        "active",
                        t("Active members").into_owned(),
                        maybe(total("active_members"), number),
                        t("people who wrote, a day on average").into_owned(),
                        &rows,
                        "active_members",
                        false,
                    ))
                    .child(stat(
                        &p,
                        "voice",
                        t("Time in voice").into_owned(),
                        maybe(total("voice_minutes"), format_minutes),
                        t("all voice channels together").into_owned(),
                        &rows,
                        "voice_minutes",
                        false,
                    ));
                body = body.child(grid.rows(columns));

                // where joins came from
                let src = v.get("join_sources").cloned().unwrap_or(Value::Null);
                let counts: Vec<Option<i64>> = ["invite", "discover", "vanity", "other"]
                    .iter()
                    .map(|k| match src.get(*k) {
                        None => Some(0),
                        Some(Value::Null) => None,
                        Some(x) => Some(x.as_i64().unwrap_or(0)),
                    })
                    .collect();
                let percent = shares(&counts);
                let labels = [
                    t("Invite links").into_owned(),
                    t_ctx("server insights", "Discover").into_owned(),
                    t("Custom link").into_owned(),
                    t("Other ways").into_owned(),
                ];
                let mut sources = card(&p)
                    .flex_1()
                    .flex_basis(px(260.))
                    .child(heading(&p, t("Where joins came from").into_owned()));
                let mut list = v_flex().gap(px(8.));
                for i in 0..4 {
                    let shown = maybe(Some(counts[i]), number);
                    list = list.child(
                        v_flex()
                            .child(
                                hrow()
                                    .w_full()
                                    .justify_between()
                                    .gap(px(12.))
                                    .child(div().min_w_0().truncate().child(labels[i].clone()))
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(shown),
                                    ),
                            )
                            .child(
                                hrow()
                                    .w_full()
                                    .h(px(4.))
                                    .mt(px(4.))
                                    .rounded(px(999.))
                                    .bg(p.hover)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative(percent[i] / 100.))
                                            .rounded(px(999.))
                                            .bg(p.fg_secondary),
                                    ),
                            ),
                    );
                }
                sources = sources.child(list);

                // busiest channels
                let s = self.state.read(cx);
                let top: Vec<Value> = v
                    .get("top_channels")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let mut channels = card(&p)
                    .flex_1()
                    .flex_basis(px(260.))
                    .child(heading(&p, t("Busiest channels").into_owned()));
                if top.is_empty() {
                    channels =
                        channels.child(muted(&p, t("No messages in this range yet.").into_owned()));
                } else {
                    let mut list = v_flex().gap(px(8.));
                    for (i, row) in top.iter().enumerate() {
                        let id = row
                            .get("channel")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let name = match s.store.channels.get(id) {
                            Some(zrzur_core::models::Channel::TextChannel {
                                name, voice, ..
                            }) => channel_label(name, voice.is_some()),
                            _ => t("Unknown channel").into_owned(),
                        };
                        list = list.child(
                            hrow()
                                .w_full()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    // the place and the name apart: the place leads in both directions
                                    hrow()
                                        .min_w_0()
                                        .gap(px(6.))
                                        .child(div().flex_none().child(number(i as i64 + 1)))
                                        .child(div().min_w_0().truncate().child(crate::ui::dir_text::name_one(name))),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(maybe(count(row, "messages"), number)),
                                ),
                        );
                    }
                    channels = channels.child(list);
                }
                body = body.child(Cells::default().child(sources).child(channels).rows(if content >= 532. { 2 } else { 1 })).child(muted(
                    &p,
                    t("Only totals, never who. Every count from 1 to 4 except the member total shows as “fewer than 5”, bots are not counted as active members or in voice time, and messages count only in channels you can see. Counts are kept for 90 days.")
                        .into_owned(),
                ));
            }
        }
        page_stack().child(anchor(&p, "insights", None, None, None, body))
    }
}

/// A CSS grid of equal columns (`repeat(auto-fill, minmax(.., 1fr))`, gap
/// 12) as rows that stretch their cells, mirrored in right-to-left.
#[derive(Default)]
struct Cells(Vec<gpui::AnyElement>);

impl Cells {
    fn child(mut self, cell: impl IntoElement) -> Self {
        self.0.push(cell.into_any_element());
        self
    }

    fn rows(self, columns: usize) -> gpui::Div {
        let columns = columns.max(1);
        let mut out = v_flex().w_full().gap(px(12.));
        let mut cells = self.0.into_iter().peekable();
        while cells.peek().is_some() {
            let mut row = hrow().w_full().items_stretch().gap(px(12.));
            for i in 0..columns {
                let cell = div().flex_1().flex_basis(px(0.)).min_w_0().flex().flex_col();
                row = row.child(match (i, cells.next()) {
                    (_, Some(c)) => cell.child(c),
                    _ => cell,
                });
            }
            out = out.child(row);
        }
        out
    }
}

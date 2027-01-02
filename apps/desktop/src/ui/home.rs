//! Home (the web's `src/interface/Home.tsx` with `home/HomeCalendar.tsx`,
//! `home/greeting.ts`, `home/calendarItems.ts`): the greeting card, your
//! calendar, the ways to start (first run), what is waiting, your servers,
//! friends online and the quiet links at the end.
//!
//! `FirstScreen.tsx` is the loading screen before the app connects; on wide
//! screens it is the logo alone, which the app's own start screen draws.

use crate::ui::side::Side as _;
use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Timelike};
use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args, t_ctx};

use super::avatar::{Ring, avatar, presence_of, user_avatar};
use super::frame::square_avatar;
use super::home_kit::{self as kit, hrow, icon, tok};
use crate::state::{AppState, Phase, Route, SettingsTarget, StateEvent};

/// One thing in your calendar, whatever it is (`calendarItems.ts`).
#[derive(Clone, Debug)]
pub struct CalendarItem {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub starts_at: DateTime<Local>,
    pub ends_at: Option<DateTime<Local>>,
    pub server: Option<String>,
    pub state: Option<ItemState>,
    pub live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Event,
    Tournament,
    Personal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemState {
    Going,
    Maybe,
    Registered,
    CheckedIn,
    Added,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Span {
    Week,
    Month,
}

/// The things of yours in a span, soonest first: from the start of today
/// (a running one stays) to the span's end (`itemsIn`).
pub fn items_in(
    items: &[CalendarItem],
    from: DateTime<Local>,
    to: DateTime<Local>,
) -> Vec<CalendarItem> {
    let mut out: Vec<CalendarItem> = items
        .iter()
        .filter(|item| {
            let until = item.ends_at.unwrap_or(item.starts_at);
            item.starts_at < to && (item.starts_at >= from || until >= from || item.live)
        })
        .cloned()
        .collect();
    out.sort_by_key(|i| i.starts_at);
    out
}

fn parse_time(v: &Value) -> Option<DateTime<Local>> {
    match v {
        Value::String(s) => DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&Local)),
        Value::Number(n) => n
            .as_i64()
            .and_then(|ms| Local.timestamp_millis_opt(ms).single()),
        _ => None,
    }
}

/// The day of the week a week starts on, as `Intl.Locale.weekInfo` says
/// (0 Sunday … 6 Saturday): Saturday in Arabic, Monday in the others (`calendarDays.ts weekStartsOn`).
fn week_starts_on() -> u32 {
    // en is English (UK): Monday, as in the rest of Europe
    if zrzur_i18n::locale().code() == "ar" {
        6
    } else {
        1
    }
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

fn fmt_date(d: NaiveDate, pattern: &str) -> String {
    let pattern = crate::ui::time::intl_pattern(pattern);
    crate::ui::dir_text::line(crate::ui::time::intl_tidy(
        d.format_localized(&pattern, chrono_locale()).to_string(),
    ))
    .to_string()
}

fn fmt_time(t: DateTime<Local>) -> String {
    // the locale's own clock (dayjs LT): 24 hours in all seven
    t.format("%H:%M").to_string()
}

fn start_of_day(d: NaiveDate) -> DateTime<Local> {
    Local
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default())
        .earliest()
        .unwrap_or_else(Local::now)
}

/// The words at the top of Home, by the time of day (`greeting.ts`).
pub fn greeting(name: &str) -> String {
    let hour = Local::now().hour();
    let key = if hour < 5 {
        "Up late, {name}?"
    } else if hour < 12 {
        "Good morning, {name}"
    } else if hour < 18 {
        "Good afternoon, {name}"
    } else {
        "Good evening, {name}"
    };
    t_args(key, &[("name", kit::s(name))])
}

/// A conversation's name (`conversationName`).
pub fn conversation_name(s: &AppState, channel: &v0::Channel) -> String {
    match channel {
        v0::Channel::SavedMessages { .. } => t("Saved notes").into_owned(),
        v0::Channel::DirectMessage { .. } => s
            .store
            .dm_partner(channel)
            .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
            .unwrap_or_default(),
        v0::Channel::Group { name, .. } => name.clone(),
        v0::Channel::TextChannel { name, .. } => name.clone(),
    }
}

/// A conversation's picture: its icon, else the other person's avatar.
pub fn conversation_picture(s: &AppState, channel: &v0::Channel) -> Option<String> {
    match channel {
        v0::Channel::Group { icon, .. } => {
            icon.as_ref().and_then(|f| super::avatar::file_url(s, f))
        }
        v0::Channel::DirectMessage { .. } => s
            .store
            .dm_partner(channel)
            .and_then(|u| user_avatar(s, &u.id, None)),
        _ => None,
    }
}

pub struct HomeView {
    state: Entity<AppState>,
    span: Span,
    /// Events you answered (None while loading)
    events: Option<Vec<CalendarItem>>,
    /// Tournaments you joined (None while loading)
    tournaments: Option<Vec<CalendarItem>>,
    /// Your own entries and the tournaments you added (synced `calendar`)
    own: Vec<CalendarItem>,
    loaded: bool,
    /// `DesignsStrip`: the newest community decorations, and the one the
    /// pointer rests on (it plays)
    strip: Option<serde_json::Value>,
    strip_playing: Option<String>,
}

impl HomeView {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |this: &mut Self, _, cx| {
            this.ensure_loaded(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&state, |this: &mut Self, _, ev: &StateEvent, cx| {
            if let StateEvent::Dev(d) = ev {
                match d.name.as_str() {
                    "home-span" => {
                        this.span = if d.arg == "month" {
                            Span::Month
                        } else {
                            Span::Week
                        };
                        cx.notify();
                    }
                    "home-reload" => {
                        this.loaded = false;
                        this.ensure_loaded(cx);
                    }
                    _ => {}
                }
            }
        })
        .detach();
        let mut this = Self {
            state,
            span: Span::Week,
            events: None,
            tournaments: None,
            own: vec![],
            loaded: false,
            strip: None,
            strip_playing: None,
        };
        this.ensure_loaded(cx);
        this
    }

    fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if self.loaded {
            return;
        }
        let s = self.state.read(cx);
        if s.phase != Phase::Ready || s.api.is_none() || s.config.is_none() {
            return;
        }
        self.loaded = true;
        let events_on = s
            .config
            .as_ref()
            .is_some_and(|c| c.feature("server_events"));
        let tournaments_on = s.config.as_ref().is_some_and(|c| c.feature("tournaments"));
        let me = s.store.me.clone().unwrap_or_default();

        let today = start_of_day(Local::now().date_naive());
        let until = self.until(today);
        if events_on {
            let (from, to) = (today.to_rfc3339(), until.to_rfc3339());
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.home_my_events(&from, &to, 200).await },
                |this: &mut Self, r, cx| {
                    this.events = Some(match r {
                        Ok(v) => this.read_events(&v, cx),
                        Err(e) => {
                            log::warn!("home calendar events: {e}");
                            vec![]
                        }
                    });
                    cx.notify();
                },
            );
        } else {
            self.events = Some(vec![]);
        }
        if tournaments_on {
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.home_user_tournaments("@me").await },
                |this: &mut Self, r, cx| {
                    this.tournaments = Some(match r {
                        Ok(v) => this.read_tournaments(&v, cx),
                        Err(e) => {
                            log::warn!("home calendar tournaments: {e}");
                            vec![]
                        }
                    });
                    cx.notify();
                },
            );
        } else {
            self.tournaments = Some(vec![]);
        }
        let _ = me;
        kit::load(
            &self.state,
            cx,
            super::pages::designs::strip::load,
            |this: &mut Self, r, cx| {
                this.strip = r.ok();
                cx.notify();
            },
        );
        // the account's own calendar (synced setting `calendar`)
        kit::load(
            &self.state,
            cx,
            |api| async move { api.fetch_settings(&["calendar"]).await },
            |this: &mut Self, r, cx| {
                if let Ok(settings) = r
                    && let Some((_, json)) = settings.get("calendar")
                {
                    this.own = read_own_calendar(json);
                    cx.notify();
                }
            },
        );
    }

    /// The far end of what is asked for: the month, or the week past it.
    fn until(&self, today: DateTime<Local>) -> DateTime<Local> {
        let (week_end, month_end) = spans(today);
        week_end.max(month_end)
    }

    fn read_events(&self, v: &Value, cx: &mut Context<Self>) -> Vec<CalendarItem> {
        let s = self.state.read(cx);
        let answers: HashMap<&str, &str> = v
            .get("answers")
            .and_then(|a| a.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|a| Some((kit::js(a, "event")?, kit::js(a, "answer")?)))
                    .collect()
            })
            .unwrap_or_default();
        let mut out = vec![];
        for e in v
            .get("events")
            .and_then(|e| e.as_array())
            .into_iter()
            .flatten()
        {
            let (Some(id), Some(server)) = (kit::js(e, "_id"), kit::js(e, "server")) else {
                continue;
            };
            let status = kit::js(e, "status").unwrap_or_default();
            if !(status == "Scheduled" || status == "Active")
                || !s.store.servers.contains_key(server)
            {
                continue;
            }
            let Some(answer) = answers.get(id) else {
                continue;
            };
            if *answer == "NotGoing" {
                continue;
            }
            let Some(starts_at) = e.get("starts_at").and_then(parse_time) else {
                continue;
            };
            out.push(CalendarItem {
                id: id.to_owned(),
                kind: Kind::Event,
                title: kit::js(e, "title").unwrap_or_default().to_owned(),
                starts_at,
                ends_at: e.get("ends_at").and_then(parse_time),
                server: Some(server.to_owned()),
                state: Some(if *answer == "Maybe" {
                    ItemState::Maybe
                } else {
                    ItemState::Going
                }),
                live: status == "Active",
            });
        }
        out
    }

    fn read_tournaments(&self, v: &Value, _cx: &mut Context<Self>) -> Vec<CalendarItem> {
        const OPEN: [&str; 3] = ["Registration", "CheckIn", "Running"];
        const OUT: [&str; 3] = ["Withdrawn", "Eliminated", "Disqualified"];
        let mut out = vec![];
        for item in v
            .get("entries")
            .and_then(|e| e.as_array())
            .into_iter()
            .flatten()
        {
            let t = item.get("tournament").filter(|t| t.is_object());
            let p = item.get("participant").filter(|p| p.is_object());
            let id = match item.get("tournament") {
                Some(Value::String(s)) => s.clone(),
                _ => t
                    .and_then(|t| kit::js(t, "_id"))
                    .unwrap_or_default()
                    .to_owned(),
            };
            let server = t
                .and_then(|t| kit::js(t, "server"))
                .or_else(|| p.and_then(|p| kit::js(p, "server")));
            let status = t.and_then(|t| kit::js(t, "status"));
            let result = p.and_then(|p| kit::js(p, "status"));
            let Some(starts_at) = t.and_then(|t| t.get("starts_at")).and_then(parse_time) else {
                continue;
            };
            let Some(server) = server else { continue };
            if !status.is_some_and(|s| OPEN.contains(&s))
                || result.is_some_and(|r| OUT.contains(&r))
            {
                continue;
            }
            if out.iter().any(|i: &CalendarItem| i.id == id) {
                continue;
            }
            out.push(CalendarItem {
                id,
                kind: Kind::Tournament,
                title: t
                    .and_then(|t| kit::js(t, "name"))
                    .unwrap_or_default()
                    .to_owned(),
                starts_at,
                ends_at: None,
                server: Some(server.to_owned()),
                state: Some(if result == Some("CheckedIn") {
                    ItemState::CheckedIn
                } else {
                    ItemState::Registered
                }),
                live: status == Some("Running"),
            });
        }
        out
    }

    fn all_items(&self) -> Vec<CalendarItem> {
        let mut all: Vec<CalendarItem> = self.events.clone().unwrap_or_default();
        let tournaments = self.tournaments.clone().unwrap_or_default();
        let ids: HashSet<String> = tournaments.iter().map(|t| t.id.clone()).collect();
        all.extend(tournaments);
        all.extend(
            self.own
                .iter()
                .filter(|i| !(i.kind == Kind::Tournament && ids.contains(&i.id)))
                .cloned(),
        );
        all
    }
}

/// Your own entries and added tournaments from the synced `calendar`.
fn read_own_calendar(json: &str) -> Vec<CalendarItem> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return vec![];
    };
    let mut out = vec![];
    if let Some(map) = v.get("tournaments").and_then(|t| t.as_object()) {
        for (id, item) in map {
            let Some(starts_at) = item.get("starts_at").and_then(parse_time) else {
                continue;
            };
            out.push(CalendarItem {
                id: id.clone(),
                kind: Kind::Tournament,
                title: kit::js(item, "name").unwrap_or_default().to_owned(),
                starts_at,
                ends_at: None,
                server: kit::js(item, "server").map(str::to_owned),
                state: Some(ItemState::Added),
                live: false,
            });
        }
    }
    if let Some(map) = v.get("entries").and_then(|t| t.as_object()) {
        for (id, item) in map {
            let Some(starts_at) = item.get("starts_at").and_then(parse_time) else {
                continue;
            };
            out.push(CalendarItem {
                id: id.clone(),
                kind: Kind::Personal,
                title: kit::js(item, "title").unwrap_or_default().to_owned(),
                starts_at,
                ends_at: item.get("ends_at").and_then(parse_time),
                server: None,
                state: None,
                live: false,
            });
        }
    }
    out
}

/// The end of this week and of this month, from the start of today.
fn spans(today: DateTime<Local>) -> (DateTime<Local>, DateTime<Local>) {
    let week = week_days(today.date_naive());
    let week_end = start_of_day(week[6] + Duration::days(1));
    let d = today.date_naive();
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    let month_end = start_of_day(NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(d));
    (week_end, month_end)
}

/// The seven days of the week `date` is in (`weekOf`).
fn week_days(date: NaiveDate) -> Vec<NaiveDate> {
    let back = (date.weekday().num_days_from_sunday() + 7 - week_starts_on()) % 7;
    let first = date - Duration::days(back as i64);
    (0..7).map(|i| first + Duration::days(i)).collect()
}

impl Render for HomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let first_run = self.state.read(cx).store.servers.is_empty();
        let calendar = (!first_run).then(|| self.render_calendar(cx));
        let start = first_run.then(|| self.render_start(cx));
        let s = self.state.read(cx);
        let p = super::colors(cx);
        let me = s.store.me().cloned();
        let name = me
            .as_ref()
            .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
            .unwrap_or_default();

        let servers: Vec<v0::Server> = s
            .store
            .ordered_servers()
            .into_iter()
            .take(12)
            .cloned()
            .collect();
        let mut online: Vec<&v0::User> = s
            .store
            .users
            .values()
            .filter(|u| u.relationship == v0::RelationshipStatus::Friend && u.online)
            .collect();
        online.sort_by_cached_key(|u| s.store.display_name(&u.id, None).to_lowercase());
        online.truncate(12);
        let waiting: Vec<&v0::Channel> = s
            .store
            .conversations()
            .into_iter()
            .filter(|c| s.store.is_unread(c.id()))
            .take(4)
            .collect();

        // ---- hero: your welcome
        let line = if first_run {
            t("Your people are one step away.")
        } else if !online.is_empty() {
            t("Some of your friends are online.")
        } else {
            t("Welcome back to Zrzur.")
        };
        let hero = div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .p(px(24.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .shadow(kit::card_lift())
            .child(
                hrow()
                    .items_center()
                    .gap(px(16.))
                    .min_w_0()
                    // (lane worn) `AvatarDecoration size 64`: your decoration
                    .child(crate::ui::profile::worn::person(
                        s,
                        me.as_ref().and_then(|u| u.style.as_ref()),
                        64.,
                        "home-hero",
                        me.as_ref().and_then(|u| user_avatar(s, &u.id, None)),
                        Some(presence_of(&p, me.as_ref())),
                        Ring::on(tok::box_bg()),
                        &p,
                        cx,
                    ))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(kit::start(
                                div()
                                    .text_size(px(24.))
                                    .line_height(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tok::fg_primary())
                                    .child(super::bidi_text::BidiText::new(
                                        "home-greeting",
                                        greeting(&name),
                                    )),
                            ))
                            .child(kit::start(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(14.))
                                    .line_height(px(21.))
                                    .text_color(tok::fg_primary())
                                    .child(super::bidi_text::BidiText::new(
                                        "home-greeting-line",
                                        line.into_owned(),
                                    )),
                            )),
                    ),
            );

        let mut content = v_flex()
            .w_full()
            .max_w(px(808.))
            .mx_auto()
            .pt(px(24.))
            .px(px(24.))
            .pb(px(32.))
            .gap(px(32.))
            .child(hero);

        content = content.children(calendar).children(start);

        if !waiting.is_empty() {
            let mut rows = div()
                .flex()
                .flex_wrap()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .gap_x(px(12.))
                .gap_y(px(4.));
            for channel in &waiting {
                let id = channel.id().to_owned();
                let title = conversation_name(s, channel);
                let mentions = s.store.mention_count(&id);
                let st = self.state.clone();
                let cid = id.clone();
                rows = rows.child(
                    hrow()
                        .id(SharedString::from(format!("home-waiting-{id}")))
                        .w(px(240.))
                        .flex_grow_1()
                        .min_w_0()
                        .h(px(48.))
                        .gap(px(12.))
                        .items_center()
                        .when(!super::is_rtl(), |d| d.pl(px(8.)).pr(px(12.)))
                        .when(super::is_rtl(), |d| d.pr(px(8.)).pl(px(12.)))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_hover()))
                        .active(|d| d.bg(tok::nav_selected()))
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| s.navigate(Route::Conversation(cid.clone()), cx))
                        })
                        .child(match channel {
                            v0::Channel::DirectMessage { .. } => {
                                let face = avatar(conversation_picture(s, channel), 32., &p, None)
                                    .into_any_element();
                                let who = s.store.dm_partner(channel);
                                crate::ui::profile::worn::decorated(
                                    s,
                                    who.and_then(|u| u.style.as_ref()),
                                    32.,
                                    &format!("home-waiting:{id}"),
                                    face,
                                    cx,
                                )
                            }
                            // (lane rtlfix) `GroupPicture`: initials on primary
                            v0::Channel::Group { id, .. } => super::avatar::chat_picture(
                                s,
                                id,
                                conversation_picture(s, channel),
                                &title,
                                32.,
                            ),
                            _ => square_avatar(conversation_picture(s, channel), &title, 32.),
                        })
                        .child({
                            // a person's name in their own look, a group's as it is
                            let look = s
                                .store
                                .dm_partner(channel)
                                .filter(|_| matches!(channel, v0::Channel::DirectMessage { .. }))
                                .map(|u| {
                                    crate::ui::profile::name_style::member_look(s, None, &u.id)
                                })
                                .unwrap_or_default();
                            if look.is_plain() {
                                kit::auto_dir(&title)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary())
                            } else {
                                div().flex_1().min_w_0().overflow_hidden().map(crate::ui::profile::name_style::room).child(
                                    crate::ui::profile::name_style::name_in_look(
                                        title.clone(),
                                        look,
                                        15.,
                                        20.,
                                        FontWeight::SEMIBOLD,
                                        tok::fg_primary(),
                                    ),
                                )
                            }
                        })
                        .when(mentions > 0, |d| d.child(kit::list_count(mentions))),
                );
            }
            content = content.child(section(
                t("Waiting for you").into_owned(),
                None,
                rows.into_any_element(),
            ));
        }

        let rooms = rooms_with_people(&s.store);
        if !rooms.is_empty() {
            let mut rows = div()
                .flex()
                .flex_wrap()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .gap_x(px(12.))
                .gap_y(px(4.));
            for (channel, people) in rooms {
                let v0::Channel::TextChannel {
                    id, server, name, ..
                } = channel
                else {
                    continue;
                };
                let place = s
                    .store
                    .servers
                    .get(server)
                    .map(|server| server.name.clone())
                    .unwrap_or_default();
                let more = people.len().saturating_sub(MOST_FACES);
                let (st, route) = (
                    self.state.clone(),
                    Route::Channel {
                        server: server.clone(),
                        channel: id.clone(),
                    },
                );
                rows = rows.child(
                    hrow()
                        .id(SharedString::from(format!("home-room-{id}")))
                        .w(px(340.))
                        .flex_grow_1()
                        .min_w_0()
                        .h(px(56.))
                        .px(px(12.))
                        .gap(px(12.))
                        .items_center()
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_hover()))
                        .active(|d| d.bg(tok::nav_selected()))
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| s.navigate(route.clone(), cx))
                        })
                        .child(icon("speaker-high", 20., tok::fg_secondary()))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    kit::auto_dir(name)
                                        .truncate()
                                        .text_size(px(15.))
                                        .line_height(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tok::fg_primary()),
                                )
                                .child(
                                    kit::auto_dir(&place)
                                        .truncate()
                                        .text_size(px(13.))
                                        .line_height(px(18.))
                                        .text_color(tok::fg_secondary()),
                                ),
                        )
                        .child(
                            hrow()
                                .flex_none()
                                .items_center()
                                .gap(px(4.))
                                .children(people.iter().take(MOST_FACES).enumerate().map(
                                    |(i, person)| {
                                        let face = crate::ui::people::name_in(
                                            &s.store,
                                            person,
                                            Some(server),
                                        );
                                        div()
                                            .id(SharedString::from(format!("home-room-{id}-{i}")))
                                            .tooltip(crate::ui::kit::tooltip::tooltip(face))
                                            .child(avatar(
                                                user_avatar(s, person, Some(server)),
                                                24.,
                                                &p,
                                                None,
                                            ))
                                    },
                                ))
                                .when(more > 0, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(tok::fg_secondary())
                                            .child(format!("+{more}")),
                                    )
                                }),
                        ),
                );
            }
            content = content.child(section(
                t("In voice now").into_owned(),
                None,
                rows.into_any_element(),
            ));
        }

        if !first_run {
            let mut grid = div()
                .flex()
                .flex_wrap()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .gap(px(8.));
            for server in &servers {
                let unread = s.store.server_unread(&server.id).0;
                let url = server
                    .icon
                    .as_ref()
                    .and_then(|f| super::avatar::file_url(s, f));
                let st = self.state.clone();
                let sid = server.id.clone();
                grid = grid.child(
                    server_tile(
                        SharedString::from(format!("home-server-{}", server.id)),
                        unread,
                    )
                    .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_server(&sid, cx)))
                    .child(super::frame::server_icon_on(
                        url,
                        &server.name,
                        48.,
                        tok::bg_raised(),
                    ))
                    .child(tile_label(&server.name, unread)),
                );
            }
            let st = self.state.clone();
            grid = grid.child(
                server_tile("home-server-add".into(), false)
                    .on_click(move |_, window, cx| {
                        super::modals::add_server(window, cx, &st);
                    })
                    .child(
                        div()
                            .size(px(48.))
                            .rounded(px(14.))
                            .border_1()
                            .border_dashed()
                            .border_color(tok::border_strong())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("plus", 20., tok::icon_neutral())),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .text_center()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tok::fg_secondary())
                            .child(t("Add a server").into_owned()),
                    ),
            );
            content = content.child(section(
                t("Your servers").into_owned(),
                None,
                grid.into_any_element(),
            ));
        }

        if !online.is_empty() {
            let mut row = div()
                .flex()
                .flex_wrap()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .gap(px(8.));
            for friend in &online {
                let fname = crate::ui::people::name_in(&s.store, &friend.id, None);
                let (st, fid) = (self.state.clone(), friend.id.clone());
                row = row.child(
                    hrow()
                        .id(SharedString::from(format!("home-friend-{}", friend.id)))
                        .group(SharedString::from(format!("home-friend-{}", friend.id)))
                        .max_w(px(220.))
                        .h(px(44.))
                        .gap(px(8.))
                        .items_center()
                        .when(!super::is_rtl(), |d| d.pl(px(6.)).pr(px(12.)))
                        .when(super::is_rtl(), |d| d.pr(px(6.)).pl(px(12.)))
                        .rounded_full()
                        .border_1()
                        .border_color(tok::border_soft())
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::bg_raised()).border_color(tok::border_strong()))
                        .active(|d| d.bg(tok::nav_selected()))
                        .tooltip({
                            let tip = super::tf("Message {0}", &[super::arg(fname.clone())]);
                            move |window, cx| {
                                crate::ui::kit::tooltip::tooltip(tip.clone())(window, cx)
                            }
                        })
                        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_dm(&fid, cx)))
                        // (lane worn) `AvatarDecoration size 32` round the friend's picture
                        .child(crate::ui::profile::worn::person(
                            s,
                            friend.style.as_ref(),
                            32.,
                            &format!("home-friend:{}", friend.id),
                            user_avatar(s, &friend.id, None),
                            Some(presence_of(&p, Some(friend))),
                            Ring::on(tok::bg_page()).hover(
                                SharedString::from(format!("home-friend-{}", friend.id)),
                                tok::bg_raised(),
                            ),
                            &p,
                            cx,
                        ))
                        .child(crate::ui::profile::name_style::name_in_look(
                            fname.clone(),
                            crate::ui::profile::name_style::NameLook::of(
                                friend.style.as_ref(),
                                true,
                            ),
                            13.,
                            20.,
                            FontWeight::SEMIBOLD,
                            tok::fg_primary(),
                        )),
                );
            }
            let st = self.state.clone();
            let see_all = div()
                .id("home-friends-see-all")
                .min_h(px(24.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::accent_text())
                .hover(|d| d.underline())
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Friends, cx)))
                .child(t("See all").into_owned())
                .into_any_element();
            content = content.child(section(
                t("Friends online").into_owned(),
                Some(see_all),
                row.into_any_element(),
            ));
        }

        // ---- footer: quiet links
        let st = self.state.clone();
        let st2 = self.state.clone();
        // (lane dmove) "Move a server from Discord", where the move is open
        let moving = crate::ui::discord_move::available(&self.state, cx);
        let st_move = self.state.clone();
        let footer = div()
            .flex()
            .flex_wrap()
            .when(super::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(4.))
            .pt(px(16.))
            .border_t_1()
            .border_color(tok::border_subtle())
            .when(moving, |d| {
                d.child(
                    quiet(
                        "home-discord-move",
                        "sign-in",
                        t("Move a server from Discord").into_owned(),
                    )
                    .on_click(move |_, window, cx| {
                        crate::ui::discord_move::open(window, cx, &st_move, None)
                    }),
                )
            })
            .child(
                quiet(
                    "home-feedback",
                    "chat-centered-text",
                    t("Give feedback").into_owned(),
                )
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.open_settings(SettingsTarget::User("feedback".into()), cx)
                    })
                }),
            )
            .child(
                quiet("home-settings", "gear-six", t("Open settings").into_owned()).on_click(
                    move |_, _, cx| {
                        st2.update(cx, |s, cx| {
                            s.open_settings(SettingsTarget::User("account".into()), cx)
                        })
                    },
                ),
            )
            .child(
                quiet(
                    "home-developers",
                    "code",
                    t("Developer Portal").into_owned(),
                )
                .on_click({
                    // the web navigates in the app (`/developers`)
                    let st = self.state.clone();
                    move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.navigate(crate::state::Route::Developers { path: vec![] }, cx)
                        })
                    }
                }),
            );
        content = content.child(footer);
        // `DesignsStrip`: last on the page, it comes late and moves nothing
        if let Some(page) = &self.strip {
            let me = cx.entity().downgrade();
            let set: std::rc::Rc<dyn Fn(&str, bool, &mut gpui::App)> =
                std::rc::Rc::new(move |id, on, cx| {
                    let _ = me.update(cx, |v, cx| {
                        // leaving one stops only that one: the next may have been
                        // entered already
                        let next = if on {
                            Some(id.to_owned())
                        } else {
                            v.strip_playing.clone().filter(|p| p != id)
                        };
                        if v.strip_playing != next {
                            v.strip_playing = next;
                            cx.notify();
                        }
                    });
                });
            content = content.children(super::pages::designs::strip::strip(
                &self.state,
                page,
                self.strip_playing.as_deref(),
                set,
                cx,
            ));
        }

        v_flex()
            .size_full()
            .bg(tok::bg_page())
            .text_color(tok::fg_primary())
            .child(kit::page_header("house").child(kit::header_title(t("Home").into_owned(), 16.)))
            .child(
                div()
                    .id("home-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
}

impl HomeView {
    /// The first run: one filled action, then the other ways in.
    fn render_start(&self, _cx: &mut Context<Self>) -> AnyElement {
        let st = self.state.clone();
        let create = hrow()
            .id("home-create-server")
            .flex_none()
            .h(px(48.))
            .px(px(20.))
            .gap(px(8.))
            .items_center()
            .rounded(px(12.))
            .map(crate::ui::kit::button::filled_look)
            .cursor_pointer()
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(move |_, window, cx| {
                super::modals::add_server(window, cx, &st);
            })
            .child(icon(
                "plus",
                20.,
                crate::ui::frame::tok::current().on_accent,
            ))
            .child(t("Create your server").into_owned());
        let (st1, st2, st3) = (self.state.clone(), self.state.clone(), self.state.clone());
        // (lane dmove) `moveAvailability(client()).open`
        let moving = crate::ui::discord_move::available(&self.state, _cx);
        let st4 = self.state.clone();
        let ways = div()
            .w_full()
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(10.))
            .child(
                way(
                    "home-way-join",
                    "link",
                    t("Join with an invite").into_owned(),
                    t("A friend sent you a link? Paste it here.").into_owned(),
                )
                .on_click(move |_, window, cx| {
                    super::modals::join_server(window, cx, &st1);
                }),
            )
            .when(moving, |d| {
                d.child(
                    way(
                        "home-way-discord-move",
                        "sign-in",
                        t("Move your server from Discord").into_owned(),
                        t("Channels, roles and emoji come over in a few clicks.").into_owned(),
                    )
                    .on_click(move |_, window, cx| {
                        crate::ui::discord_move::open(window, cx, &st4, None)
                    }),
                )
            })
            .child(
                way(
                    "home-way-discover",
                    "compass",
                    t("Find a community").into_owned(),
                    t("Browse servers by what you enjoy.").into_owned(),
                )
                .on_click(move |_, _, cx| st2.update(cx, |s, cx| s.navigate(Route::Discover, cx))),
            )
            .child(
                way(
                    "home-way-friend",
                    "user-plus",
                    t("Add a friend").into_owned(),
                    t("Send a request by username.").into_owned(),
                )
                .on_click(move |_, window, cx| super::friends::open_add_friend(window, cx, &st3)),
            );
        v_flex()
            .gap(px(16.))
            .when(!super::is_rtl(), |d| d.items_start())
            .when(super::is_rtl(), |d| d.items_end())
            .child(create)
            .child(ways)
            .into_any_element()
    }

    /// "Your calendar" (`HomeCalendar.tsx`).
    fn render_calendar(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let today_date = Local::now().date_naive();
        let today = start_of_day(today_date);
        let (week_end, month_end) = spans(today);
        let all = self.all_items();
        let in_week = items_in(&all, today, week_end);
        let in_month = items_in(&all, today, month_end);
        let shown = if self.span == Span::Week {
            &in_week
        } else {
            &in_month
        };
        let busy: HashSet<NaiveDate> = in_week.iter().map(|i| i.starts_at.date_naive()).collect();
        let loading = self.events.is_none() || self.tournaments.is_none();
        let events_on = s
            .config
            .as_ref()
            .is_some_and(|c| c.feature("server_events"));

        let view = cx.entity();
        let seg = super::settings::parts::segmented(
            &super::colors(cx),
            "home-calendar-span",
            &self.span,
            vec![
                (
                    Span::Week,
                    t_args("This week ({0})", &[("0", kit::n(in_week.len() as i64))]).into(),
                    None,
                ),
                (
                    Span::Month,
                    t_args("This month ({0})", &[("0", kit::n(in_month.len() as i64))]).into(),
                    None,
                ),
            ],
            move |v, _, cx| {
                view.update(cx, |this, cx| {
                    this.span = v;
                    cx.notify();
                })
            },
        );
        let head = hrow()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(12.))
            .gap_y(px(8.))
            .child(
                hrow()
                    .gap(px(8.))
                    .items_center()
                    .child(icon(
                        "calendar",
                        18.,
                        crate::ui::kit::icon::tint(tok::fg_primary()),
                    )) // (lane icons) currentColor + icon.css mix
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(t("Your calendar").into_owned()),
                    ),
            )
            .child(seg);

        let mut days = hrow().gap(px(6.));
        for date in week_days(today_date) {
            let is_today = date == today_date;
            let past = date < today_date;
            let has = busy.contains(&date);
            let (fg_small, fg_big) = if is_today {
                (gpui::white(), gpui::white())
            } else {
                (tok::fg_muted(), tok::fg_primary())
            };
            let dot = if has {
                if is_today {
                    gpui::white()
                } else {
                    tok::accent()
                }
            } else {
                gpui::transparent_black()
            };
            days = days.child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .pt(px(8.))
                    .pb(px(6.))
                    .rounded(px(12.))
                    .bg(if is_today {
                        tok::accent()
                    } else {
                        tok::nav_hover()
                    })
                    .when(past, |d| d.opacity(0.75))
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .text_color(fg_small)
                            // a narrow page (split screen) broke "الخميس" in two
                            .whitespace_nowrap()
                            .child(fmt_date(
                                date,
                                if zrzur_i18n::locale().code() == "ar" {
                                    "%A"
                                } else {
                                    "%a"
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg_big)
                            .child(date.day().to_string()),
                    )
                    .child(div().size(px(5.)).rounded_full().bg(dot)),
            );
        }

        let body: AnyElement = if shown.is_empty() {
            let mut empty = v_flex()
                .gap(px(2.))
                .py(px(8.))
                .items_center()
                .text_size(px(13.))
                .line_height(px(18.));
            if loading {
                empty = empty.child(
                    div()
                        .text_center()
                        .text_color(tok::fg_muted())
                        .child(t("Loading your calendar…").into_owned()),
                );
            } else {
                empty = empty
                    .child(
                        div()
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(if self.span == Span::Week {
                                kit::says(t("Nothing planned this week.").into_owned())
                            } else {
                                kit::says(t("Nothing planned this month.").into_owned())
                            }),
                    )
                    .child(div().text_center().text_color(tok::fg_muted()).child(crate::ui::dir_text::says(
                        t("Events you answer, tournaments you join and anything you add yourself show up here.").into_owned(),
                    )));
            }
            empty.into_any_element()
        } else {
            let mut list = v_flex().gap(px(4.));
            for item in shown {
                list = list.child(self.calendar_row(item, today_date, cx));
            }
            list.into_any_element()
        };

        let mut card = v_flex()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .shadow(kit::card_lift())
            .child(head)
            .child(days)
            .child(body);
        if events_on {
            card = card.child(
                hrow().map(crate::ui::kit::justify_row_end).child(
                    div()
                        .id("home-calendar-full")
                        .cursor_pointer()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::accent_text())
                        .hover(|d| d.underline())
                        .on_click({
                            let st = self.state.clone();
                            move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::MyEvents, cx))
                        })
                        .child(t("Open the full calendar").into_owned()),
                ),
            );
        }
        card.into_any_element()
    }

    fn calendar_row(
        &self,
        item: &CalendarItem,
        today: NaiveDate,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let at = item.starts_at;
        let day = at.date_naive();
        let time = fmt_time(at);
        let when = if day == today {
            t_args("Today, {time}", &[("time", kit::s(time))])
        } else if day == today + Duration::days(1) {
            t_args("Tomorrow, {time}", &[("time", kit::s(time))])
        } else if day < today + Duration::days(7) {
            format!("{}, {time}", fmt_date(day, "%A"))
        } else {
            format!("{}, {time}", fmt_date(day, "%a, %-d %b"))
        };
        let state_label = if item.live {
            Some(t_ctx("scheduled events", "Now"))
        } else {
            item.state.map(|st| match st {
                ItemState::Going => t_ctx("event answer", "Going"),
                ItemState::Maybe => t_ctx("event answer", "Maybe"),
                ItemState::Registered => t_ctx("tournament entry", "Registered"),
                ItemState::CheckedIn => t_ctx("tournament entry", "Checked in"),
                ItemState::Added => t("In your calendar"),
            })
        };
        let (kind_icon, kind_label) = match item.kind {
            Kind::Event => ("calendar", t("Event")),
            Kind::Tournament => ("trophy", t("Tournament")),
            Kind::Personal => ("note-pencil", t("Your own")),
        };
        let server = item
            .server
            .as_ref()
            .and_then(|id| s.store.servers.get(id))
            .map(|s| s.name.clone());
        let dot = || div().opacity(0.6).child("·");
        let mut sub = hrow()
            .gap(px(4.))
            .items_center()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_muted())
            .overflow_hidden()
            .whitespace_nowrap()
            .child(icon(kind_icon, 14., tok::fg_muted()))
            .child(kind_label.into_owned());
        if let Some(name) = server {
            sub = sub.child(dot()).child(name);
        }
        sub = sub.child(dot()).child(when);

        let st = self.state.clone();
        let target = item.server.clone();
        let (item_id, item_kind) = (item.id.clone(), item.kind);
        let view = cx.entity().downgrade();
        hrow()
            .id(SharedString::from(format!("home-calendar-{}", item.id)))
            .min_h(px(56.))
            .gap(px(12.))
            .items_center()
            .when(!super::is_rtl(), |d| d.pl(px(8.)).pr(px(12.)))
            .when(super::is_rtl(), |d| d.pr(px(8.)).pl(px(12.)))
            .py(px(6.))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .on_click(move |_, window, cx| match item_kind {
                // your own entry: change or remove it (`calendar_entry`)
                Kind::Personal => {
                    let entry = super::modals::events::open_calendar_entry(
                        window,
                        cx,
                        &st,
                        Some(item_id.clone()),
                        None,
                    );
                    reload_when_closed(&view, &entry, cx);
                }
                // the event's page (ui/pages/events.rs)
                Kind::Event => {
                    if let Some(server) = &target {
                        let route = Route::ServerEvents {
                            server: server.clone(),
                            event: Some(item_id.clone()),
                        };
                        st.update(cx, |s, cx| s.navigate(route, cx));
                    }
                }
                // the tournament's page (`tournamentHref`, ui/pages/tournaments.rs)
                Kind::Tournament => {
                    if let Some(server) = &target {
                        crate::ui::pages::tournaments::open_tournament(&st, server, &item_id, cx);
                    }
                }
            })
            .child(
                v_flex()
                    .flex_none()
                    .w(px(44.))
                    .items_center()
                    .py(px(4.))
                    .rounded(px(10.))
                    .bg(tok::nav_hover())
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary())
                            .child(day.day().to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .text_color(tok::fg_muted())
                            .child(fmt_date(day, "%b")),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        kit::auto_dir(&item.title)
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary()),
                    )
                    .child(sub),
            )
            .when_some(state_label, |d, label| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(10.))
                        .rounded(px(11.))
                        .line_height(px(22.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(item.live, |d| d.bg(tok::accent()).text_color(gpui::white()))
                        .when(!item.live, |d| {
                            d.bg(tok::accent_14()).text_color(tok::accent_text())
                        })
                        .child(label.into_owned()),
                )
            })
            .into_any_element()
    }
}

/// A titled section: the heading (15/24 semibold) with an optional link at
/// the end, 12 above the content.
fn section(title: String, more: Option<AnyElement>, content: AnyElement) -> gpui::Div {
    v_flex()
        .gap(px(12.))
        .child(
            hrow()
                .min_h(px(24.))
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(title),
                )
                .children(more),
        )
        .child(content)
}

/// How many rooms the page shows, and faces in each
const MOST_ROOMS: usize = 6;
const MOST_FACES: usize = 4;

/// The voice rooms of your servers with people in them: those with friends
/// first, then the fuller ones. (Channel, people.)
pub fn rooms_with_people(store: &zrzur_core::Store) -> Vec<(&v0::Channel, Vec<&str>)> {
    let friend = |id: &str| {
        store
            .users
            .get(id)
            .is_some_and(|u| u.relationship == v0::RelationshipStatus::Friend)
    };
    let mut rooms: Vec<(&v0::Channel, Vec<&str>)> = store
        .voice
        .iter()
        .filter(|(_, people)| !people.is_empty())
        .filter_map(|(id, people)| {
            let channel = store.channels.get(id)?;
            let v0::Channel::TextChannel { server, .. } = channel else {
                return None;
            };
            store.servers.get(server)?;
            let mut people: Vec<&str> = people.iter().map(|person| person.id.as_str()).collect();
            people.sort_by_key(|id| (!friend(id), *id));
            Some((channel, people))
        })
        .collect();
    rooms.sort_by_cached_key(|(channel, people)| {
        let friends = people.iter().filter(|id| friend(id)).count();
        (
            std::cmp::Reverse(friends),
            std::cmp::Reverse(people.len()),
            channel.id().to_owned(),
        )
    });
    rooms.truncate(MOST_ROOMS);
    rooms
}

/// A server tile (`ServerTile`): 104+ wide, padding 12 8, radius 14.
fn server_tile(id: SharedString, unread: bool) -> gpui::Stateful<gpui::Div> {
    v_flex()
        .id(id)
        .relative()
        .w(px(120.))
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .py(px(12.))
        .px(px(8.))
        .rounded(px(14.))
        .border_1()
        .border_color(gpui::transparent_black())
        .cursor_pointer()
        .hover(|d| d.bg(tok::bg_raised()).border_color(tok::border_soft()))
        .active(|d| d.bg(tok::nav_selected()))
        .when(unread, |d| {
            // an unread server: a small dot as on the rail
            d.child(
                div()
                    .absolute()
                    .top(px(12.))
                    .at_end_edge(px(28.))
                    .size(px(8.))
                    .rounded_full()
                    .bg(tok::unread()),
            )
        })
}

fn tile_label(name: &str, unread: bool) -> impl IntoElement {
    kit::auto_dir(name)
        .max_w_full()
        .truncate()
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(if unread {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if unread {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        })
}

/// One way to start (`Way`): icon, what it is, one line, a caret.
fn way(
    id: &'static str,
    icon_name: &'static str,
    title: String,
    line: String,
) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .flex_1()
        .min_w(px(240.))
        .min_h(px(64.))
        .p(px(12.))
        .gap(px(12.))
        .items_center()
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
        .cursor_pointer()
        .hover(|d| {
            d.bg(tok::card_bg_hover())
                .border_color(tok::border_strong())
        })
        .active(|d| d.bg(tok::slate2()))
        .child(
            div()
                .w(px(24.))
                .flex_none()
                .flex()
                .justify_center()
                .child(icon(icon_name, 20., tok::icon_neutral())),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(kit::start(
                    div()
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(title),
                ))
                .child(kit::start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(tok::fg_secondary())
                        .child(line),
                )),
        )
        .child(icon("caret-right", 16., tok::fg_muted()))
}

/// A small text link with an icon (`FooterLink` / `Quiet`): 32 high,
/// padding 0 8, radius 10, 13/500 secondary.
fn quiet(id: &'static str, icon_name: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .group(id)
        .h(px(32.))
        .px(px(8.))
        .gap(px(8.))
        .items_center()
        .rounded(px(10.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tok::fg_secondary())
        .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
        .active(|d| d.bg(tok::nav_selected()))
        // (lane fixQ) the settings gear turns on hover, as every gear does
        .when(crate::ui::kit::alive::is_gear(icon_name), |d| {
            d.relative().child(crate::ui::kit::alive::gear(
                id,
                16.,
                tok::icon_neutral(),
                tok::icon_hover(),
            ))
        })
        .when(!crate::ui::kit::alive::is_gear(icon_name), |d| {
            d.child(
                div()
                    .relative()
                    .size(px(16.))
                    .child(icon(icon_name, 16., tok::icon_neutral()))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .opacity(0.)
                            .group_hover(id, |s| s.opacity(1.))
                            .child(icon(icon_name, 16., tok::icon_hover())),
                    ),
            )
        })
        .child(label)
        .when(crate::ui::kit::alive::is_gear(icon_name), |d| {
            d.child(crate::ui::kit::alive::sensor(id))
        })
}

/// Development commands for Home (debug builds): `home` opens it,
/// Read the calendar again once the `calendar_entry` dialog is gone (saved,
/// removed or closed).
fn reload_when_closed<V: 'static>(
    view: &WeakEntity<HomeView>,
    entry: &Entity<V>,
    cx: &mut gpui::App,
) {
    let Some(view) = view.upgrade() else { return };
    view.update(cx, |_, cx| {
        cx.observe_release(entry, |this, _, cx| {
            this.loaded = false;
            this.ensure_loaded(cx);
        })
        .detach();
    });
}

/// `home-span week|month`, `home-reload`.
pub fn dev(cmd: &str, _arg: &str, state: &Entity<AppState>, cx: &mut gpui::App) -> bool {
    match cmd {
        "home" => {
            state.update(cx, |s, cx| s.navigate(Route::Home, cx));
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod room_tests {
    use super::*;
    use serde_json::json;

    /// Friends' rooms come first, then the fuller ones; empty rooms and rooms
    /// of a server you left are not shown
    #[test]
    fn rooms_with_friends_come_first() {
        let mut store = zrzur_core::Store::default();
        let server = json!({ "_id": "S", "owner": "O", "name": "Crew", "channels": [], "default_permissions": 0, "approximate_member_count": 4 });
        store
            .servers
            .insert("S".into(), serde_json::from_value(server).unwrap());
        for (id, relationship) in [("friend", "Friend"), ("other", "None")] {
            let user = json!({ "_id": id, "username": id, "discriminator": "0001", "relationship": relationship, "online": true });
            store
                .users
                .insert(id.into(), serde_json::from_value(user).unwrap());
        }
        for (id, server, people) in [
            ("empty", "S", vec![]),
            ("full", "S", vec!["other", "b", "c"]),
            ("with-friend", "S", vec!["other", "friend"]),
            ("left", "gone", vec!["friend"]),
        ] {
            let channel = json!({ "channel_type": "TextChannel", "_id": id, "server": server, "name": id, "voice": {} });
            store
                .channels
                .insert(id.into(), serde_json::from_value(channel).unwrap());
            let people = people.iter().map(|person| {
                serde_json::from_value(json!({
                    "id": person, "joined_at": "2026-12-31T00:00:00Z", "is_receiving": true, "is_publishing": true,
                    "screensharing": false, "camera": false
                }))
                .unwrap()
            });
            store.voice.insert(id.into(), people.collect());
        }

        let rooms = rooms_with_people(&store);
        let order: Vec<&str> = rooms.iter().map(|(channel, _)| channel.id()).collect();
        assert_eq!(order, ["with-friend", "full"]);
        assert_eq!(
            rooms[0].1,
            ["friend", "other"],
            "a friend's face is the first"
        );
    }
}

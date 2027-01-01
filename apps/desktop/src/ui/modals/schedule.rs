//! (lane dlgmsg) Deleting many messages and sending later:
//!
//! | web (`components/…`)                                         | here                         |
//! |--------------------------------------------------------------|------------------------------|
//! | `modal/modals/BulkDeleteMessages.tsx`                        | [`open_bulk_delete`]         |
//! | `app/interface/channels/text/messageSelection.ts` (age split)| [`split_by_age`], [`pick_recent`] |
//! | `modal/modals/ScheduleMessage.tsx`                           | [`open_schedule_message`]    |
//! | `app/interface/saved/savedModel.ts` (`presetTimes`, …)       | [`preset_times`], [`suggested_custom_time`] |
//! | `app/interface/scheduled/scheduledModel.ts`, `silent.ts`     | [`schedule_problem`], [`take_silent_prefix`] |
//! | `modal/modals/ScheduledMessages.tsx`                         | [`open_scheduled_messages`]  |

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::rc::Rc;

use chrono::{DateTime, Local, TimeZone, Timelike};
use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args};

use super::events::{DateFieldProps, DatePick, date_time_card};
use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::AppState;
use crate::ui::settings::parts;
use crate::ui::{arg, colors, is_rtl, tf};

/// A callback after a dialog did its work.
pub type OnDone = Rc<dyn Fn(&mut Window, &mut App)>;

fn act<V: 'static>(
    view: &Entity<V>,
    f: fn(&mut V, &mut Window, &mut Context<V>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |window, cx| {
        let _ = view.update(cx, |v, cx| f(v, window, cx));
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn local(ms: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Local::now)
}

// ------------------------------------------------------------ dayjs

/// dayjs `LT` of the person's language (en "3:00 PM", the others 24 hours).
pub fn lt(at: DateTime<Local>) -> String {
    if zrzur_i18n::locale().code() == "en" {
        at.format("%-I:%M %p").to_string()
    } else {
        at.format("%H:%M").to_string()
    }
}

/// A dayjs pattern with `[literal]`, `LT`, `dddd`, `ddd`, `LL` and `L`.
pub fn dayjs(at: DateTime<Local>, pattern: &str) -> String {
    let loc = super::events::chrono_locale();
    let mut out = String::new();
    let mut rest = pattern;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('[') {
            let end = r.find(']').unwrap_or(r.len());
            out.push_str(&r[..end]);
            rest = r.get(end + 1..).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("LT") {
            out.push_str(&lt(at));
            rest = r;
        } else if let Some(r) = rest.strip_prefix("dddd") {
            out.push_str(&crate::ui::time::intl_tidy(
                at.format_localized("%A", loc).to_string(),
            ));
            rest = r;
        } else if let Some(r) = rest.strip_prefix("ddd") {
            // (lane rtlfix) dayjs's Arabic short weekday, not chrono's one letter
            match crate::ui::time::dayjs_ar_ddd(chrono::Datelike::weekday(&at)) {
                Some(d) => out.push_str(d),
                None => out.push_str(&at.format_localized("%a", loc).to_string()),
            }
            rest = r;
        } else if let Some(r) = rest.strip_prefix("LL") {
            out.push_str(
                at.format_localized(&crate::ui::time::intl_pattern("%e %B %Y"), loc)
                    .to_string()
                    .trim(),
            );
            rest = r;
        } else if let Some(r) = rest.strip_prefix('L') {
            out.push_str(&at.format_localized("%x", loc).to_string());
            rest = r;
        } else {
            let c = rest.chars().next().unwrap_or_default();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    // (lane setx) an Arabic date keeps its order
    crate::ui::dir_text::line(out).to_string()
}

/// dayjs `calendar()`: today, tomorrow, yesterday, this or last week, else
/// the date.
pub fn calendar(ms: i64) -> String {
    let at = local(ms);
    let days = (at.date_naive() - Local::now().date_naive()).num_days();
    let pattern = match days {
        0 => t("[Today at] LT"),
        1 => t("[Tomorrow at] LT"),
        -1 => t("[Yesterday at] LT"),
        2..=6 => t("dddd [at] LT"),
        -6..=-2 => t("[Last] dddd [at] LT"),
        _ => t("L"),
    };
    dayjs(at, &pattern)
}

// ------------------------------------------------------- bulk delete

/// `BULK_DELETE_MAX`: the server takes 100 ids at most.
pub const BULK_DELETE_MAX: usize = 100;
/// `BULK_DELETE_MAX_AGE_MS`: 7 days.
pub const BULK_DELETE_MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const AGE_MARGIN_MS: i64 = 60 * 1000;
const RECENT_COUNTS: [usize; 3] = [10, 50, 100];

/// `splitByAge`: ids a bulk delete still takes, and those too old for it.
pub fn split_by_age(ids: &[String], now: i64) -> (Vec<String>, Vec<String>) {
    let mut deletable = vec![];
    let mut too_old = vec![];
    for id in ids {
        let age = now - crate::ui::time::ulid_ms(id);
        if age < BULK_DELETE_MAX_AGE_MS - AGE_MARGIN_MS {
            deletable.push(id.clone());
        } else {
            too_old.push(id.clone());
        }
    }
    (deletable, too_old)
}

/// `pickRecent`: the newest `count` messages (one member's when given)
/// that a bulk delete still takes.
pub fn pick_recent(
    messages: &[(String, String)],
    count: usize,
    author: Option<&str>,
    now: i64,
) -> Vec<String> {
    let limit = count.min(BULK_DELETE_MAX);
    let candidates: Vec<String> = messages
        .iter()
        .filter(|(_, a)| author.is_none_or(|w| a == w))
        .map(|(id, _)| id.clone())
        .collect();
    let (mut deletable, _) = split_by_age(&candidates, now);
    deletable.sort_by(|a, b| b.cmp(a));
    deletable.truncate(limit);
    deletable
}

/// "Delete selected messages" (`ids`) or "Delete recent messages".
/// `on_done` runs after the delete (the web's `cancelSelection`).
pub fn open_bulk_delete(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    ids: Option<Vec<String>>,
    on_done: Option<OnDone>,
) -> Entity<BulkDelete> {
    let view = cx.new(|_| BulkDelete {
        state: state.clone(),
        channel: channel.to_owned(),
        ids,
        on_done,
        recent: None,
        count: RECENT_COUNTS[0],
        author: None,
        pending: false,
        error: None,
    });
    if view.read(cx).ids.is_none() {
        view.update(cx, |v, cx| v.load(window, cx));
    }
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, BulkDelete::dev);
    view
}

pub struct BulkDelete {
    state: Entity<AppState>,
    channel: String,
    ids: Option<Vec<String>>,
    on_done: Option<OnDone>,
    /// (id, author id) newest first, and the authors' names
    recent: Option<(Vec<(String, String)>, Vec<(String, String)>)>,
    count: usize,
    author: Option<String>,
    pending: bool,
    error: Option<String>,
}

impl BulkDelete {
    /// `count <n>`, `from <user>|any`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "count" => self.count = arg.parse().unwrap_or(self.count),
            "from" => self.author = (arg != "any" && !arg.is_empty()).then(|| arg.to_owned()),
            "ok" => self.remove(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.channel.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.recent_messages_json(&channel, 100).await },
            |this: &mut Self, r, _, cx| {
                match r {
                    Ok(v) => this.recent = Some(read_recent(&this.state, &v, cx)),
                    Err(e) => {
                        this.error = Some(e);
                        this.recent = Some((vec![], vec![]));
                    }
                }
                cx.notify();
            },
        );
    }

    /// Ids the request will carry, and how many were left out for age.
    fn plan(&self) -> (Vec<String>, usize) {
        let now = now_ms();
        match &self.ids {
            Some(ids) => {
                let (deletable, too_old) = split_by_age(ids, now);
                (deletable, too_old.len())
            }
            None => {
                let messages = self.recent.as_ref().map(|r| r.0.as_slice()).unwrap_or(&[]);
                (
                    pick_recent(messages, self.count, self.author.as_deref(), now),
                    0,
                )
            }
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ids, _) = self.plan();
        if ids.is_empty() || self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let channel = self.channel.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.bulk_delete(&channel, &ids).await },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(()) => {
                        window.close_dialog(cx);
                        if let Some(f) = this.on_done.clone() {
                            f(window, cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// The messages of a `?include_users=true` answer as (id, author) and the
/// display names of their authors (nickname, display name, username).
fn read_recent(
    state: &Entity<AppState>,
    v: &Value,
    cx: &App,
) -> (Vec<(String, String)>, Vec<(String, String)>) {
    let messages = v
        .get("messages")
        .or(Some(v))
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    let users = v
        .get("users")
        .and_then(|u| u.as_array())
        .cloned()
        .unwrap_or_default();
    let members = v
        .get("members")
        .and_then(|u| u.as_array())
        .cloned()
        .unwrap_or_default();
    let s = state.read(cx);
    let mut list = vec![];
    let mut authors: Vec<(String, String)> = vec![];
    for m in &messages {
        let id = m
            .get("_id")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_owned();
        let author = m
            .get("author")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_owned();
        if id.is_empty() {
            continue;
        }
        if !author.is_empty() && !authors.iter().any(|(a, _)| *a == author) {
            let nick = members
                .iter()
                .find(|x| x.pointer("/_id/user").and_then(|u| u.as_str()) == Some(author.as_str()))
                .and_then(|x| x.get("nickname").and_then(|n| n.as_str()));
            let user = users
                .iter()
                .find(|x| x.get("_id").and_then(|u| u.as_str()) == Some(author.as_str()));
            let name = nick
                .map(str::to_owned)
                .or_else(|| {
                    user.and_then(|u| u.get("display_name").and_then(|n| n.as_str()))
                        .map(str::to_owned)
                })
                .or_else(|| {
                    user.and_then(|u| u.get("username").and_then(|n| n.as_str()))
                        .map(str::to_owned)
                })
                .or_else(|| {
                    m.pointer("/webhook/name")
                        .and_then(|n| n.as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| crate::ui::people::name_in(&s.store, &author, None));
            authors.push((author.clone(), name));
        }
        list.push((id, author));
    }
    (list, authors)
}

impl Render for BulkDelete {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let (ids, too_old) = self.plan();
        let n = ids.len();
        let loading = self.ids.is_none() && self.recent.is_none();
        let title = if self.ids.is_some() {
            t("Delete selected messages")
        } else {
            t("Delete recent messages")
        };
        let mut body = v_flex().w_full().gap(px(15.));
        if self.ids.is_none() {
            let weak = me.downgrade();
            let count_label = t_args(
                "{value, plural, one {Last # message} other {Last # messages}}",
                &[("value", (self.count as i64).into())],
            );
            body = body.child(frame::select_field(
                &p,
                "bulk-count",
                Some(t("How many").into_owned().into()),
                count_label,
                338.,
                move |menu, _, _| {
                    let mut menu = menu;
                    for c in RECENT_COUNTS {
                        let weak = weak.clone();
                        let label = t_args(
                            "{value, plural, one {Last # message} other {Last # messages}}",
                            &[("value", (c as i64).into())],
                        );
                        menu = menu.item(SelectItem::new(label).on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |v, cx| {
                                v.count = c;
                                cx.notify();
                            });
                        }));
                    }
                    menu
                },
            ));
            let authors = self
                .recent
                .as_ref()
                .map(|r| r.1.clone())
                .unwrap_or_default();
            let from_label = match &self.author {
                Some(a) => authors
                    .iter()
                    .find(|(id, _)| id == a)
                    .map(|(_, n)| n.clone())
                    .unwrap_or_default(),
                None => t("Anyone").into_owned(),
            };
            let weak = me.downgrade();
            body = body.child(frame::select_field(
                &p,
                "bulk-from",
                Some(t("From").into_owned().into()),
                from_label,
                338.,
                move |menu, _, _| {
                    let any = {
                        let weak = weak.clone();
                        SelectItem::new(t("Anyone").into_owned()).on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |v, cx| {
                                v.author = None;
                                cx.notify();
                            });
                        })
                    };
                    let mut menu = menu.item(any);
                    for (id, name) in authors.iter().cloned() {
                        let weak = weak.clone();
                        menu = menu.item(
                            SelectItem::new(crate::ui::dir_text::auto_line(&name)).on_click(
                                move |_, _, cx| {
                                    let _ = weak.update(cx, |v, cx| {
                                        v.author = Some(id.clone());
                                        cx.notify();
                                    });
                                },
                            ),
                        );
                    }
                    menu
                },
            ));
        }
        let line = if loading {
            t("Looking for messages…").into_owned()
        } else if n == 0 {
            t("There is nothing to delete: only messages from the last 7 days can be deleted together.").into_owned()
        } else {
            tf(
                "{0, plural, one {# message will be deleted for everyone. This cannot be undone.} other {# messages will be deleted for everyone. This cannot be undone.}}",
                &[(n as i64).into()],
            )
        };
        body = body.child(div().child(crate::ui::dir_text::says(line)));
        if too_old > 0 {
            body = body.child(div().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_secondary).child(crate::ui::dir_text::says(tf(
                "{0, plural, one {# message is older than 7 days and stays; delete it on its own.} other {# messages are older than 7 days and stay; delete them one by one.}}",
                &[(too_old as i64).into()],
            ))));
        }
        if let Some(e) = &self.error {
            body = body.child(div().text_color(p.error).child(e.clone()));
        }
        Frame::new("bulk-delete")
            .danger()
            .title(title.into_owned())
            .disabled(self.pending)
            .child(body)
            .action(Action::cancel())
            .action(
                Action::new(tf(
                    "{0, plural, one {Delete # message} other {Delete # messages}}",
                    &[(n as i64).into()],
                ))
                .variant(ActionVariant::Destructive)
                .icon(L::Trash)
                .disabled(n == 0 || loading)
                .loading(self.pending)
                .on_click(act(&me, Self::remove)),
            )
    }
}

// ------------------------------------------------------------ schedule

/// `TONIGHT_HOUR`, `MORNING_HOUR`, the lead for "Tonight", night owls.
const TONIGHT_HOUR: u32 = 20;
const MORNING_HOUR: u32 = 9;
const TONIGHT_LEAD_MS: i64 = 30 * 60_000;
const NIGHT_OWL_HOUR: u32 = 4;
/// `SCHEDULE_MIN_AHEAD_MS`
const SCHEDULE_MIN_AHEAD_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    In20m,
    In1h,
    Tonight,
    Morning { same_day: bool },
}

fn at_hour(now: DateTime<Local>, days: i64, hour: u32) -> DateTime<Local> {
    let day = now.date_naive() + chrono::Duration::days(days);
    let naive = day
        .and_hms_opt(hour, 0, 0)
        .unwrap_or_else(|| now.naive_local());
    Local.from_local_datetime(&naive).earliest().unwrap_or(now)
}

/// `presetTimes`: in 20 minutes, in 1 hour, tonight at 20:00 (when it is at
/// least half an hour away), the next morning at 9:00 (this morning before 4).
pub fn preset_times(now: DateTime<Local>) -> Vec<(Preset, DateTime<Local>)> {
    let mut list = vec![
        (Preset::In20m, now + chrono::Duration::minutes(20)),
        (Preset::In1h, now + chrono::Duration::minutes(60)),
    ];
    let tonight = at_hour(now, 0, TONIGHT_HOUR);
    if (tonight - now).num_milliseconds() >= TONIGHT_LEAD_MS {
        list.push((Preset::Tonight, tonight));
    }
    let same_day = now.hour() < NIGHT_OWL_HOUR;
    let morning = at_hour(now, if same_day { 0 } else { 1 }, MORNING_HOUR);
    list.push((Preset::Morning { same_day }, morning));
    list
}

/// `suggestedCustomTime`: an hour on, rounded up to the half hour.
pub fn suggested_custom_time(now: DateTime<Local>) -> DateTime<Local> {
    let at = now + chrono::Duration::minutes(60);
    let m = at.minute();
    let base = at
        .with_second(0)
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(at);
    match m {
        0 => base,
        1..=30 => base.with_minute(30).unwrap_or(base),
        _ => base.with_minute(0).unwrap_or(base) + chrono::Duration::hours(1),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleProblem {
    Past,
    Far,
}

/// `scheduleProblem`: at least a minute ahead, at most `max_days`.
pub fn schedule_problem(at: i64, now: i64, max_days: i64) -> Option<ScheduleProblem> {
    if at < now + SCHEDULE_MIN_AHEAD_MS {
        return Some(ScheduleProblem::Past);
    }
    if at > now + max_days * 24 * 60 * 60_000 {
        return Some(ScheduleProblem::Far);
    }
    None
}

/// `takeSilentPrefix`: "@silent" typed at the start is the choice and is
/// not sent.
pub fn take_silent_prefix(content: &str) -> (String, bool) {
    let lower = content.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("@silent") {
        if rest.is_empty() {
            return (String::new(), true);
        }
        if rest.starts_with(char::is_whitespace) {
            let cut = content.len() - rest.len();
            return (content[cut..].trim_start().to_owned(), true);
        }
    }
    (content.to_owned(), false)
}

/// `SILENT_FLAG`
pub const SILENT_FLAG: i64 = 1 << 1;

/// The last `max_days_ahead` the server named (30 until it answers).
#[derive(Default)]
struct MaxDays(Option<i64>);
impl gpui::Global for MaxDays {}

fn max_days(cx: &App) -> i64 {
    cx.try_global::<MaxDays>().and_then(|m| m.0).unwrap_or(30)
}

/// "Schedule message" for the composer's text (`content`, `replies` as
/// `{ id, mention }`), or "Edit scheduled message" for `scheduled` (the
/// server's object). `on_scheduled` runs after it was saved (the composer
/// empties its box; the list refreshes).
pub fn open_schedule_message(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    content: &str,
    silent: bool,
    replies: Vec<Value>,
    scheduled: Option<Value>,
    on_scheduled: Option<OnDone>,
) -> Entity<ScheduleMessage> {
    let now = Local::now();
    let typed = take_silent_prefix(
        scheduled
            .as_ref()
            .and_then(|s| s.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or(content),
    );
    let at = match scheduled
        .as_ref()
        .and_then(|s| s.get("send_at"))
        .and_then(|x| x.as_i64())
    {
        Some(ms) => local(ms.max(now.timestamp_millis() + 5 * 60_000)),
        None => suggested_custom_time(now),
    };
    let silent = scheduled
        .as_ref()
        .and_then(|s| s.get("silent"))
        .and_then(|x| x.as_bool())
        .unwrap_or(silent || typed.1);
    let view = cx.new(|cx| {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(3)
                .default_value(typed.0.clone())
        });
        let subs = vec![cx.subscribe_in(
            &text,
            window,
            |_: &mut ScheduleMessage, _, _: &InputEvent, _, cx| cx.notify(),
        )];
        ScheduleMessage {
            state: state.clone(),
            channel: channel.to_owned(),
            replies,
            custom: scheduled.is_some(),
            editing: scheduled
                .as_ref()
                .and_then(|s| s.get("_id"))
                .and_then(|x| x.as_str())
                .map(str::to_owned),
            on_scheduled,
            now,
            at,
            pick: DatePick::new(Some(at)),
            text,
            silent,
            busy: false,
            error: None,
            problem: None,
            _subs: subs,
        }
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    super::dev_view(cx, &view, ScheduleMessage::dev);
    view
}

pub struct ScheduleMessage {
    state: Entity<AppState>,
    channel: String,
    replies: Vec<Value>,
    custom: bool,
    editing: Option<String>,
    on_scheduled: Option<OnDone>,
    now: DateTime<Local>,
    at: DateTime<Local>,
    pick: DatePick,
    text: Entity<TextareaState>,
    silent: bool,
    busy: bool,
    error: Option<String>,
    problem: Option<String>,
    _subs: Vec<Subscription>,
}

impl ScheduleMessage {
    /// `preset <n>`, `custom`, `silent`, `ok`, `in <minutes>` (custom time)
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "preset" => {
                let list = self.presets();
                if let Some((_, at)) = arg.parse::<usize>().ok().and_then(|i| list.get(i).copied())
                {
                    self.choose(at, window, cx);
                }
            }
            "custom" => self.custom = !self.custom,
            "silent" => self.silent = !self.silent,
            "in" => self.at = Local::now() + chrono::Duration::minutes(arg.parse().unwrap_or(60)),
            "ok" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The ready times, without "in 20 minutes".
    fn presets(&self) -> Vec<(Preset, DateTime<Local>)> {
        preset_times(self.now)
            .into_iter()
            .filter(|(p, _)| *p != Preset::In20m)
            .collect()
    }

    fn text(&self, cx: &App) -> String {
        self.text.read(cx).value().to_string()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.at;
        self.choose(at, window, cx);
    }

    /// `set` then close: checks the time and the words, then makes or
    /// changes the scheduled message.
    fn choose(&mut self, at: DateTime<Local>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let max = max_days(cx);
        if let Some(wrong) = schedule_problem(at.timestamp_millis(), now_ms(), max) {
            self.problem = Some(match wrong {
                ScheduleProblem::Past => t("Pick a time at least a minute ahead.").into_owned(),
                ScheduleProblem::Far => tf("Pick a time within the next {0} days.", &[max.into()]),
            });
            cx.notify();
            return;
        }
        let text = self.text(cx);
        if text.trim().is_empty() {
            self.problem = Some(t("Write a message first.").into_owned());
            cx.notify();
            return;
        }
        self.problem = None;
        self.error = None;
        self.busy = true;
        cx.notify();
        let send_at = at.timestamp_millis();
        let silent = self.silent;
        let editing = self.editing.clone();
        let mut body = json!({ "content": text, "send_at": send_at, "silent": silent });
        if editing.is_none() {
            body["channel"] = json!(self.channel);
            if !self.replies.is_empty() {
                body["replies"] = json!(self.replies);
            }
        }
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                match editing {
                    Some(id) => api.edit_scheduled_message(&id, &body).await,
                    None => api.schedule_message(&body).await,
                }
            },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        // chat's scheduled mark counts again (lane chatfx)
                        crate::ui::chat::refresh_scheduled(&this.state, cx);
                        if let Some(f) = this.on_scheduled.clone() {
                            f(window, cx);
                        }
                        crate::ui::kit::snackbar::Snackbars::show(
                            crate::ui::kit::snackbar::SnackbarItem::new(tf(
                                "Message scheduled for {0}.",
                                &[arg(calendar(send_at))],
                            )),
                            cx,
                        );
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn set_at(&mut self, at: DateTime<Local>, _window: &mut Window, cx: &mut Context<Self>) {
        self.at = at;
        self.problem = None;
        cx.notify();
    }
}

/// `Choice`: a 44px box row, the name at the start and the time (or a
/// caret) at the end.
fn choice(
    p: &crate::theme::Palette,
    id: impl Into<gpui::ElementId>,
    name: String,
    end: gpui::AnyElement,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.card_hover;
    let active = p.selected;
    parts::hrow()
        .id(id)
        .w_full()
        .min_h(px(44.))
        .px(px(12.))
        .py(px(8.))
        .gap(px(12.))
        .items_center()
        .justify_between()
        .rounded(px(frame::BOX_RADIUS))
        .border_1()
        .border_color(frame::box_border())
        .bg(frame::box_bg())
        .text_size(px(15.))
        .text_color(p.fg_primary)
        .when(disabled, |d| d.opacity(0.6))
        .when(!disabled, move |d| {
            d.cursor_pointer()
                .hover(move |d| d.bg(hover))
                .active(move |d| d.bg(active))
        })
        .child(div().min_w_0().child(name))
        .child(end)
}

impl Render for ScheduleMessage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let weak = me.downgrade();
        let mut fields = v_flex().w_full().gap(px(12.));
        if self.editing.is_some() {
            fields = fields.child(crate::ui::kit::text_field::textarea_field(
                ("ta", (&self.text).entity_id()),
                &self.text,
                crate::ui::kit::text_field::FieldLook::default(),
                window,
                cx,
            ));
        } else if let text = self.text(cx).chars().take(280).collect::<String>()
            && !text.trim().is_empty()
        {
            let border = parts::rgba(255, 255, 255, 0.12);
            fields = fields.child(
                div()
                    .w_full()
                    .when(is_rtl(), |d| d.pr(px(12.)).border_r_2())
                    .when(!is_rtl(), |d| d.pl(px(12.)).border_l_2())
                    .border_color(border)
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(p.fg_secondary)
                    .text_ellipsis()
                    .line_clamp(3)
                    .child(text),
            );
        }
        // two in a row: the times, the words and the day fit the card together
        let mut choices: Vec<gpui::AnyElement> = vec![];
        let half = |el: gpui::AnyElement| {
            div()
                .map(|d| {
                    if super::event_parts::tight() {
                        d.w_full()
                    } else {
                        d.w(px(super::event_parts::HALF))
                    }
                })
                .flex_none()
                .child(el)
                .into_any_element()
        };
        let today = self.now.date_naive();
        for (i, (preset, at)) in self.presets().into_iter().enumerate() {
            let name = match preset {
                Preset::In1h => t("In 1 hour"),
                Preset::Tonight => t("Tonight"),
                Preset::Morning { same_day: true } => t("This morning"),
                Preset::Morning { .. } => t("Tomorrow morning"),
                Preset::In20m => t("In 20 minutes"),
            };
            let shown = if at.date_naive() == today {
                dayjs(at, "LT")
            } else {
                dayjs(at, "ddd LT")
            };
            let w = weak.clone();
            let busy = self.busy;
            choices.push(half(
                choice(
                    &p,
                    ("schedule-preset", i),
                    name.into_owned(),
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(p.fg_muted)
                        .child(shown)
                        .into_any_element(),
                    busy,
                )
                .when(!busy, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = w.update(cx, |v, cx| v.choose(at, window, cx));
                    })
                })
                .into_any_element(),
            ));
        }
        let w = weak.clone();
        let icon_neutral = parts::icon_neutral(&p);
        choices.push(half(
            choice(
                &p,
                "schedule-custom",
                t("Pick a time").into_owned(),
                Icon::new(if self.custom {
                    L::ChevronUp
                } else {
                    L::ChevronDown
                })
                .size(px(16.))
                .text_color(icon_neutral)
                .into_any_element(),
                self.busy,
            )
            .when(!self.busy, |d| {
                d.on_click(move |_, _, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.custom = !v.custom;
                        cx.notify();
                    });
                })
            })
            .into_any_element(),
        ));
        fields = fields.child(super::event_parts::tiles(choices));
        if self.custom {
            fields = fields.child(date_time_card(
                &p,
                DateFieldProps {
                    id: "schedule-custom-at",
                    label: t("Send at").into_owned(),
                    value: Some(self.at),
                    min: Some(Local::now()),
                    disabled: self.busy,
                    // the field says the zone itself
                    helper: None,
                    error: None,
                    pick: self.pick,
                },
                false,
                weak.clone(),
                |v: &mut Self| &mut v.pick,
                Self::set_at,
            ));
        }
        let w = weak.clone();
        fields = fields.child(kit::checkbox(
            "schedule-silent",
            self.silent,
            self.busy,
            t("Send silently").into_owned(),
            cx,
            move |on, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    v.silent = on;
                    cx.notify();
                });
            },
        ));
        let title = if self.editing.is_some() {
            t("Edit scheduled message")
        } else {
            t("Schedule message")
        };
        let error = self.error.clone().or_else(|| self.problem.clone());
        let mut frame = Frame::new("schedule-message")
            .title(title.into_owned())
            .description(t("Choose when it is sent.").into_owned())
            .creation()
            .error(error)
            .disabled(self.busy)
            .child(fields)
            .action(Action::cancel().variant(ActionVariant::Secondary));
        if self.custom {
            let label = if self.editing.is_some() {
                t("Save")
            } else {
                t("Schedule message")
            };
            frame = frame.action(
                Action::new(label.into_owned())
                    .loading(self.busy)
                    .on_click(act(&me, Self::save)),
            );
        }
        frame
    }
}

// --------------------------------------------------- scheduled messages

/// A channel's scheduled messages, soonest first; each can be edited, sent
/// now or cancelled.
pub fn open_scheduled_messages(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<ScheduledMessages> {
    let view = cx.new(|_| ScheduledMessages {
        state: state.clone(),
        channel: channel.to_owned(),
        all: vec![],
        busy: None,
        error: None,
    });
    view.update(cx, |v, cx| v.refresh(window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ScheduledMessages::dev);
    view
}

pub struct ScheduledMessages {
    state: Entity<AppState>,
    channel: String,
    all: Vec<Value>,
    busy: Option<String>,
    error: Option<String>,
}

fn sv<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default()
}

impl ScheduledMessages {
    /// `edit <n>`, `send <n>`, `cancel <n>`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list();
        let Some(m) = arg.parse::<usize>().ok().and_then(|i| list.get(i).cloned()) else {
            return;
        };
        match cmd {
            "edit" => self.edit(m, window, cx),
            "send" => self.send_now(m, window, cx),
            "cancel" => self.cancel(m, window, cx),
            _ => {}
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::call(
            &self.state,
            window,
            cx,
            |api| async move { api.scheduled_messages().await },
            |this: &mut Self, r, _, cx| {
                match r {
                    Ok(v) => {
                        this.all = v
                            .get("scheduled")
                            .and_then(|s| s.as_array())
                            .cloned()
                            .unwrap_or_default();
                        if let Some(d) = v.get("max_days_ahead").and_then(|x| x.as_i64()) {
                            cx.set_global(MaxDays(Some(d)));
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `forChannel`: this channel's, soonest first.
    fn list(&self) -> Vec<Value> {
        let mut list: Vec<Value> = self
            .all
            .iter()
            .filter(|m| sv(m, "channel") == self.channel)
            .cloned()
            .collect();
        list.sort_by_key(|m| m.get("send_at").and_then(|x| x.as_i64()).unwrap_or(0));
        list
    }

    fn edit(&mut self, m: Value, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let on_saved: OnDone = Rc::new(move |window, cx| {
            let _ = me.update(cx, |v, cx| v.refresh(window, cx));
        });
        let content = sv(&m, "content").to_owned();
        let state = self.state.clone();
        let channel = self.channel.clone();
        open_schedule_message(
            window,
            cx,
            &state,
            &channel,
            &content,
            false,
            vec![],
            Some(m),
            Some(on_saved),
        );
    }

    fn send_now(&mut self, m: Value, window: &mut Window, cx: &mut Context<Self>) {
        let id = sv(&m, "_id").to_owned();
        self.busy = Some(id.clone());
        self.error = None;
        cx.notify();
        let channel = self.channel.clone();
        let mut body = json!({ "content": sv(&m, "content") });
        if let Some(r) = m
            .get("replies")
            .filter(|r| r.as_array().is_some_and(|a| !a.is_empty()))
        {
            body["replies"] = r.clone();
        }
        if m.get("silent").and_then(|x| x.as_bool()).unwrap_or(false) {
            body["flags"] = json!(SILENT_FLAG);
        }
        body["nonce"] = json!(crate::ui::menus::prefs::ulid());
        let id2 = id.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                api.send_message_value(&channel, &body).await?;
                api.cancel_scheduled_message(&id2).await
            },
            move |this: &mut Self, r, _, cx| {
                this.busy = None;
                match r {
                    Ok(()) => {
                        this.all.retain(|x| sv(x, "_id") != id);
                        // chat's scheduled mark counts again (lane chatfx)
                        crate::ui::chat::refresh_scheduled(&this.state, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn cancel(&mut self, m: Value, window: &mut Window, cx: &mut Context<Self>) {
        let id = sv(&m, "_id").to_owned();
        self.busy = Some(id.clone());
        self.error = None;
        cx.notify();
        let id2 = id.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.cancel_scheduled_message(&id2).await },
            move |this: &mut Self, r, _, cx| {
                this.busy = None;
                match r {
                    Ok(()) => {
                        this.all.retain(|x| sv(x, "_id") != id);
                        // chat's scheduled mark counts again (lane chatfx)
                        crate::ui::chat::refresh_scheduled(&this.state, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// Why a send was refused, in words.
fn reason(code: Option<&str>) -> String {
    match code {
        Some("MissingPermission" | "NotFound" | "UnknownChannel") => {
            t("You can no longer send messages there.")
        }
        Some(
            "Blocked" | "BlockedByOther" | "DirectMessagesRestricted" | "DirectMessagesPaused",
        ) => t("This person can't receive your messages right now."),
        Some("InSlowmode") => t("Slow mode was on at that moment."),
        _ => t("It could not be sent."),
    }
    .into_owned()
}

impl Render for ScheduledMessages {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let list = self.list();
        let mut col = v_flex().w_full().gap(px(8.));
        if list.is_empty() {
            col = col.child(
                div()
                    .text_size(px(14.))
                    .text_color(p.fg_muted)
                    .child(t("Nothing is scheduled here.").into_owned()),
            );
        }
        let strong = parts::rgba(255, 255, 255, 0.12);
        let raised = p.boxed;
        for (i, m) in list.into_iter().enumerate() {
            let failed = sv(&m, "state") == "Failed";
            let sending = sv(&m, "state") == "Sending";
            let off = self.busy.is_some() || sending;
            let icon_color = if failed { p.danger } else { p.fg_muted };
            let send_at = m.get("send_at").and_then(|x| x.as_i64()).unwrap_or(0);
            let head = parts::hrow()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(p.fg_muted)
                .child(
                    Icon::new(if failed { L::CircleAlert } else { L::Clock })
                        .size(px(16.))
                        .text_color(icon_color),
                )
                .child(calendar(send_at))
                .when(
                    m.get("silent").and_then(|x| x.as_bool()).unwrap_or(false),
                    |d| {
                        d.child(
                            div()
                                .id(("scheduled-silent", i))
                                .tooltip(crate::ui::kit::tooltip::tooltip(
                                    t("Sent silently: no one is notified").into_owned(),
                                ))
                                .child(Icon::new(L::BellOff).size(px(16.)).text_color(icon_color)),
                        )
                    },
                );
            let button = |id: (&'static str, usize),
                          label: String,
                          danger: bool,
                          f: Box<dyn Fn(&mut Window, &mut App)>| {
                div()
                    .id(id)
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(strong)
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(18.))
                    .text_color(if danger { p.danger } else { p.fg_primary })
                    .when(off, |d| d.opacity(0.6))
                    .when(!off, move |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(raised))
                            .on_click(move |_, w, cx| f(w, cx))
                    })
                    .child(label)
            };
            let (a, b, c) = (me.clone(), me.clone(), me.clone());
            let (ma, mb, mc) = (m.clone(), m.clone(), m.clone());
            let actions = parts::hrow()
                .flex_wrap()
                .gap(px(8.))
                .child(button(
                    ("scheduled-edit", i),
                    t("Edit").into_owned(),
                    false,
                    Box::new(move |w, cx| {
                        let _ = a.update(cx, |v, cx| v.edit(ma.clone(), w, cx));
                    }),
                ))
                .child(button(
                    ("scheduled-send", i),
                    t("Send now").into_owned(),
                    false,
                    Box::new(move |w, cx| {
                        let _ = b.update(cx, |v, cx| v.send_now(mb.clone(), w, cx));
                    }),
                ))
                .child(button(
                    ("scheduled-cancel", i),
                    t("Cancel message").into_owned(),
                    true,
                    Box::new(move |w, cx| {
                        let _ = c.update(cx, |v, cx| v.cancel(mc.clone(), w, cx));
                    }),
                ));
            col = col.child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(frame::BOX_RADIUS))
                    .border_1()
                    .border_color(frame::box_border())
                    .bg(frame::box_bg())
                    .child(head)
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(20.))
                            .text_color(p.fg_primary)
                            .text_ellipsis()
                            .line_clamp(4)
                            .child(sv(&m, "content").to_owned()),
                    )
                    .when(failed, |d| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(p.danger)
                                .child(reason(m.get("error").and_then(|x| x.as_str()))),
                        )
                    })
                    .child(actions),
            );
        }
        Frame::new("scheduled-messages")
            .title(t("Scheduled messages").into_owned())
            .error(self.error.clone())
            .child(col)
            .action(Action::close())
    }
}

// ------------------------------------------------------------- dev

/// `modal bulk-delete <channel> [ids…]`, `modal schedule-message <channel>
/// <words…>`, `modal scheduled-messages <channel>`.
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let channel = args.first().cloned().unwrap_or_default();
    match name {
        "bulk-delete" => {
            let ids = (args.len() > 1).then(|| args[1..].to_vec());
            open_bulk_delete(window, cx, state, &channel, ids, None);
        }
        "schedule-message" => {
            let content = args.get(1..).map(|a| a.join(" ")).unwrap_or_default();
            open_schedule_message(
                window,
                cx,
                state,
                &channel,
                &content,
                false,
                vec![],
                None,
                None,
            );
        }
        "scheduled-messages" => {
            open_scheduled_messages(window, cx, state, &channel);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_prefix() {
        assert_eq!(take_silent_prefix("@silent hi"), ("hi".into(), true));
        assert_eq!(take_silent_prefix("@SILENT"), ("".into(), true));
        assert_eq!(take_silent_prefix("@silently"), ("@silently".into(), false));
        assert_eq!(take_silent_prefix("hi"), ("hi".into(), false));
    }

    #[test]
    fn problems() {
        assert_eq!(schedule_problem(1_000, 0, 30), Some(ScheduleProblem::Past));
        assert_eq!(schedule_problem(120_000, 0, 30), None);
        assert_eq!(
            schedule_problem(31 * 86_400_000, 0, 30),
            Some(ScheduleProblem::Far)
        );
    }
}

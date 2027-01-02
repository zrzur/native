//! The inbox box (the web's `navigation/MentionsPanel.tsx` `MentionsHost`,
//! with `SavedPanel.tsx`, `RemindersPanel.tsx` and `InboxEntry.tsx`): in
//! the middle of the window, the mentions of the last 30 days by day and
//! by person, the saved list with its search, and the reminders (due, then
//! upcoming). The three are tabs when saving and reminders are on.
//!
//! `NotificationsPhone.tsx` is the phone's page of the same box (mentions
//! and friend requests in one list); on the computer the box is this one.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Local, TimeZone};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable as _, WindowExt as _,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::avatar::{avatar, user_avatar};
use super::home_kit::{self as kit, hrow, icon, tok};
use super::settings::parts::{self, Variant};
use crate::state::{AppState, Route, StateEvent};

/// Which list the box shows (`InboxView`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Mentions,
    Saved,
    Reminders,
}

impl View {
    pub fn parse(s: &str) -> View {
        match s {
            "saved" => View::Saved,
            "reminders" => View::Reminders,
            _ => View::Mentions,
        }
    }
    fn id(self) -> &'static str {
        match self {
            View::Mentions => "mentions",
            View::Saved => "saved",
            View::Reminders => "reminders",
        }
    }
}

/// Opens the box on `view` (`openInbox`). Without saving and reminders on
/// this server it is the mentions alone. A press anywhere outside closes it,
/// like every other box (without the dim layer nothing heard that press).
pub fn open(window: &mut Window, cx: &mut App, state: &Entity<AppState>, view: View) {
    #[cfg(windows)]
    if crate::ui::activity::full::here(window) {
        let state = state.clone();
        return crate::ui::activity::full::leave_first(window, cx, move |window, cx| {
            open(window, cx, &state, view)
        });
    }
    // the button's own tooltip goes
    crate::ui::kit::tooltip::note_overlay(window);
    let panel = cx.new(|cx| Inbox::new(state.clone(), view, window, cx));
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let dialog = dialog.entrance(motion_entrance);
        // (lane kit, review item 2) the web Dialog surface, in the theme in effect
        crate::ui::modals::frame::shell(dialog.w(px(480.)).p_0().close_button(false), cx)
            .child(panel.clone())
    });
}

/// What a list got from the server, as the web reads it.
#[derive(Default)]
enum Load<T> {
    #[default]
    Loading,
    Failed,
    Ready(T),
}

struct Saved {
    entries: Vec<Value>,
    messages: HashMap<String, Value>,
    more: bool,
}

struct Reminders {
    due: Vec<Value>,
    waiting: Vec<Value>,
    messages: HashMap<String, Value>,
    max_active: i64,
}

const SAVED_PAGE: u32 = 30;

/// The last answer of each list, for the account it belongs to (in memory
/// only): the box opened with a spinner and waited for the server every time.
#[derive(Default)]
struct Last {
    me: String,
    answers: Vec<(View, Value)>,
}

thread_local! {
    static LAST: std::cell::RefCell<Last> = std::cell::RefCell::default();
    static ASKED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

fn last(me: Option<&str>, view: View) -> Option<Value> {
    LAST.with(|l| {
        let l = l.borrow();
        (Some(l.me.as_str()) == me)
            .then(|| l.answers.iter().find(|a| a.0 == view).map(|a| a.1.clone()))
            .flatten()
    })
}

fn remember(me: Option<&str>, view: View, answer: Value) {
    let Some(me) = me else { return };
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        if l.me != me {
            *l = Last {
                me: me.to_owned(),
                answers: vec![],
            };
        }
        l.answers.retain(|a| a.0 != view);
        l.answers.push((view, answer));
    });
}

/// Something was taken off that list by hand: its last answer no longer holds.
fn forget(view: View) {
    LAST.with(|l| l.borrow_mut().answers.retain(|a| a.0 != view));
}

/// The pointer is on the @ button: the first list starts loading before the
/// click (once in 30 seconds at most).
pub fn warm(state: &Entity<AppState>, cx: &mut App) {
    if ASKED
        .get()
        .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
    {
        return;
    }
    let (Some(api), Some(me)) = (state.read(cx).api.clone(), state.read(cx).store.me.clone())
    else {
        return;
    };
    ASKED.set(Some(std::time::Instant::now()));
    cx.spawn(async move |_: &mut gpui::AsyncApp| {
        if let Ok(Ok(v)) = crate::runtime::run(async move { api.home_mentions(50).await }).await {
            remember(Some(&me), View::Mentions, v);
        }
    })
    .detach();
}

fn mention_list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        _ => v
            .get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default(),
    }
}

fn saved_page(v: &Value) -> Saved {
    let entries: Vec<Value> = v
        .get("entries")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    Saved {
        more: entries.len() == SAVED_PAGE as usize,
        messages: by_id(v),
        entries,
    }
}

/// `splitReminders`: due (delivered) newest first, then the waiting ones
/// soonest first
fn reminder_lists(v: &Value) -> Reminders {
    let all: Vec<Value> = v
        .get("reminders")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    let (mut due, mut waiting): (Vec<Value>, Vec<Value>) = all
        .into_iter()
        .partition(|r| r.get("delivered_at").is_some_and(|d| !d.is_null()));
    due.sort_by_key(|r| std::cmp::Reverse(r.get("delivered_at").and_then(time_ms).unwrap_or(0)));
    waiting.sort_by_key(|r| r.get("due_at").and_then(time_ms).unwrap_or(0));
    Reminders {
        due,
        waiting,
        messages: by_id(v),
        max_active: v.get("max_active").and_then(|m| m.as_i64()).unwrap_or(0),
    }
}

pub struct Inbox {
    state: Entity<AppState>,
    view: View,
    more_lists: bool,
    mentions: Load<Vec<Value>>,
    saved: Load<Saved>,
    reminders: Load<Reminders>,
    /// Authors the answers carried along (`users`), for names and avatars
    users: HashMap<String, Value>,
    query: Entity<InputState>,
    /// The search as last sent (after the 250 ms pause)
    sent_query: String,
    search_timer: Option<Task<()>>,
    /// Each load gets a number; an older, slower one never wins
    latest: u64,
    loading_more: bool,
    /// (lane tall) shown as a part of the tall layout: fills it, no cap
    pub(crate) fill: bool,
    _subs: Vec<Subscription>,
}

impl Inbox {
    pub(crate) fn new(
        state: Entity<AppState>,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let more_lists = state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("saved_reminders"));
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search saved messages").into_owned())
        });
        let subs = vec![
            cx.subscribe(&query, |this: &mut Self, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.search_later(cx);
                }
            }),
            cx.subscribe_in(
                &state,
                window,
                |this: &mut Self, _, ev: &StateEvent, window, cx| {
                    if let StateEvent::Dev(d) = ev {
                        match d.name.as_str() {
                            "inbox-tab" => this.switch(View::parse(&d.arg), cx),
                            "inbox-search" => {
                                let q = d.arg.clone();
                                this.query.update(cx, |s, cx| s.set_value(q, window, cx));
                            }
                            "inbox-close" => window.close_dialog(cx),
                            _ => {}
                        }
                    }
                },
            ),
        ];
        let view = if more_lists { view } else { View::Mentions };
        let mut this = Self {
            state,
            view,
            more_lists,
            fill: false,
            mentions: Load::Loading,
            saved: Load::Loading,
            reminders: Load::Loading,
            users: HashMap::new(),
            query,
            sent_query: String::new(),
            search_timer: None,
            latest: 0,
            loading_more: false,
            _subs: subs,
        };
        this.show_last(cx);
        this.load_view(cx);
        this
    }

    /// The lists as they were last time, at once; the fresh ones replace them
    /// when they arrive.
    fn show_last(&mut self, cx: &mut Context<Self>) {
        let me = self.state.read(cx).store.me.clone();
        for view in [View::Mentions, View::Saved, View::Reminders] {
            let Some(v) = last(me.as_deref(), view) else {
                continue;
            };
            self.keep(&v, cx);
            match view {
                View::Mentions => self.mentions = Load::Ready(mention_list(&v)),
                View::Saved => self.saved = Load::Ready(saved_page(&v)),
                View::Reminders => self.reminders = Load::Ready(reminder_lists(&v)),
            }
        }
    }

    fn switch(&mut self, view: View, cx: &mut Context<Self>) {
        if !self.more_lists || self.view == view {
            return;
        }
        self.view = view;
        self.load_view(cx);
        cx.notify();
    }

    fn load_view(&mut self, cx: &mut Context<Self>) {
        match self.view {
            View::Mentions => self.load_mentions(cx),
            View::Saved => self.load_saved(false, cx),
            View::Reminders => self.load_reminders(cx),
        }
    }

    fn keep(&mut self, answer: &Value, cx: &mut Context<Self>) {
        for u in answer
            .get("users")
            .and_then(|u| u.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(id) = kit::js(u, "_id") {
                self.users.insert(id.to_owned(), u.clone());
            }
        }
        self.state.update(cx, |s, _| kit::keep_users(s, answer));
    }

    fn load_mentions(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.home_mentions(50).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.keep(&v, cx);
                        this.mentions = Load::Ready(mention_list(&v));
                        remember(this.state.read(cx).store.me.as_deref(), View::Mentions, v);
                    }
                    Err(e) => {
                        log::warn!("mentions: {e}");
                        if !matches!(this.mentions, Load::Ready(_)) {
                            this.mentions = Load::Failed;
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    fn search_later(&mut self, cx: &mut Context<Self>) {
        let typed = self.query.read(cx).value().trim().to_owned();
        self.search_timer = Some(cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.sent_query != typed {
                        this.sent_query = typed;
                        this.load_saved(false, cx);
                    }
                });
            },
        ));
    }

    fn load_saved(&mut self, append: bool, cx: &mut Context<Self>) {
        self.latest += 1;
        let run = self.latest;
        let before = if append {
            match &self.saved {
                Load::Ready(s) => s
                    .entries
                    .last()
                    .and_then(|e| e.get("saved_at"))
                    .and_then(time_ms),
                _ => None,
            }
        } else {
            None
        };
        let query = (!self.sent_query.is_empty()).then(|| self.sent_query.clone());
        // the whole list as last seen stays up until the fresh one is here; a
        // search starts from the spinner
        let whole = query.is_none();
        if append {
            self.loading_more = true;
        } else {
            self.saved = match last(self.state.read(cx).store.me.as_deref(), View::Saved)
                .filter(|_| whole)
            {
                Some(v) => Load::Ready(saved_page(&v)),
                None => Load::Loading,
            };
        }
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.home_saved(SAVED_PAGE, before, query.as_deref()).await },
            move |this: &mut Self, r, cx| {
                if run != this.latest {
                    return;
                }
                this.loading_more = false;
                match r {
                    Ok(v) => {
                        this.keep(&v, cx);
                        let page = saved_page(&v);
                        match (&mut this.saved, append) {
                            (Load::Ready(s), true) => {
                                s.entries.extend(page.entries);
                                s.messages.extend(page.messages);
                                s.more = page.more;
                            }
                            _ => this.saved = Load::Ready(page),
                        }
                        if whole && !append {
                            remember(this.state.read(cx).store.me.as_deref(), View::Saved, v);
                        }
                    }
                    Err(e) => {
                        log::warn!("saved: {e}");
                        if !append && !matches!(this.saved, Load::Ready(_)) {
                            this.saved = Load::Failed;
                        }
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn load_reminders(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.home_reminders().await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.keep(&v, cx);
                        this.reminders = Load::Ready(reminder_lists(&v));
                        remember(this.state.read(cx).store.me.as_deref(), View::Reminders, v);
                    }
                    Err(e) => {
                        log::warn!("reminders: {e}");
                        if !matches!(this.reminders, Load::Ready(_)) {
                            this.reminders = Load::Failed;
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    fn unsave(&mut self, message: String, cx: &mut Context<Self>) {
        let id = message.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.home_unsave(&id).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(()) => {
                        if let Load::Ready(s) = &mut this.saved {
                            s.entries
                                .retain(|e| kit::js(e, "message") != Some(message.as_str()));
                            forget(View::Saved);
                        }
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }

    fn remove_reminder(&mut self, reminder: String, cx: &mut Context<Self>) {
        let id = reminder.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.home_remove_reminder(&id).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(()) => {
                        if let Load::Ready(list) = &mut this.reminders {
                            forget(View::Reminders);
                            list.due
                                .retain(|e| kit::js(e, "_id") != Some(reminder.as_str()));
                            list.waiting
                                .retain(|e| kit::js(e, "_id") != Some(reminder.as_str()));
                        }
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }
}

/// The messages of an answer by id.
fn by_id(answer: &Value) -> HashMap<String, Value> {
    answer
        .get("messages")
        .and_then(|m| m.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| Some((kit::js(m, "_id")?.to_owned(), m.clone())))
        .collect()
}

/// A time the server sends as ISO 8601 or milliseconds, in milliseconds.
fn time_ms(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.timestamp_millis()),
        _ => None,
    }
}

fn local(ms: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Local::now)
}

/// `Time format="calendar"`: Today, Tomorrow, else the date with the time.
fn calendar_time(ms: i64) -> String {
    let at = local(ms);
    let day = at.date_naive();
    let today = Local::now().date_naive();
    let time = at.format("%H:%M").to_string();
    if day == today {
        zrzur_i18n::t_args("Today, {time}", &[("time", kit::s(time))])
    } else if day == today.succ_opt().unwrap_or(today) {
        zrzur_i18n::t_args("Tomorrow, {time}", &[("time", kit::s(time))])
    } else {
        super::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::ShortDateTime)
    }
}

impl Render for Inbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Inbox, window);
        let p = super::colors(cx);
        let room = f32::from(window.viewport_size().height) - 80.;
        let view = cx.entity();
        let tabs: Option<AnyElement> = self.more_lists.then(|| {
            let v = view.clone();
            parts::text_tabs(
                &p,
                &[
                    ("mentions", t("Mentions").into_owned()),
                    ("saved", t("Saved list").into_owned()),
                    ("reminders", t("Reminders").into_owned()),
                ],
                self.view.id(),
                move |id, _, cx| v.update(cx, |this, cx| this.switch(View::parse(id), cx)),
            )
            .into_any_element()
        });
        let title = |text: String| {
            kit::start(
                div()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(text),
            )
        };
        let line = |text: String| {
            kit::start(
                div()
                    .mt(px(4.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(tok::fg_muted())
                    .child(text),
            )
        };

        let mut head = v_flex().px(px(4.)).pb(px(12.));
        head = match tabs {
            // little room beside it for a press outside: a close button too
            Some(tabs) if super::screens::phone() && !self.fill => head.child(
                kit::hrow()
                    .w_full()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(tabs))
                    .child(
                        parts::toolbar_button(&p, "inbox-close", gpui_kit_assets::IconName::X, 20.)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            ),
            Some(tabs) => head.child(tabs),
            None => head.child(title(match self.view {
                View::Mentions => t("Mentions").into_owned(),
                View::Saved => t("Saved messages").into_owned(),
                View::Reminders => t("Reminders").into_owned(),
            })),
        };
        let list: AnyElement = match self.view {
            View::Mentions => self.render_mentions(cx),
            View::Saved => {
                head = head
                    .child(line(t("Only you see this list.").into_owned()))
                    .child(
                        div().mt(px(12.)).child(
                            kit::search_box("inbox-saved-search").w_full().child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.query)
                                        .appearance(false)
                                        .small()
                                        .cleanable(true),
                                ),
                            ),
                        ),
                    );
                self.render_saved(cx)
            }
            View::Reminders => {
                head = match &self.reminders {
                    Load::Ready(r) => {
                        let full = r.max_active > 0 && r.waiting.len() as i64 >= r.max_active;
                        head.child(kit::start(
                            div()
                                .mt(px(4.))
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(if full {
                                    tok::warning()
                                } else {
                                    tok::fg_muted()
                                })
                                .child(crate::ui::dir_text::says_line(super::tf(
                                    "{0} of {1} waiting.",
                                    &[kit::n(r.waiting.len() as i64), kit::n(r.max_active)],
                                ))),
                        ))
                    }
                    _ => head.child(line(
                        t("Messages you asked to be reminded of.").into_owned(),
                    )),
                };
                self.render_reminders(cx)
            }
        };
        v_flex()
            .w_full()
            .when(self.more_lists && !self.fill, |d| d.h(px(room.min(560.))))
            .when(!self.fill, |d| d.max_h(px(room.min(560.))))
            .when(self.fill, |d| d.size_full().min_h_0())
            .pt(px(16.))
            .px(px(12.))
            .pb(px(12.))
            .text_color(tok::fg_primary())
            .child(head)
            .child(
                div()
                    .id("inbox-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
    }
}

/// `Center`: a quiet line with its icon in the middle of the list.
fn center(icon_name: &'static str, text: String) -> AnyElement {
    v_flex()
        .items_center()
        .gap(px(8.))
        .py(px(36.))
        .px(px(16.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tok::fg_muted())
        .child(icon(icon_name, 22., tok::fg_muted()))
        // (lane sweep) the full stop (and "30") of an Arabic sentence in order
        .child(div().text_center().child(crate::ui::dir_text::says(text)))
        .into_any_element()
}

fn spinner() -> AnyElement {
    v_flex()
        .items_center()
        .py(px(36.))
        .child(kit::progress())
        .into_any_element()
}

impl Inbox {
    fn render_mentions(&self, cx: &mut Context<Self>) -> AnyElement {
        let list = match &self.mentions {
            Load::Loading => return spinner(),
            Load::Failed => {
                return center(
                    "warning-circle",
                    t("Mentions couldn't load. Try again soon.").into_owned(),
                );
            }
            Load::Ready(list) if list.is_empty() => {
                return center("at", t("No mentions in the last 30 days.").into_owned());
            }
            Load::Ready(list) => list,
        };
        // a day, then one box per person and place (`days`)
        let mut days: Vec<(String, Vec<Vec<&Value>>)> = vec![];
        for m in list {
            let id = kit::js(m, "_id").unwrap_or_default();
            let label = day_of(super::time::ulid_ms(id));
            if days.last().map(|d| &d.0) != Some(&label) {
                days.push((label, vec![]));
            }
            let Some(day) = days.last_mut() else { continue };
            let same = day.1.last().and_then(|b| b.last()).is_some_and(|before| {
                kit::js(before, "author") == kit::js(m, "author")
                    && kit::js(before, "channel") == kit::js(m, "channel")
            });
            if same {
                if let Some(b) = day.1.last_mut() {
                    b.push(m);
                }
            } else {
                day.1.push(vec![m]);
            }
        }
        let mut out = v_flex().gap(px(6.));
        for (label, bundles) in days {
            out = out.child(kit::start(
                div()
                    .pt(px(6.))
                    .px(px(12.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_muted())
                    .child(label),
            ));
            for bundle in bundles {
                // inside a box the words read as in the chat, oldest first
                let mut b = v_flex().rounded(px(12.)).bg(tok::box_bg());
                for (i, m) in bundle.iter().rev().enumerate() {
                    let note = super::time::short_time(kit::js(m, "_id").unwrap_or_default());
                    b = b.child(self.message_row(
                        m,
                        i > 0,
                        Some(note),
                        Some(self.mention_kind(m, cx)),
                        None,
                        cx,
                    ));
                }
                out = out.child(b);
            }
        }
        out.into_any_element()
    }

    /// How a mention reached you, when it was not by your name.
    fn mention_kind(&self, m: &Value, cx: &App) -> Option<String> {
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        let by_name = m
            .get("mentions")
            .and_then(|l| l.as_array())
            .is_some_and(|l| l.iter().any(|x| x.as_str() == Some(&me)));
        if by_name {
            return None;
        }
        let flag = |k: &str| m.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        if flag("mentions_everyone") {
            return Some("@everyone".into());
        }
        if flag("mentions_online") {
            return Some("@here".into());
        }
        let s = self.state.read(cx);
        let channel = s
            .store
            .channels
            .get(kit::js(m, "channel").unwrap_or_default())?;
        let v0::Channel::TextChannel { server, .. } = channel else {
            return None;
        };
        let sv = s.store.servers.get(server)?;
        let mine = s
            .store
            .members
            .get(&(server.clone(), me.clone()))
            .map(|m| m.roles.clone())
            .unwrap_or_default();
        m.get("role_mentions")
            .and_then(|l| l.as_array())?
            .iter()
            .filter_map(|r| r.as_str())
            .find(|r| mine.iter().any(|x| x == r))
            .and_then(|r| sv.roles.get(r).map(|role| format!("@{}", role.name)))
    }

    /// `MessageRow` / `InboxEntry`: who wrote it, where, a note at the end
    /// of the name line and the words; `more`: the same person and place
    /// as the row above (words only, the note where the avatar is).
    fn message_row(
        &self,
        m: &Value,
        more: bool,
        note: Option<String>,
        how: Option<Option<String>>,
        actions: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let id = kit::js(m, "_id").unwrap_or_default().to_owned();
        let channel = kit::js(m, "channel").unwrap_or_default().to_owned();
        let author = kit::js(m, "author").unwrap_or_default().to_owned();
        let server = match s.store.channels.get(&channel) {
            Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
            _ => None,
        };
        let name = m
            .get("masquerade")
            .and_then(|q| kit::js(q, "name"))
            .or_else(|| m.get("webhook").and_then(|w| kit::js(w, "name")))
            .filter(|n| !n.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if m.get("webhook").is_some_and(|w| w.is_object()) {
                    // a webhook is no person: never asked for as one
                    t("Webhook").into_owned()
                } else if s.store.users.contains_key(&author) {
                    crate::ui::people::name_in(&s.store, &author, server.as_deref())
                } else {
                    self.users
                        .get(&author)
                        .and_then(|u| kit::js(u, "display_name").or_else(|| kit::js(u, "username")))
                        .unwrap_or_default()
                        .to_owned()
                }
            });
        // `Message.avatarURL`: masquerade (through the proxy), webhook, person
        let masquerade_pic = m
            .get("masquerade")
            .and_then(|q| kit::js(q, "avatar"))
            .and_then(|a| crate::ui::avatar::proxy_file(s, a));
        let webhook_pic = m.get("webhook").filter(|w| w.is_object()).map(|w| {
            let files = s.config.as_ref().and_then(|c| c.files_url());
            crate::ui::avatar::webhook_avatar_url(files.as_deref(), &author, kit::js(w, "avatar"))
        });
        let picture = masquerade_pic.or(webhook_pic).or_else(|| {
            user_avatar(s, &author, server.as_deref()).or_else(|| {
                let file = self.users.get(&author)?.get("avatar")?;
                kit::file_url_of(s, file, "avatars")
            })
        });
        let place = place_of(s, &channel);
        let preview = preview_of(s, m);
        let files: Vec<String> = m
            .get("attachments")
            .and_then(|a| a.as_array())
            .into_iter()
            .flatten()
            .map(|f| {
                kit::js(f, "filename")
                    .map(str::to_owned)
                    .unwrap_or_else(|| t("File").into_owned())
            })
            .collect();
        let how = how.flatten();
        let p = super::colors(cx);
        let rtl = super::is_rtl();
        let group: SharedString = format!("inbox-row-{id}").into();

        let kind_pill = |text: String| {
            div()
                .flex_none()
                .px(px(6.))
                .rounded(px(999.))
                .bg(tok::bg_input())
                .text_size(px(11.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .child(text)
        };
        // a masquerade or a webhook wears nobody's look
        let other = ["masquerade", "webhook"]
            .iter()
            .any(|k| m.get(*k).is_some_and(|v| !v.is_null()));
        let look = if other {
            Default::default()
        } else {
            crate::ui::profile::name_style::member_look(s, server.as_deref(), &author)
        };
        let mut body = v_flex().flex_1().min_w_0().gap(px(2.));
        if !more {
            body = body
                .child(
                    hrow()
                        .gap(px(8.))
                        .items_baseline()
                        .min_w_0()
                        .child(
                            if look.is_plain() {
                                kit::auto_name(&name)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                            } else {
                                hrow().flex_1().min_w_0().overflow_hidden().map(crate::ui::profile::name_style::room).child(
                                    crate::ui::profile::name_style::styled_name(
                                        name.clone(),
                                        look,
                                        15.,
                                        20.,
                                        FontWeight::SEMIBOLD,
                                        tok::fg_primary(),
                                    ),
                                )
                            },
                        )
                        .when_some(note.clone(), |d, n| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child(n),
                            )
                        }),
                )
                .child(
                    hrow()
                        .gap(px(6.))
                        .items_center()
                        .min_w_0()
                        .child(kit::start(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(tok::fg_muted())
                                .child(crate::ui::dir_text::says_line(
                                    place
                                        .iter()
                                        .map(|n| format!("\u{2068}{n}\u{2069}"))
                                        .collect::<Vec<_>>()
                                        .join(" · "),
                                )),
                        ))
                        .when_some(how.clone(), |d, k| d.child(kind_pill(k))),
                );
        }
        if let Some(content) = kit::js(m, "content").filter(|c| !c.trim().is_empty()) {
            // `MessagePreview`: the words as they read in the chat (mentions,
            // emoji, formatting drawn), two lines at most
            let doc = zrzur_markdown::parse(content);
            let ctx = super::markdown::Ctx {
                store: &s.store,
                server: server.as_deref(),
                p: &p,
                key: &id,
            };
            body = body.child(
                div()
                    .max_h(px(40.))
                    .overflow_hidden()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(super::markdown::render(&ctx, &doc)),
            );
        } else if !preview.is_empty() {
            body = body.child(
                kit::auto_dir(&preview)
                    .text_ellipsis()
                    .line_clamp(2)
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary()),
            );
        }
        if more && let Some(k) = how {
            body = body.child(hrow().child(kind_pill(k)));
        }
        if !files.is_empty() {
            let rest = files.len() - 1;
            body = body.child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .text_size(px(13.))
                    .text_color(tok::fg_muted())
                    .child(icon("paperclip", 16., tok::icon_neutral())) // (lane icons) InboxEntry.tsx Files: 16, --z-icon-neutral
                    .child(kit::auto_dir(&files[0]).min_w_0().truncate())
                    .when(rest > 0, |d| d.child(format!("+{rest}"))),
            );
        }

        let st = self.state.clone();
        // (lane routes) the web's "jump": the message itself, with the highlight (ui/jump.rs)
        let jump = (channel.clone(), id.clone());
        let target = match server {
            Some(server) => Route::Channel { server, channel },
            None => Route::Conversation(channel),
        };
        hrow()
            .id(SharedString::from(format!("inbox-{id}")))
            .group(group.clone())
            .gap(px(12.))
            .items_start()
            .when(!more, |d| d.py(px(10.)).px(px(12.)))
            .when(more, |d| d.py(px(4.)).px(px(8.)))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .on_click(move |_, window, cx| {
                let _ = &target;
                crate::ui::jump::jump_to(&st, &jump.0, &jump.1, cx);
                window.close_all_dialogs(cx);
            })
            .child(if more {
                div()
                    .flex_none()
                    .w(px(if rtl { 36. } else { 40. }))
                    .pt(px(3.))
                    .text_size(px(11.))
                    .text_color(tok::fg_muted())
                    .opacity(0.)
                    .group_hover(group, |d| d.opacity(1.))
                    .text_center()
                    .children(note)
                    .into_any_element()
            } else {
                let face = avatar(picture, 36., &p, None).into_any_element();
                // somebody else's picture: no decoration of the author's
                if other {
                    face
                } else {
                    let id = kit::js(m, "_id").unwrap_or_default();
                    crate::ui::profile::worn::around(
                        s,
                        &author,
                        36.,
                        &format!("inbox:{id}"),
                        face,
                        cx,
                    )
                }
            })
            .child(body)
            .children(actions)
            .into_any_element()
    }

    fn render_saved(&self, cx: &mut Context<Self>) -> AnyElement {
        let saved = match &self.saved {
            Load::Loading => return spinner(),
            Load::Failed => {
                return center(
                    "warning-circle",
                    t("Saved messages couldn't load. Try again soon.").into_owned(),
                );
            }
            Load::Ready(s) if s.entries.is_empty() && !self.sent_query.is_empty() => {
                return center(
                    "magnifying-glass",
                    t("No saved message matches your search.").into_owned(),
                );
            }
            Load::Ready(s) if s.entries.is_empty() => {
                return center(
                    "bookmark-simple",
                    t("Nothing saved yet. Choose \"Save message\" in a message's menu to keep it here.").into_owned(),
                );
            }
            Load::Ready(s) => s,
        };
        let p = super::colors(cx);
        let mut out = v_flex().gap(px(6.));
        let entries: Vec<Value> = saved.entries.clone();
        for entry in &entries {
            let mid = kit::js(entry, "message").unwrap_or_default().to_owned();
            let message = saved
                .messages
                .get(&mid)
                .filter(|_| entry.get("available").and_then(|a| a.as_bool()) != Some(false))
                .cloned();
            let note = entry
                .get("saved_at")
                .and_then(time_ms)
                .map(|ms| super::time::relative(ms / 1000));
            let view = cx.entity();
            let remove = entry_action(
                format!("saved-remove-{mid}"),
                "x",
                t("Remove from saved").into_owned(),
            )
            .on_click({
                let mid = mid.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| this.unsave(mid.clone(), cx))
                }
            });
            let mut actions = hrow().gap(px(4.));
            if let Some(m) = &message {
                actions =
                    actions.child(self.remind_action(m, "clock", t("Remind me").into_owned()));
            }
            out = out.child(self.entry(
                message.as_ref(),
                note,
                actions.child(remove).into_any_element(),
                cx,
            ));
        }
        if saved.more {
            let view = cx.entity();
            out = out.child(
                hrow().justify_center().py(px(4.)).child(
                    parts::button(
                        &p,
                        "saved-more",
                        t("Show more").into_owned(),
                        Variant::Tonal,
                    )
                    .when(self.loading_more, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            if !this.loading_more {
                                this.load_saved(true, cx)
                            }
                        })
                    }),
                ),
            );
        }
        out.into_any_element()
    }

    fn render_reminders(&self, cx: &mut Context<Self>) -> AnyElement {
        let r = match &self.reminders {
            Load::Failed => {
                return center(
                    "warning-circle",
                    t("Reminders couldn't load. Try again soon.").into_owned(),
                );
            }
            Load::Loading => return spinner(),
            Load::Ready(r) if r.due.is_empty() && r.waiting.is_empty() => {
                return center(
                    "clock",
                    t("No reminders. Choose \"Remind me\" in a message's menu and it comes back to you at the time you pick.").into_owned(),
                );
            }
            Load::Ready(r) => r,
        };
        let section = |text: String| {
            kit::start(
                div()
                    .pt(px(6.))
                    .px(px(12.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_muted())
                    .child(text),
            )
        };
        let mut out = v_flex().gap(px(6.));
        let (due, waiting) = (r.due.clone(), r.waiting.clone());
        let messages = &r.messages;
        let message_of = |rem: &Value| {
            let id = kit::js(rem, "message").unwrap_or_default();
            messages
                .get(id)
                .filter(|_| rem.get("available").and_then(|a| a.as_bool()) != Some(false))
                .cloned()
        };
        if !due.is_empty() {
            out = out.child(section(t("Due").into_owned()));
            for rem in &due {
                let rid = kit::js(rem, "_id").unwrap_or_default().to_owned();
                let view = cx.entity();
                let note = rem
                    .get("delivered_at")
                    .and_then(time_ms)
                    .map(|ms| super::time::relative(ms / 1000));
                let clear = entry_action(
                    format!("reminder-clear-{rid}"),
                    "check",
                    t("Done, clear it").into_owned(),
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| this.remove_reminder(rid.clone(), cx))
                });
                out = out.child(self.entry(
                    message_of(rem).as_ref(),
                    note,
                    clear.into_any_element(),
                    cx,
                ));
            }
        }
        if !waiting.is_empty() {
            out = out.child(section(t("Upcoming").into_owned()));
            for rem in &waiting {
                let rid = kit::js(rem, "_id").unwrap_or_default().to_owned();
                let view = cx.entity();
                let note = rem.get("due_at").and_then(time_ms).map(calendar_time);
                let cancel = entry_action(
                    format!("reminder-cancel-{rid}"),
                    "x",
                    t("Cancel reminder").into_owned(),
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| this.remove_reminder(rid.clone(), cx))
                });
                let message = message_of(rem);
                let mut actions = hrow().gap(px(4.));
                if let Some(m) = &message {
                    actions = actions.child(self.remind_action(
                        m,
                        "pencil-simple",
                        t("Change the time").into_owned(),
                    ));
                }
                out = out.child(self.entry(
                    message.as_ref(),
                    note,
                    actions.child(cancel).into_any_element(),
                    cx,
                ));
            }
        }
        out.into_any_element()
    }

    /// `InboxEntry`: a message on its own box with its actions, or the
    /// quiet line of one that is gone.
    fn entry(
        &self,
        message: Option<&Value>,
        note: Option<String>,
        actions: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match message {
            Some(m) => div()
                .rounded(px(12.))
                .bg(tok::box_bg())
                .child(
                    self.message_row(
                        m,
                        false,
                        note,
                        None,
                        Some(
                            hrow()
                                .flex_none()
                                .gap(px(4.))
                                .child(actions)
                                .into_any_element(),
                        ),
                        cx,
                    ),
                )
                .into_any_element(),
            None => hrow()
                .gap(px(12.))
                .items_center()
                .py(px(10.))
                .px(px(12.))
                .rounded(px(12.))
                .bg(tok::box_bg())
                .text_size(px(14.))
                .text_color(tok::fg_muted())
                .child(icon("eye-slash", 20., tok::fg_muted()))
                .child(kit::start(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t("This message is no longer available.").into_owned()),
                ))
                .child(actions)
                .into_any_element(),
        }
    }
}

impl Inbox {
    /// "Remind me" / "Change the time": the `remind_message` dialog
    /// (dialog lane, through the menus' hooks). The list loads again after.
    fn remind_action(
        &self,
        m: &Value,
        name: &'static str,
        label: String,
    ) -> gpui::Stateful<gpui::Div> {
        let channel = kit::js(m, "channel").unwrap_or_default().to_owned();
        let message = kit::js(m, "_id").unwrap_or_default().to_owned();
        let st = self.state.clone();
        entry_action(format!("remind-{name}-{message}"), name, label).on_click(
            move |_, window, cx| {
                cx.stop_propagation();
                crate::ui::menus::hooks::open(
                    crate::ui::menus::hooks::Dialog::RemindMessage {
                        channel: channel.clone(),
                        message: message.clone(),
                    },
                    window,
                    cx,
                    &st,
                );
            },
        )
    }
}

/// `EntryAction`: a small quiet icon button with its label as a tooltip.
fn entry_action(id: String, name: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
    let group: SharedString = format!("ea-{id}").into();
    div()
        .id(SharedString::from(id))
        .group(group.clone())
        .flex_none()
        .size(px(28.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(tok::slate1()))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .child(
            div()
                .relative()
                .size(px(20.))
                .child(icon(name, 20., tok::icon_neutral()))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .opacity(0.)
                        .group_hover(group, |d| d.opacity(1.))
                        .child(icon(name, 20., tok::icon_hover())),
                ),
        )
}

/// The day a mention is under: Today, Yesterday, or its date.
fn day_of(ms: i64) -> String {
    let day = local(ms).date_naive();
    let today = Local::now().date_naive();
    if day == today {
        t("Today").into_owned()
    } else if Some(day) == today.pred_opt() {
        t("Yesterday").into_owned()
    } else {
        super::time::day_label(&ulid_of(ms))
    }
}

/// A ULID-shaped id for a time (only its time part counts).
fn ulid_of(ms: i64) -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut out = [b'0'; 10];
    let mut v = ms.max(0);
    for slot in out.iter_mut().rev() {
        *slot = ALPHABET[(v % 32) as usize];
        v /= 32;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Server and channel apart (`usePlace`).
fn place_of(s: &AppState, channel: &str) -> Vec<String> {
    match s.store.channels.get(channel) {
        None => vec![],
        Some(v0::Channel::DirectMessage { .. }) => vec![t("Direct message").into_owned()],
        Some(v0::Channel::SavedMessages { .. }) => vec![t("Saved notes").into_owned()],
        Some(v0::Channel::Group { name, .. }) => vec![format!("#{name}")],
        Some(v0::Channel::TextChannel { name, server, .. }) => match s.store.servers.get(server) {
            Some(sv) => vec![sv.name.clone(), format!("#{name}")],
            None => vec![format!("#{name}")],
        },
    }
}

/// The words of a message as plain text: mentions as names, no markup
/// (the row opens the message; nothing in it is a link).
fn preview_of(s: &AppState, m: &Value) -> String {
    let Some(content) = kit::js(m, "content") else {
        return String::new();
    };
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let close = after.find('>');
        match (after.as_bytes().get(1), close) {
            (Some(b'@'), Some(j)) => {
                let id = &after[2..j];
                out.push('@');
                out.push_str(&crate::ui::people::name_in(&s.store, id, None));
                rest = &after[j + 1..];
            }
            (Some(b'#'), Some(j)) => {
                let id = &after[2..j];
                let name = match s.store.channels.get(id) {
                    Some(
                        v0::Channel::TextChannel { name, .. } | v0::Channel::Group { name, .. },
                    ) => name.clone(),
                    _ => id.to_owned(),
                };
                out.push('#');
                out.push_str(&name);
                rest = &after[j + 1..];
            }
            _ => {
                out.push('<');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    // the marks of formatting go; the words stay
    out.replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
        .replace('\n', " ")
}

/// Development commands: `inbox mentions|saved|reminders` opens the box.
pub fn dev(
    cmd: &str,
    arg: &str,
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    if cmd == "inbox" {
        open(window, cx, state, View::parse(arg));
        return true;
    }
    false
}

//! (lane pages) `tournaments/TournamentDetail.tsx`: one tournament's page.
//! The hero (game art, name, your entry button, four numbers, details and
//! the rules), the champion, the entry panel, then tabs: road to the final,
//! bracket, matches, participants, manage and log; `/matches/<m>` opens one
//! match. Data as `useTournamentData` (`live.ts`): the view, every
//! participant, the matches and the standings; read again every 20 s
//! while it is not over (the web hears the gateway instead).

use std::collections::{HashMap, HashSet};

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, TournamentCall as Tc, TournamentRef, View, at, n, s};
use super::{labels, parts};
use crate::state::{AppState, Route};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Road,
    Bracket,
    Matches,
    Participants,
    Manage,
    Log,
    Standings,
}

impl Tab {
    pub fn parse(v: &str) -> Option<Tab> {
        Some(match v {
            "road" => Tab::Road,
            "bracket" => Tab::Bracket,
            "matches" => Tab::Matches,
            "participants" => Tab::Participants,
            "manage" => Tab::Manage,
            "log" => Tab::Log,
            "standings" => Tab::Standings,
            _ => return None,
        })
    }
}

/// `Filter` of the match list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatchFilter {
    All,
    Live,
    Open,
    Done,
    Mine,
}

pub struct Detail {
    pub(super) state: Entity<AppState>,
    pub(super) server: String,
    pub(super) tid: String,
    pub(super) match_id: Option<String>,
    pub(super) tab: Tab,
    tab_chosen: bool,
    pub(super) view: View,
    pub(super) tournament: Option<Value>,
    pub(super) participants: Option<Vec<Value>>,
    pub(super) matches: Option<Vec<Value>>,
    pub(super) standings: Vec<Value>,
    pub(super) error: Option<Fail>,
    pub(super) deleted: bool,
    #[allow(dead_code)]
    details_open: bool,
    rules_open: bool,
    pub(super) now: i64,
    /// the entry button's run
    pub(super) pending: bool,
    pub(super) entry_error: Option<Fail>,
    /// an armed confirm button (its key), disarmed after 5 s
    pub(super) armed: Option<String>,
    copied: Option<bool>,
    calendar: Option<Value>,
    calendar_error: Option<Fail>,
    /// (lane events) "Add to calendar" pressed before the calendar was read:
    /// done as soon as it is
    calendar_want: bool,
    /// (lane events) the .ics file on its way
    calendar_busy: bool,
    /// (lane events) the hero's own width (`@container`): four stats in a row
    /// above 900, else two by two
    hero_w: std::rc::Rc<std::cell::Cell<f32>>,
    pub(super) match_filter: MatchFilter,
    asked_users: HashSet<String>,
    cancel_entry: Option<Value>,
    cancel_asked: bool,
    pub(super) perks: Value,
    /// state of the match view, the organiser tools and the log
    pub(super) mv: super::match_view::MatchState,
    /// (lane tourney) the bracket's own width (`stacks`)
    pub(super) bracket_w: std::rc::Rc<std::cell::Cell<f32>>,
    /// (lane tourney) the gateway's entry/tournament news taken so far
    pub(super) live_seen: Option<u64>,
    pub(super) org: super::organiser::OrgState,
    pub(super) mvp: Option<Value>,
    pub(super) form: super::entry::EntryForm,
    pub(super) form_hint: bool,
    /// (lane pagesx) `PublicTournament`: a read-only copy (no loading, no
    /// match pages to open)
    pub(super) read_only: bool,
    /// (lane pagesx) `MatchExtras`: the veto and the league time
    pub(super) extras: super::match_extras::Extras,
}

impl Detail {
    /// This tournament, for [`Tc`].
    pub(super) fn tr(&self) -> TournamentRef {
        data::tref(&self.server, &self.tid)
    }

    /// (lane pagesx) The public page's bracket: the data given, nothing loaded.
    pub(super) fn offline(
        state: Entity<AppState>,
        server: String,
        tid: String,
        tournament: Value,
        participants: Vec<Value>,
        matches: Vec<Value>,
        standings: Vec<Value>,
    ) -> Self {
        let mut this = Self::blank(state, server, tid);
        this.tournament = Some(tournament);
        this.participants = Some(participants);
        this.matches = Some(matches);
        this.standings = standings;
        this.read_only = true;
        this
    }

    fn blank(state: Entity<AppState>, server: String, tid: String) -> Self {
        Self {
            state,
            server,
            tid,
            match_id: None,
            tab: Tab::Bracket,
            tab_chosen: false,
            view: View::default(),
            tournament: None,
            participants: None,
            matches: None,
            standings: vec![],
            error: None,
            deleted: false,
            details_open: false,
            rules_open: false,
            now: data::now_ms(),
            pending: false,
            entry_error: None,
            armed: None,
            copied: None,
            calendar: None,
            calendar_error: None,
            calendar_want: false,
            calendar_busy: false,
            hero_w: Default::default(),
            match_filter: MatchFilter::All,
            asked_users: HashSet::new(),
            cancel_entry: None,
            cancel_asked: false,
            perks: Value::Null,
            mv: Default::default(),
            bracket_w: Default::default(),
            live_seen: None,
            org: Default::default(),
            mvp: None,
            form: Default::default(),
            form_hint: false,
            read_only: false,
            extras: Default::default(),
        }
    }

    pub fn new(
        state: Entity<AppState>,
        server: String,
        tid: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::blank(state, server, tid);
        this.reload(cx);
        this.load_calendar(cx);
        let server = this.server.clone();
        data::fetch(
            &this.state,
            cx,
            move |api| async move { api.server_perks::<Value>(&server).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.perks = v;
                    cx.notify();
                }
            },
        );
        // the clock, and fresh data while it is not over
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let mut ticks = 0u32;
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    ticks += 1;
                    let alive = this.update(cx, |v, cx| {
                        v.now = data::now_ms();
                        // (lane pagesx) match changes from the gateway, at once
                        v.apply_news();
                        // (lane tourney) entries and the tournament itself, at once too
                        v.apply_live(cx);
                        let going = v
                            .tournament
                            .as_ref()
                            .is_some_and(|t| !matches!(data::status(t), "Finished" | "Cancelled"));
                        if ticks % 20 == 0 && going && !v.pending {
                            v.load_tournament(cx);
                            v.load_matches(cx);
                        }
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            },
        )
        .detach();
        this
    }

    /// The tab and match of the address.
    pub fn set_place(
        &mut self,
        match_id: Option<String>,
        tab: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.match_id != match_id {
            self.match_id = match_id;
            self.mv = Default::default();
            cx.notify();
        }
        if let Some(t) = tab.as_deref().and_then(Tab::parse)
            && (!self.tab_chosen || self.tab != t)
        {
            self.tab = t;
            self.tab_chosen = true;
            cx.notify();
        }
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.tab_chosen = true;
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.load_tournament(cx);
        self.load_matches(cx);
    }

    pub(super) fn load_tournament(&mut self, cx: &mut Context<Self>) {
        let first = self.tournament.is_none();
        data::call(
            &self.state,
            cx,
            Tc::Get(self.tr()),
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        let view = data::view_of(v);
                        let status = data::status(&view.tournament).to_owned();
                        this.tournament = Some(view.tournament.clone());
                        this.view = view;
                        // a tournament not under way yet opens on its participants
                        if first
                            && !this.tab_chosen
                            && matches!(status.as_str(), "Draft" | "Registration" | "CheckIn")
                        {
                            this.tab = if this.organiser(cx) && status == "Draft" {
                                Tab::Manage
                            } else {
                                Tab::Participants
                            };
                        }
                        if this
                            .tournament
                            .as_ref()
                            .is_some_and(|t| data::b(t, "archived"))
                            && !matches!(this.tab, Tab::Standings | Tab::Manage)
                        {
                            this.tab = Tab::Standings;
                        }
                        this.load_participants(cx);
                        if status == "Finished" && this.mvp.is_none() {
                            this.load_mvp(cx);
                        }
                    }
                    Err(e) => {
                        if e.kind.as_deref() == Some("NotFound") && this.tournament.is_some() {
                            this.deleted = true;
                        }
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(super) fn load_participants(&mut self, cx: &mut Context<Self>) {
        let referee = self.view.referee == Some(true) || self.view.organiser == Some(true);
        let statuses = data::participant_statuses(referee);
        let server = self.server.clone();
        let tid = self.tid.clone();
        let collected: std::rc::Rc<std::cell::RefCell<(usize, Vec<Value>)>> = Default::default();
        let total = statuses.len();
        for status in statuses {
            let server = server.clone();
            let tid = tid.clone();
            let collected = collected.clone();
            data::all_pages(
                &self.state,
                cx,
                move |after| Tc::Participants {
                    t: data::tref(&server, &tid),
                    status: status.map(str::to_owned),
                    after: after.map(str::to_owned),
                    limit: data::PARTICIPANT_PAGE,
                },
                "participants",
                data::PARTICIPANT_PAGE,
                move |this: &mut Self, r, cx| {
                    let mut c = collected.borrow_mut();
                    c.0 += 1;
                    if let Ok(list) = r {
                        c.1.extend(list);
                    }
                    if c.0 == total {
                        this.participants = Some(std::mem::take(&mut c.1));
                        cx.notify();
                    }
                },
            );
        }
    }

    pub(super) fn load_matches(&mut self, cx: &mut Context<Self>) {
        data::call(
            &self.state,
            cx,
            Tc::Matches(self.tr()),
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.matches = Some(data::list_of(&v, "matches"));
                        this.standings = v
                            .get("standings")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                    }
                    Err(_) => {
                        if this.matches.is_none() {
                            this.matches = Some(vec![]);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    fn load_mvp(&mut self, cx: &mut Context<Self>) {
        data::call(
            &self.state,
            cx,
            Tc::Mvp(self.tr()),
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.mvp = Some(v);
                    cx.notify();
                }
            },
        );
    }

    // ------------------------------------------------------------ who

    pub(super) fn me(&self, cx: &gpui::App) -> Option<String> {
        self.state.read(cx).store.me.clone()
    }

    pub(super) fn organiser(&self, cx: &gpui::App) -> bool {
        self.view
            .organiser
            .unwrap_or_else(|| super::list::can_manage(self.state.read(cx), &self.server))
    }

    pub(super) fn referee(&self, cx: &gpui::App) -> bool {
        self.view.referee.unwrap_or_else(|| {
            self.organiser(cx)
                || self.me(cx).is_some_and(|me| {
                    self.tournament
                        .as_ref()
                        .is_some_and(|t| data::strs(t, "referees").contains(&me))
                })
        })
    }

    pub(super) fn parts_list(&self) -> &[Value] {
        self.participants.as_deref().unwrap_or(&[])
    }

    pub(super) fn match_list(&self) -> &[Value] {
        self.matches.as_deref().unwrap_or(&[])
    }

    pub(super) fn entry(&self, cx: &gpui::App) -> Option<Value> {
        data::own_entry(
            self.parts_list(),
            self.view.entry.as_ref(),
            self.me(cx).as_deref(),
        )
    }

    /// `name`: an entry's name, "Unknown entry", or "To be decided".
    pub(super) fn name(&self, id: Option<&str>) -> String {
        match id {
            None => t("To be decided").into_owned(),
            Some(id) => self
                .parts_list()
                .iter()
                .find(|p| data::id(p) == id)
                .and_then(|p| s(p, "name"))
                .map(str::to_owned)
                .unwrap_or_else(|| t("Unknown entry").into_owned()),
        }
    }

    pub(super) fn seed(&self, id: &str) -> Option<i64> {
        self.parts_list()
            .iter()
            .find(|p| data::id(p) == id)
            .and_then(|p| p.get("seed"))
            .and_then(Value::as_i64)
    }

    /// `userName`: asks the server once for someone not known yet.
    pub(super) fn user_name(&mut self, id: &str, cx: &mut Context<Self>) -> String {
        let name = crate::ui::people::name_in(&self.state.read(cx).store, id, Some(&self.server));
        if !name.is_empty() {
            return name;
        }
        if self.asked_users.insert(id.to_owned()) {
            let user = id.to_owned();
            data::fetch(
                &self.state,
                cx,
                move |api| async move { api.user_json(&user).await },
                |this: &mut Self, r, cx| {
                    if let Ok(v) = r
                        && let Ok(user) = serde_json::from_value::<zrzur_core::models::User>(v)
                    {
                        this.state.update(cx, |s, _| {
                            s.store.users.entry(user.id.clone()).or_insert(user);
                        });
                        cx.notify();
                    }
                },
            );
        }
        t("Someone").into_owned()
    }

    pub(super) fn open_match(&self, m: &str, cx: &mut gpui::App) {
        let route = Route::ServerTournaments {
            server: self.server.clone(),
            path: vec![self.tid.clone(), "matches".into(), m.to_owned()],
        };
        self.state.update(cx, |s, cx| s.navigate(route, cx));
    }

    /// The opener of a match, for the bracket and the lists.
    pub(super) fn opener(&self) -> std::rc::Rc<dyn Fn(&str, &mut gpui::App)> {
        if self.read_only {
            return std::rc::Rc::new(|_: &str, _: &mut gpui::App| {});
        }
        let st = self.state.clone();
        let server = self.server.clone();
        let tid = self.tid.clone();
        std::rc::Rc::new(move |m: &str, cx: &mut gpui::App| {
            let route = Route::ServerTournaments {
                server: server.clone(),
                path: vec![tid.clone(), "matches".into(), m.to_owned()],
            };
            st.update(cx, |s, cx| s.navigate(route, cx));
        })
    }

    /// Arms a confirm button for 5 s.
    pub(super) fn arm(&mut self, key: &str, cx: &mut Context<Self>) {
        self.armed = Some(key.to_owned());
        let key = key.to_owned();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    if v.armed.as_deref() == Some(key.as_str()) {
                        v.armed = None;
                        cx.notify();
                    }
                });
            },
        )
        .detach();
        cx.notify();
    }

    /// Runs one call of the entry button (`run`), then reads the entries again.
    pub(super) fn run_entry(&mut self, call: Tc, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        self.entry_error = None;
        self.armed = None;
        cx.notify();
        data::call(&self.state, cx, call, |this: &mut Self, r, cx| {
            this.pending = false;
            match r {
                Ok(v) => {
                    if v.is_object() && v.get("_id").is_some() && this.participants.is_some() {
                        let mut list = this.participants.take().unwrap_or_default();
                        data::upsert(&mut list, v);
                        this.participants = Some(list);
                    }
                    this.load_participants(cx);
                    this.load_tournament(cx);
                }
                Err(e) => this.entry_error = Some(e),
            }
            cx.notify();
        });
    }

    // ------------------------------------------------------ calendar

    fn load_calendar(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.fetch_settings(&["calendar"]).await },
            |this: &mut Self, r, cx| {
                if let Ok(settings) = r {
                    this.calendar = Some(
                        settings
                            .get("calendar")
                            .and_then(|(_, json)| serde_json::from_str::<Value>(json).ok())
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({ "tournaments": {}, "entries": {} })),
                    );
                } else if this.calendar_want {
                    // (lane events) the settings could not be read: start from an
                    // empty calendar rather than doing nothing
                    this.calendar = Some(json!({ "tournaments": {}, "entries": {} }));
                }
                if std::mem::take(&mut this.calendar_want) {
                    this.toggle_calendar(cx);
                }
                cx.notify();
            },
        );
    }

    fn in_calendar(&self) -> bool {
        self.calendar
            .as_ref()
            .and_then(|c| c.get("tournaments"))
            .and_then(|m| m.get(&self.tid))
            .is_some()
    }

    /// (lane events) dev `tournament-calendar <toggle|ics>`: the two calendar buttons
    pub fn dev_calendar(&mut self, what: &str, cx: &mut Context<Self>) {
        if what == "ics" {
            self.download_calendar(cx);
        } else {
            self.toggle_calendar(cx);
        }
    }

    /// `CalendarButton`'s toggle: the tournament in the synced calendar.
    fn toggle_calendar(&mut self, cx: &mut Context<Self>) {
        let Some(mut cal) = self.calendar.clone() else {
            // (lane events) not read yet: ask now, toggle when it comes
            if !self.calendar_want {
                self.calendar_want = true;
                self.load_calendar(cx);
            }
            return;
        };
        let Some(t) = self.tournament.clone() else {
            return;
        };
        if !cal.get("tournaments").is_some_and(Value::is_object) {
            cal["tournaments"] = json!({});
        }
        if self.in_calendar() {
            if let Some(m) = cal["tournaments"].as_object_mut() {
                m.remove(&self.tid);
            }
        } else {
            let Some(starts) = at(&t, "starts_at") else {
                return;
            };
            let iso = chrono::DateTime::from_timestamp_millis(starts)
                .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                .unwrap_or_default();
            cal["tournaments"][self.tid.as_str()] = json!({ "server": self.server, "name": s(&t, "name").unwrap_or_default(), "starts_at": iso, "game": data::game_name(&t) });
        }
        self.calendar = Some(cal.clone());
        cx.notify();
        let mut values = serde_json::Map::new();
        values.insert("calendar".into(), Value::String(cal.to_string()));
        let stamp = data::now_ms();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.set_settings(&values, Some(stamp)).await },
            |this: &mut Self, r, cx| {
                if r.is_err() {
                    this.load_calendar(cx);
                }
            },
        );
    }

    /// `saveCalendar`: the tournament's .ics file. As the desktop app saves
    /// any file (`media/download.rs`): no dialog, straight into Downloads under
    /// a free name, then opened in the system's calendar app (Outlook, Calendar,
    /// whatever opens .ics), so one press adds it there.
    fn download_calendar(&mut self, cx: &mut Context<Self>) {
        if self.calendar_busy {
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let tr = self.tr();
        let name = self
            .tournament
            .as_ref()
            .and_then(|t| s(t, "name"))
            .unwrap_or("tournament")
            .to_owned();
        let clean: String = name
            .chars()
            .map(|c| {
                if "\\/:*?\"<>|".contains(c) || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        let file = format!(
            "{}.ics",
            if clean.is_empty() {
                "tournament".to_owned()
            } else {
                clean.chars().take(60).collect::<String>()
            }
        );
        self.calendar_busy = true;
        self.calendar_error = None;
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let fut = async move { api.tournament_calendar(&tr).await };
                let result = match crate::runtime::run(fut).await {
                    Ok(Ok(bytes)) => {
                        let dir = dirs::download_dir()
                            .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
                            .unwrap_or_else(std::env::temp_dir);
                        let _ = std::fs::create_dir_all(&dir);
                        crate::media::download::place(&dir, &file)
                            .and_then(|(path, mut f)| {
                                use std::io::Write as _;
                                f.write_all(&bytes).map(|_| path)
                            })
                            .map_err(|e| e.to_string())
                    }
                    Ok(Err(e)) => Err(crate::ui::modals::error_message(&e)),
                    Err(e) => Err(e.to_string()),
                };
                let _ = this.update(cx, |v, cx| {
                    v.calendar_busy = false;
                    match result {
                        Ok(path) => cx.open_with_system(&path),
                        Err(text) => {
                            v.calendar_error = Some(Fail {
                                text,
                                kind: None,
                                level: None,
                                reason: None,
                            });
                        }
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    /// `ShareButton`: the public page's link.
    fn copy_link(&mut self, cx: &mut Context<Self>) {
        let origin = self
            .state
            .read(cx)
            .config
            .as_ref()
            .map(|c| c.app.trim_end_matches('/').to_owned())
            .filter(|a| a.starts_with("https://") || a.starts_with("http://"))
            .unwrap_or_else(|| "https://zrzur.com".to_owned());
        cx.write_to_clipboard(ClipboardItem::new_string(format!(
            "{origin}/t/{}",
            zrzur_core::api::seg(&self.tid)
        )));
        self.copied = Some(true);
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(2500))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    v.copied = None;
                    cx.notify();
                });
            },
        )
        .detach();
        cx.notify();
    }

    // -------------------------------------------------------- render

    fn render_header(&mut self, _cx: &mut Context<Self>) -> AnyElement {
        let back_to_t = self.match_id.is_some();
        let st = self.state.clone();
        let server = self.server.clone();
        let tid = self.tid.clone();
        let back_label = if back_to_t {
            self.tournament
                .as_ref()
                .and_then(|t| s(t, "name"))
                .map(str::to_owned)
                .unwrap_or_else(|| t("Tournaments").into_owned())
        } else {
            t("Tournaments").into_owned()
        };
        let title = match &self.match_id {
            Some(m) => match self.match_list().iter().find(|x| data::id(x) == m) {
                Some(x) => format!("{} \u{2013} {}", self.name(s(x, "a")), self.name(s(x, "b"))),
                None => t("Match").into_owned(),
            },
            None => self
                .tournament
                .as_ref()
                .and_then(|t| s(t, "name"))
                .unwrap_or_default()
                .to_owned(),
        };
        hrow()
            .h(px(48.))
            .flex_none()
            .px(px(16.))
            .gap(px(8.))
            .items_center()
            .border_b_1()
            .border_color(tok::border_subtle())
            .child(
                hrow()
                    .id("tournament-back")
                    .flex_none()
                    .max_w(px(280.))
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(15.))
                    .text_color(tok::fg_secondary())
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .cursor_pointer()
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(back_label),
                    )
                    .child(kit::icon("caret-right", 16., tok::fg_muted()))
                    .on_click(move |_, _, cx| {
                        let path = if back_to_t { vec![tid.clone()] } else { vec![] };
                        let route = Route::ServerTournaments {
                            server: server.clone(),
                            path,
                        };
                        st.update(cx, |s, cx| s.navigate(route, cx));
                    }),
            )
            .child(
                kit::auto_dir(&title)
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(18.))
                    .font_weight(FontWeight(650.)),
            )
            .into_any_element()
    }

    fn render_hero(&mut self, tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let status = data::status(tv).to_owned();
        let playing = matches!(status.as_str(), "Running" | "Finished");
        let playing_now = matches!(status.as_str(), "Running" | "Finished" | "Cancelled");
        let taken = if playing && self.participants.is_some() {
            Some(data::places_taken(self.parts_list()))
        } else {
            self.view
                .registered
                .or_else(|| self.participants.as_ref().map(|l| data::places_taken(l)))
        };
        let waiting = self.view.waitlisted.unwrap_or_else(|| {
            self.parts_list()
                .iter()
                .filter(|x| s(x, "status") == Some("Waitlisted"))
                .count() as i64
        });
        let max = n(tv, "max_participants");
        let starts = at(tv, "starts_at");
        let format = s(tv, "format").unwrap_or_default().to_owned();
        let team = n(tv, "team_size");
        let bo = tv.get("best_of").cloned().unwrap_or(Value::Null);
        let bo_default = n(&bo, "default");
        let bo_final = bo
            .get("final")
            .and_then(Value::as_i64)
            .filter(|f| *f != bo_default && data::has_final(&format));
        let prize = s(tv, "prize").filter(|x| !x.is_empty()).map(str::to_owned);
        let live = self
            .match_list()
            .iter()
            .any(|m| s(m, "status") == Some("Running"));

        // the band: the game's cover, the calendar and share buttons on it
        // (`HeroActions`: glass buttons on the band's top end)
        // (GPUI allows one hover style per element: the pressed "in your
        // calendar" look is passed in, not set over the glass)
        let glass = |d: gpui::Stateful<gpui::Div>, on: bool| {
            let (fill, hover, edge) = if on {
                (tok::accent(), tok::accent().opacity(0.9), tok::accent())
            } else {
                (
                    tok::rgba(10, 11, 18, 0.55),
                    tok::rgba(10, 11, 18, 0.72),
                    tok::rgba(255, 255, 255, 0.14),
                )
            };
            d.items_center()
                .justify_center()
                .gap(px(6.))
                .h(px(32.))
                .rounded(px(crate::ui::kit::shape::button()))
                .bg(fill)
                .border_1()
                .border_color(edge)
                .text_color(gpui::white())
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .active(move |d| d.opacity(0.85))
        };
        let mut actions = hrow().gap(px(8.)).items_center();
        if !matches!(status.as_str(), "Finished" | "Cancelled") {
            let saved = self.in_calendar() || (self.calendar.is_none() && self.calendar_want);
            let (a, b) = (this.clone(), this.clone());
            let busy = self.calendar_busy;
            actions = actions
                .child(
                    glass(hrow().id("calendar-add"), saved)
                        .px(px(12.))
                        .child(kit::icon(if saved { "check" } else { "calendar" }, 16., gpui::white()))
                        .child(if saved { t("In your calendar") } else { t("Add to calendar") }.into_owned())
                        .on_click(move |_, _, cx| {
                            let _ = a.update(cx, |v, cx| v.toggle_calendar(cx));
                        }),
                )
                .child(
                    glass(div().id("calendar-download").flex(), false)
                        .w(px(32.))
                        .when(busy, |d| d.opacity(0.6).cursor_default())
                        .tooltip(crate::ui::kit::tooltip::tooltip(t("Download an .ics file for Google Calendar, Outlook or Apple Calendar").into_owned()))
                        .child(crate::ui::menus::icons::icon("download-simple", 16., gpui::white()))
                        .on_click(move |_, _, cx| {
                            let _ = b.update(cx, |v, cx| v.download_calendar(cx));
                        }),
                );
        }
        if data::b(tv, "public") && status != "Draft" {
            let a = this.clone();
            let label = match self.copied {
                Some(true) => t("Link copied"),
                Some(false) => t("Couldn't copy the link"),
                None => t("Copy link"),
            };
            actions = actions.child(
                glass(hrow().id("share-link"), false)
                    .px(px(12.))
                    .child(kit::icon(
                        if self.copied == Some(true) {
                            "check"
                        } else {
                            "link"
                        },
                        16.,
                        gpui::white(),
                    ))
                    .child(label.into_owned())
                    .on_click(move |_, _, cx| {
                        let _ = a.update(cx, |v, cx| v.copy_link(cx));
                    }),
            );
        }
        let st = self.state.read(cx);
        let game = data::game_name(tv);
        let sharp = tv
            .get("game_ref")
            .and_then(|g| s(g, "cover"))
            .is_some_and(|c| !c.is_empty());
        let cover = data::game_pictures(st, tv, true).into_iter().next();
        let rtl = crate::ui::kit::rtl();
        let box_bg = tok::box_bg();
        // `Cover`: 150 high, the wide art (or the picture as a wash, or the
        // game's colour), melting into the box, a light shade on top
        let band = div()
            .relative()
            .flex_none()
            .h(px(150.))
            .w_full()
            .overflow_hidden()
            .rounded_t(px(crate::ui::kit::shape::card()))
            .bg(super::super::art_rule::banner_fill(&game))
            .when_some(cover, |d, url| {
                d.child(
                    gpui::img(url)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover)
                        .opacity(if sharp { 1. } else { 0.45 }),
                )
            })
            .child(div().absolute().inset_0().bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(tok::rgba(0, 0, 0, 0.22), 0.),
                gpui::linear_color_stop(tok::rgba(0, 0, 0, 0.), 0.45),
            )))
            .child(div().absolute().inset_0().bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(box_bg.opacity(0.), 0.25),
                gpui::linear_color_stop(box_bg, 1.),
            )))
            .child(
                div()
                    .absolute()
                    .top(px(14.))
                    .when(rtl, |d| d.left(px(14.)))
                    .when(!rtl, |d| d.right(px(14.)))
                    .child(actions),
            );

        // `HeroBody`: the art, the name, your button
        let entry = self.entry(cx);
        let ar = zrzur_i18n::locale().code() == "ar";
        let head = hrow()
            .px(px(24.))
            .pb(px(20.))
            .mt(px(-46.))
            .gap(px(18.))
            .items_end()
            .child(
                v_flex()
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .rounded(px(20.))
                            .border_4()
                            .border_color(box_bg)
                            .shadow(vec![gpui::BoxShadow {
                                color: tok::rgba(0, 0, 0, 0.35),
                                offset: gpui::point(px(0.), px(10.)),
                                blur_radius: px(24.),
                                spread_radius: px(0.),
                                inset: false,
                            }])
                            .child(parts::game_art(st, tv, 84., 16.)),
                    )
                    .children(
                        // (lane pagesx) `EntryStamp`, pressed onto the game's picture
                        super::super::tournament_bits::entry_stamp(
                            tv,
                            entry.as_ref(),
                            crate::ui::kit::motion::reduced(cx),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .pb(px(2.))
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                kit::auto_dir(&game)
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_secondary()),
                            )
                            .when(status == "Running", |d| {
                                d.child(parts::status_chip(
                                    &status,
                                    labels::status(&status),
                                    Some(live),
                                ))
                            }),
                        // (lane pagesx) `HeroTop` has no entry chip: your state is the
                        // stamp on the picture and the chip beside your button
                    )
                    .child(
                        kit::auto_dir(s(tv, "name").unwrap_or_default())
                            .text_size(px(28.))
                            .line_height(px(if ar { 42. } else { 35. }))
                            .font_weight(FontWeight(750.)),
                    )
                    .child(self.render_editions(tv, cx)),
            )
            .child(self.render_entry_action(tv, cx));

        // `Stats`: four numbers in one row of equal cells, each [icon] word /
        // value / line, divided by hairlines; same heights, the content on one
        // top line (lane events, Maher 2026-12-15: the boxes differed)
        let small = |text: String| {
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(tok::fg_secondary())
                .child(text)
        };
        let mut cells: Vec<gpui::Div> = vec![];
        let stat = |icon: AnyElement, head: String, strong: String| {
            (
                icon,
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        kit::start(div())
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_muted())
                            .child(head),
                    )
                    .child(
                        kit::auto_dir(&strong)
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary()),
                    ),
            )
        };
        let icon = |name: &str, color: gpui::Hsla| kit::icon(name, 22., color).into_any_element();
        let cell = |(icon, text): (AnyElement, gpui::Div)| {
            hrow()
                .flex_1()
                .flex_basis(px(0.))
                .min_w_0()
                .items_start()
                .gap(px(12.))
                .child(
                    div()
                        .flex_none()
                        .w(px(40.))
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon),
                )
                .child(text)
        };
        let (i, mut x) = stat(
            icon("calendar", tok::fg_secondary()),
            if playing { t("Started") } else { t("Starts") }.into_owned(),
            labels::day(starts),
        );
        x = x.child(small(format!(
            "{} \u{b7} {}",
            labels::time(starts),
            labels::zone()
        )));
        if !playing_now && starts.is_some_and(|v| v > self.now) {
            x = x.child(
                div()
                    .mt(px(2.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::accent_text())
                    .child(crate::ui::dir_text::says_line(crate::ui::tf(
                        "Starts in {0}",
                        &[labels::countdown(starts.unwrap_or(0) - self.now).into()],
                    ))),
            );
        }
        cells.push(cell((i, x)));
        let fill = (taken.unwrap_or(0) as f32 / max.max(1) as f32).min(1.);
        let (i, mut x) = stat(
            icon("users-three", tok::fg_secondary()),
            t("Places").into_owned(),
            match taken {
                Some(tk) => crate::ui::tf(
                    "{0} of {1}",
                    &[labels::number(tk).into(), labels::number(max).into()],
                ),
                None => labels::number(max),
            },
        );
        x = x.child(
            hrow()
                .mt(px(4.))
                .mb(px(2.))
                .h(px(4.))
                .w_full()
                .rounded(px(999.))
                .overflow_hidden()
                .bg(tok::fg_primary().opacity(0.10))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(fill))
                        .rounded(px(999.))
                        .bg(tok::accent()),
                ),
        );
        if waiting > 0 {
            x = x.child(small(crate::ui::tf(
                "{0, plural, one {# waiting} other {# waiting}}",
                &[waiting.into()],
            )));
        }
        cells.push(cell((i, x)));
        let glyph = super::form::format_glyph_el(&format, tok::fg_secondary(), 22.);
        let (i, x) = stat(glyph, t("Format").into_owned(), labels::format(&format));
        cells.push(cell((
            i,
            x.child(small(if team > 1 {
                crate::ui::tf("Teams of {0}", &[team.into()])
            } else {
                t("Solo").into_owned()
            })),
        )));
        match &prize {
            Some(pz) => {
                let gold = gpui::rgb(0xFFD66B).into();
                cells.push(cell(stat(
                    icon("trophy", gold),
                    t("Prize").into_owned(),
                    pz.clone(),
                )));
            }
            None => {
                let (i, x) = stat(
                    icon("game-controller", tok::fg_secondary()),
                    t("Matches").into_owned(),
                    crate::ui::tf("Best of {0}", &[bo_default.into()]),
                );
                cells.push(cell((
                    i,
                    x.when_some(bo_final, |d, f| {
                        d.child(small(crate::ui::tf("Final: best of {0}", &[f.into()])))
                    }),
                )));
            }
        }
        // `Stats`: a row of four, or two by two at 900 and narrower (the
        // header's own width); the hairline only between cells of a row
        let narrow = {
            let w = self.hero_w.get();
            w > 0. && w <= 900.
        };
        let per_row = if narrow { 2 } else { 4 };
        let mut stats = v_flex().mx(px(24.)).mt(px(4.)).mb(px(24.)).gap(px(20.));
        let mut row = hrow().w_full().items_stretch();
        let mut in_row = 0;
        for c in cells.into_iter() {
            let c = if in_row == 0 {
                if rtl { c.pl(px(20.)) } else { c.pr(px(20.)) }
            } else {
                let c = c.px(px(20.)).border_color(tok::border_subtle());
                if rtl { c.border_r_1() } else { c.border_l_1() }
            };
            row = row.child(c);
            in_row += 1;
            if in_row == per_row {
                stats = stats.child(row);
                row = hrow().w_full().items_stretch();
                in_row = 0;
            }
        }
        if in_row > 0 {
            for _ in in_row..per_row {
                row = row.child(div().flex_1().flex_basis(px(0.)));
            }
            stats = stats.child(row);
        }

        // `MoreDetails`: the rest of the details under a hairline, always open
        // on the desktop (`DetailsToggle` is the phone's), a grid of equal
        // columns (`repeat(auto-fill, minmax(200px, 1fr))`)
        let mut facts: Vec<gpui::Div> = vec![];
        {
            facts.push(parts::fact(
                t("Registration").into_owned(),
                labels::range(
                    at(tv, "registration_opens_at"),
                    at(tv, "registration_closes_at"),
                ),
            ));
            if prize.is_some() {
                let mut text = crate::ui::tf("Best of {0}", &[bo_default.into()]);
                if let Some(f) = bo_final {
                    text = format!(
                        "{text}\n{}",
                        crate::ui::tf("Final: best of {0}", &[f.into()])
                    );
                }
                facts.push(parts::fact(t("Matches").into_owned(), text));
            }
            let checkin = n(tv, "checkin_minutes");
            facts.push(parts::fact(
                t("Check-in").into_owned(),
                if checkin > 0 {
                    crate::ui::tf(
                        "{0, plural, one {# minute before the start} other {# minutes before the start}}",
                        &[checkin.into()],
                    )
                } else {
                    t("No check-in").into_owned()
                },
            ));
            facts.push(parts::fact(
                t("Region").into_owned(),
                labels::region(s(tv, "region").unwrap_or("All")),
            ));
            // `MoreFacts`
            if let Some(veto) = tv.get("veto").filter(|v| v.is_object()) {
                facts.push(parts::fact(
                    t("Map veto").into_owned(),
                    crate::ui::tf(
                        "{0, plural, one {# map} other {# maps}}, {1, plural, one {# ban} other {# bans}}",
                        &[(data::list(veto, "maps").len() as i64).into(), n(veto, "bans").into()],
                    ),
                ));
            }
            if let Some(days) = tv
                .get("round_days")
                .and_then(Value::as_i64)
                .filter(|_| matches!(format.as_str(), "RoundRobin" | "GroupsKnockout"))
            {
                facts.push(parts::fact(
                    t("Rounds").into_owned(),
                    crate::ui::tf(
                        "{0, plural, one {# day each} other {# days each}}, players pick the time",
                        &[days.into()],
                    ),
                ));
            }
            if data::b(tv, "repeat_weekly") {
                facts.push(parts::fact(
                    t("Repeats").into_owned(),
                    t("Every week").into_owned(),
                ));
            }
        }
        let columns = 4;
        let mut grid = v_flex().gap(px(12.));
        let mut facts = facts.into_iter().peekable();
        while facts.peek().is_some() {
            let mut row = hrow().w_full().items_start().gap(px(16.));
            for _ in 0..columns {
                row = row.child(match facts.next() {
                    Some(f) => f.flex_basis(px(0.)).min_w_0(),
                    None => div().flex_1().flex_basis(px(0.)),
                });
            }
            grid = grid.child(row);
        }
        let facts = v_flex()
            .mx(px(24.))
            .pt(px(16.))
            .pb(px(20.))
            .border_t_1()
            .border_color(tok::border_subtle())
            .child(grid);
        let rules = s(tv, "rules")
            .filter(|r| !r.trim().is_empty())
            .map(str::to_owned)
            .map(|text| {
                let this = this.clone();
                let open = self.rules_open;
                v_flex()
                    .mx(px(24.))
                    .mb(px(20.))
                    .rounded(px(12.))
                    .bg(tok::fg_primary().opacity(0.04))
                    .child(
                        hrow()
                            .id("rules-toggle")
                            .p(px(12.))
                            .gap(px(8.))
                            .items_center()
                            .cursor_pointer()
                            .child(kit::icon("books", 18., tok::fg_secondary()))
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t("Rules").into_owned()),
                            )
                            .child(kit::icon(
                                if open { "caret-up" } else { "caret-down" },
                                16.,
                                tok::fg_muted(),
                            ))
                            .on_click(move |_, _, cx| {
                                let _ = this.update(cx, |v, cx| {
                                    v.rules_open = !v.rules_open;
                                    cx.notify();
                                });
                            }),
                    )
                    .when(open, |d| {
                        d.child(
                            kit::auto_dir(&text)
                                .px(px(12.))
                                .pb(px(12.))
                                .text_size(px(14.))
                                .line_height(px(21.))
                                .text_color(tok::fg_secondary()),
                        )
                    })
            });
        let _ = &p;
        let measure = self.hero_w.clone();
        v_flex()
            .relative()
            .w_full()
            .rounded(px(crate::ui::kit::shape::card()))
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::card_border())
            .child(
                gpui::canvas(
                    move |b, window, cx| {
                        let w: f32 = b.size.width.into();
                        if (measure.get() - w).abs() > 0.5 {
                            measure.set(w);
                            crate::ui::kit::remeasure::redraw(window, cx);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(band)
            .child(head)
            .child(stats)
            .children(self.render_live_now(tv, cx))
            .child(facts)
            .children(rules)
            .when_some(self.calendar_error.clone(), |d, e| {
                d.child(
                    div()
                        .mx(px(24.))
                        .mb(px(20.))
                        .child(parts::problem().child(e.text)),
                )
            })
            .into_any_element()
    }

    /// `Editions`: the previous and the next edition.
    fn render_editions(&self, tv: &Value, _cx: &mut Context<Self>) -> AnyElement {
        let mut row = hrow().gap(px(8.));
        for (key, label, back) in [
            ("copied_from", t("Previous edition"), true),
            ("next_edition", t("Next edition"), false),
        ] {
            if let Some(other) = s(tv, key).map(str::to_owned) {
                let st = self.state.clone();
                let server = self.server.clone();
                row = row.child(
                    hrow()
                        .id(SharedString::from(format!("edition-{key}")))
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .text_color(tok::fg_secondary())
                        .hover(|d| d.text_color(tok::fg_primary()))
                        .cursor_pointer()
                        .when(back, |d| {
                            d.child(kit::icon("caret-left", 14., tok::fg_muted()))
                        })
                        .child(label.into_owned())
                        .when(!back, |d| {
                            d.child(kit::icon("caret-right", 14., tok::fg_muted()))
                        })
                        .on_click(move |_, _, cx| super::open_tournament(&st, &server, &other, cx)),
                );
            }
        }
        row.into_any_element()
    }

    /// `ChampionTile`
    pub(super) fn render_champion(
        &mut self,
        tv: &Value,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let champion = s(tv, "champion")?.to_owned();
        let name = self.name(Some(&champion));
        // `finalOf`
        let final_line = (s(tv, "format") != Some("RoundRobin"))
            .then(|| {
                let mut last: Vec<&Value> = self
                    .match_list()
                    .iter()
                    .filter(|m| {
                        s(m, "status") == Some("Done")
                            && m.get("result").is_some_and(Value::is_object)
                            && s(m, "a").is_some()
                            && s(m, "b").is_some()
                            && (s(m, "a") == Some(&champion) || s(m, "b") == Some(&champion))
                    })
                    .collect();
                last.sort_by_key(|m| -n(m, "round"));
                let m = last.first()?;
                let r = &m["result"];
                let mine_a = s(m, "a") == Some(&champion);
                let (won, lost) = if mine_a {
                    (n(r, "score_a"), n(r, "score_b"))
                } else {
                    (n(r, "score_b"), n(r, "score_a"))
                };
                Some((
                    won,
                    lost,
                    self.name(if mine_a { s(m, "b") } else { s(m, "a") }),
                ))
            })
            .flatten();
        let mvp = s(tv, "mvp")
            .map(str::to_owned)
            .map(|u| self.user_name(&u, cx));
        let prize = s(tv, "prize").filter(|x| !x.is_empty()).map(str::to_owned);
        let gold = parts::gold();
        let rtl = crate::ui::is_rtl();
        // `Final`: the champion's last match as a small scoreboard, drawn like a bracket match
        let board_row = |who: String, score: i64, won: bool, first: bool| {
            hrow()
                .h(px(34.))
                .items_center()
                .text_size(px(13.))
                .text_color(if won {
                    tok::fg_primary()
                } else {
                    tok::fg_secondary()
                })
                .when(won, |d| d.font_weight(FontWeight::SEMIBOLD))
                .when(!first, |d| {
                    d.border_t_1().border_color(tok::border_subtle())
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(12.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(crate::ui::dir_text::auto_one(who)),
                )
                .child(
                    div()
                        .h_full()
                        .min_w(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_color(tok::border_subtle())
                        .when(rtl, |d| d.border_r_1())
                        .when(!rtl, |d| d.border_l_1())
                        .font_weight(FontWeight::BOLD)
                        .bg(if won {
                            tok::accent().opacity(0.12)
                        } else {
                            tok::fg_primary().opacity(0.04)
                        })
                        .text_color(if won {
                            tok::accent_text()
                        } else {
                            tok::fg_secondary()
                        })
                        .child(score.to_string()),
                )
        };
        // The box of every page, nothing added (owner, 2026-12-08: the gold-lit
        // tile did not belong to the app); the trophy stands alone, without the
        // web's gold tile behind it (no icon tiles, Maher 2026-12-15).
        Some(
            hrow()
                .w_full()
                .items_center()
                .gap(px(16.))
                .p(px(20.))
                .rounded(px(16.))
                .bg(tok::box_bg())
                .border_1()
                .border_color(tok::card_border())
                .child(
                    div()
                        .flex_none()
                        .size(px(56.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(kit::icon("trophy", 28., gold)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_muted())
                                .child(t("Champion").into_owned()),
                        )
                        .child(
                            hrow()
                                .items_center()
                                .gap(px(8.))
                                .min_w_0()
                                // (lane pagesx) `EntryPicture`, never initials
                                .child(super::super::tournament_bits::entry_picture(
                                    self.state.read(cx),
                                    self.parts_list().iter().find(|p| data::id(p) == champion),
                                    n(tv, "team_size"),
                                    28.,
                                    &crate::ui::colors(cx),
                                ))
                                .child(
                                    kit::auto_dir(&name)
                                        .min_w_0()
                                        .text_size(px(20.))
                                        .line_height(px(28.))
                                        .font_weight(FontWeight::BOLD),
                                ),
                        )
                        .when(prize.is_some() || mvp.is_some(), |d| {
                            d.child(
                                hrow()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(12.))
                                    .gap_y(px(6.))
                                    .mt(px(4.))
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary())
                                    .when_some(prize, |d, pz| {
                                        // `Prize`: a small tag with a gold medal
                                        d.child(
                                            hrow()
                                                .items_center()
                                                .gap(px(6.))
                                                .h(px(24.))
                                                .when(rtl, |d| d.pr(px(8.)).pl(px(10.)))
                                                .when(!rtl, |d| d.pl(px(8.)).pr(px(10.)))
                                                .rounded(px(8.))
                                                .bg(tok::fg_primary().opacity(0.07))
                                                .text_color(tok::fg_primary())
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(kit::icon("medal", 14., gold))
                                                .child(crate::ui::dir_text::auto_one(pz)),
                                        )
                                    })
                                    .when_some(mvp, |d, who| {
                                        d.child(
                                            hrow()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(crate::ui::menus::icons::icon(
                                                    "star",
                                                    14.,
                                                    tok::icon_neutral(),
                                                ))
                                                .child(t("MVP").into_owned())
                                                .child(crate::ui::dir_text::auto_one(who)),
                                        )
                                    }),
                            )
                        }),
                )
                .when_some(final_line, |d, (won, lost, opponent)| {
                    d.child(
                        v_flex()
                            .flex_none()
                            .w(px(240.))
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_muted())
                                    .child(t_ctx("tournament round", "Final").into_owned()),
                            )
                            .child(
                                v_flex()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(tok::border_subtle())
                                    .overflow_hidden()
                                    .child(board_row(name.clone(), won, true, true))
                                    .child(board_row(opponent, lost, false, false)),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    /// `CancelledNotice`: who cancelled it and why (from the log).
    fn render_cancelled(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let can_read = self.organiser(cx) || self.referee(cx);
        if can_read && !self.cancel_asked {
            self.cancel_asked = true;
            data::call(
                &self.state,
                cx,
                Tc::Log {
                    t: self.tr(),
                    before: None,
                    limit: data::LOG_PAGE,
                },
                |this: &mut Self, r, cx| {
                    if let Ok(v) = r {
                        this.cancel_entry = data::list_of(&v, "log")
                            .into_iter()
                            .find(|x| s(x, "action") == Some("Cancel"));
                        cx.notify();
                    }
                },
            );
        }
        let by = self.cancel_entry.clone().map(|e| {
            let who = self.user_name(s(&e, "actor").unwrap_or_default(), cx);
            (
                zrzur_i18n::t_args(
                    "By <0>{0}</0>, {1}",
                    &[
                        ("0", who.into()),
                        ("1", labels::when(at(&e, "at"), false).into()),
                    ],
                ),
                s(&e, "reason").filter(|r| !r.is_empty()).map(str::to_owned),
            )
        });
        hrow()
            .items_start()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(tok::danger().opacity(0.08))
            .child(kit::icon("stop", 20., tok::danger())) // (lane detailA) no cross
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("This tournament was cancelled.").into_owned()),
                    )
                    .when_some(by, |d, (line, reason)| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(tok::fg_secondary())
                                .child(kit::plain(&line)),
                        )
                        .when_some(reason, |d, r| {
                            d.child(
                                kit::auto_dir(&format!("\u{201c}{r}\u{201d}"))
                                    .text_size(px(13.))
                                    .italic(),
                            )
                        })
                    }),
            )
            .into_any_element()
    }

    /// `ArchivedNote`
    fn render_archived_note(&self) -> AnyElement {
        let days = self
            .perks
            .get("tournament_history_days")
            .and_then(Value::as_i64);
        let level = self.perks.get("level").and_then(Value::as_i64);
        let text = match days {
            Some(d) => crate::ui::tf(
                "On the free plan, the full history of a tournament (matches, log and votes) is kept for {0, plural, one {# day} other {# days}}. The summary, final standings and trophies stay.",
                &[d.into()],
            ),
            None => t("The full history of this tournament (matches, log and votes) is no longer kept. The summary, final standings and trophies stay.")
                .into_owned(),
        };
        hrow()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .text_size(px(13.))
            .text_color(tok::fg_secondary())
            .child(text)
            .when(level.is_some_and(|l| l < data::TOP_LEVEL), |d| {
                d.child(t("Level 3 keeps everything.").into_owned())
                    .child(parts::level_lock(
                        &self.state,
                        Some(self.server.clone()),
                        data::TOP_LEVEL,
                    ))
            })
            .into_any_element()
    }

    fn tabs(&self, cx: &gpui::App) -> Vec<(Tab, String)> {
        let archived = self
            .tournament
            .as_ref()
            .is_some_and(|t| data::b(t, "archived"));
        let organiser = self.organiser(cx);
        if archived {
            let mut v = vec![(Tab::Standings, t("Final standings").into_owned())];
            if organiser {
                v.push((Tab::Manage, t("Manage").into_owned()));
            }
            return v;
        }
        let mut v = vec![];
        if data::road_of(self.match_list()).is_some() {
            v.push((Tab::Road, t("Road to the final").into_owned()));
        }
        v.push((Tab::Bracket, t("Bracket").into_owned()));
        v.push((Tab::Matches, t("Matches").into_owned()));
        v.push((Tab::Participants, t("Participants").into_owned()));
        if organiser
            && self
                .tournament
                .as_ref()
                .is_some_and(|t| data::status(t) != "Cancelled")
        {
            v.push((Tab::Manage, t("Manage").into_owned()));
        }
        if organiser || self.referee(cx) {
            v.push((Tab::Log, t("Log").into_owned()));
        }
        v
    }

    fn render_tab(
        &mut self,
        tv: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let archived = data::b(tv, "archived");
        let status = data::status(tv).to_owned();
        match self.tab {
            Tab::Standings if archived => self.render_archived_standings(tv, cx),
            _ if archived && self.tab != Tab::Manage => div().into_any_element(),
            Tab::Road => self.render_road(tv, cx),
            Tab::Bracket | Tab::Standings => {
                if self.matches.is_none() {
                    super::super::skeleton().into_any_element()
                } else {
                    self.render_bracket(tv, cx)
                }
            }
            Tab::Matches => {
                if !self
                    .match_list()
                    .iter()
                    .any(|m| s(m, "a").is_some() && s(m, "b").is_some())
                {
                    let cancelled = status == "Cancelled";
                    parts::empty_state(
                        "calendar",
                        if cancelled {
                            t("Cancelled before the bracket was drawn.")
                        } else {
                            t("No matches yet")
                        }
                        .into_owned(),
                        (!cancelled).then(|| {
                            t("The matches are drawn when the tournament starts.").into_owned()
                        }),
                        None,
                    )
                    .into_any_element()
                } else {
                    self.render_match_groups(tv, cx)
                }
            }
            Tab::Participants => {
                if self.participants.is_none() {
                    super::super::skeleton().into_any_element()
                } else {
                    self.render_participants(tv, window, cx)
                }
            }
            Tab::Manage => {
                if self.organiser(cx) {
                    self.render_organiser(tv, window, cx)
                } else {
                    div().into_any_element()
                }
            }
            Tab::Log => {
                if self.organiser(cx) || self.referee(cx) {
                    self.render_log(tv, cx)
                } else {
                    div().into_any_element()
                }
            }
        }
    }

    /// `ArchivedStandings`: the final tables an archived tournament keeps.
    pub(super) fn render_archived_standings(
        &mut self,
        tv: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let table: Vec<Value> = if self.standings.is_empty() {
            tv.get("final_standings")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        } else {
            self.standings.clone()
        };
        let names: HashMap<String, String> = self
            .parts_list()
            .iter()
            .map(|p| {
                (
                    data::id(p).to_owned(),
                    s(p, "name").unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let tables = data::final_standings(s(tv, "champion"), self.parts_list(), &table, |p| {
            names.get(p).cloned().unwrap_or_default()
        });
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let mut col = parts::boxed().child(parts::box_head(t("Final standings").into_owned()));
        for tb in tables {
            if let Some(g) = tb.group {
                col = col.child(div().font_weight(FontWeight::SEMIBOLD).child(labels::part(
                    data::Part {
                        kind: data::Kind::Group,
                        index: g as i64,
                    },
                )));
            }
            for r in tb.rows {
                let me = mine.as_deref() == Some(r.participant.as_str());
                col = col.child(
                    hrow()
                        .gap(px(12.))
                        .py(px(6.))
                        .items_center()
                        .when(me, |d| d.font_weight(FontWeight::BOLD))
                        .child(
                            div().w(px(28.)).text_color(tok::fg_muted()).child(
                                r.place
                                    .map(|x| x.to_string())
                                    .unwrap_or_else(|| "\u{2013}".into()),
                            ),
                        )
                        .child(
                            kit::auto_dir(&self.name(Some(&r.participant)))
                                .flex_1()
                                .min_w_0(),
                        )
                        .when_some(r.won.zip(r.lost), |d, (w, l)| {
                            d.child(
                                div()
                                    .text_color(tok::fg_secondary())
                                    .child(format!("{w}\u{2013}{l}")),
                            )
                        }),
                );
            }
        }
        col.into_any_element()
    }
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let header = self.render_header(cx);
        let mut body = v_flex().w_full().gap(px(20.));
        let wide = matches!(self.tab, Tab::Bracket | Tab::Road) && self.match_id.is_none();

        if self.deleted {
            body =
                body.child(parts::problem().child(t("This tournament was deleted.").into_owned()));
        } else if let (Some(e), None) = (&self.error, &self.tournament) {
            let this = this.clone();
            body = body.child(
                parts::problem()
                    .child(parts::error_line(&self.state, e, Some(self.server.clone())))
                    .child(
                        sp::button(
                            &p,
                            "tournament-retry",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| v.reload(cx));
                        }),
                    ),
            );
        } else if let Some(tv) = self.tournament.clone() {
            if let Some(m) = self.match_id.clone() {
                if data::b(&tv, "archived") {
                    body = body.child(self.render_archived_note());
                } else if let Some(mv) =
                    self.match_list().iter().find(|x| data::id(x) == m).cloned()
                {
                    body = body.child(self.render_match_view(&tv, &mv, window, cx));
                } else if self.matches.is_some() {
                    body = body.child(parts::problem().child(crate::ui::dir_text::says(t(
                        "This match is not part of the tournament.",
                    ))));
                } else {
                    body = body.child(super::super::skeleton());
                }
            } else {
                body = body.child(self.render_hero(&tv, cx));
                if let Some(c) = self.render_champion(&tv, cx) {
                    body = body.child(c);
                }
                let status = data::status(&tv).to_owned();
                if status == "Cancelled" {
                    body = body.child(self.render_cancelled(cx));
                }
                if data::b(&tv, "archived") {
                    body = body.child(self.render_archived_note());
                }
                if status == "Draft" {
                    body = body.child(parts::note(
                        t("A draft: only organisers see it until registration opens.").into_owned(),
                    ));
                }
                if status != "Cancelled" {
                    body = body.children(self.render_entry_panel(&tv, window, cx));
                }
                body = body.children(self.render_mvp(&tv, cx));
                // the tabs
                let referee = self.referee(cx);
                let disputed = self
                    .match_list()
                    .iter()
                    .filter(|m| s(m, "status") == Some("Disputed"))
                    .count();
                let mut tabs = parts::tabs();
                for (tab, label) in self.tabs(cx) {
                    let this = this.clone();
                    let badge = (tab == Tab::Matches && referee).then_some(disputed);
                    tabs = tabs.child(
                        parts::tab(
                            format!("tournament-tab-{tab:?}"),
                            label,
                            self.tab == tab,
                            badge,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| v.set_tab(tab, cx));
                        }),
                    );
                }
                body = body.child(tabs).child(self.render_tab(&tv, window, cx));
            }
        } else {
            body = body.child(super::super::skeleton());
        }

        let scroll = div()
            .id("tournament-body")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.extras.scroll)
            .child(
                v_flex()
                    .w_full()
                    .when(!wide, |d| d.max_w(px(1008.)))
                    .mx_auto()
                    .p(px(24.))
                    .gap(px(20.))
                    .child(body),
            );
        super::super::page().child(header).child(scroll)
    }
}

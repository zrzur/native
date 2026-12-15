//! (lane pages) A server's member applications, for its reviewers, ported
//! from `src/interface/applications`:
//!
//! | web                                   | here                                   |
//! |---------------------------------------|----------------------------------------|
//! | `ApplicationsPage.tsx` `ApplicationsPage`, `ApplicationsOff`, `Review` | [`Page`]   |
//! | `ApplicationDetail.tsx`               | [`detail::render`], [`detail::DecideDialog`] |
//! | `AnswerFiles.tsx`                     | [`detail::answer_files`]               |
//! | `StatusChip.tsx`                      | [`status_chip`]                        |
//! | `labels.tsx` `useApplicationLabels`   | [`status_label`], [`days`], [`account_age`], [`member_for`], [`rules`], [`date`] |
//! | `people.ts` `personName`, `personAvatar` | [`person_name`], [`person_avatar`]  |
//! | `rules.ts` `tally`, `daysSince`, `applyModal` | [`tally`], [`days_since`], [`apply::ApplyForm`] |
//! | `store.ts`                            | [`AppsStore`], [`server_forms`], [`pending_count`], [`applications_on`] |
//! | `applicationApi.ts`                   | the routes below                       |
//! | `useApply.ts`                         | [`apply::apply`]                       |
//! | `MenuItems.tsx`                       | [`apply::menu_items`]                  |
//!
//! Routes (`applicationApi`): `GET /servers/:id/member_applications/forms`,
//! `GET /servers/:id/member_applications?status&form&after&limit`,
//! `GET …/:application`, `POST …/:application/{vote,notes,accept,refuse}`,
//! `POST …/forms/:form/apply`.
//!
//! The web follows `ApplicationUpdate` and `ApplicationFormUpdate` over the
//! gateway; the native gateway does not pass those to views yet, so the
//! list and the count load again whenever the page is opened or changed.

pub mod apply;
pub mod detail;

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, Textarea, TextareaState},
    menu::PopupMenuItem,
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_core::api::seg;
use zrzur_core::permissions::{Permission as ChannelPermission, has, server_permissions};
use zrzur_i18n::{t, t_ctx};

use super::super::home_kit::{self as kit, Art, hrow, tok};
use super::super::settings::parts::{self, Variant};
use crate::state::{AppState, Route, SettingsTarget};

/// Applications loaded per page (the server's page may be shorter)
const PAGE: usize = 50;

// ------------------------------------------------------------- the data

/// A string field of a JSON object ("" when missing).
pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// `stampMs`: a time as milliseconds (an ISO date or a number).
pub fn stamp_ms(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(t) => chrono::DateTime::parse_from_rfc3339(t)
            .ok()
            .map(|d| d.timestamp_millis()),
        _ => None,
    }
}

/// `ulidTime`: when a ULID was made.
pub fn ulid_time(id: &str) -> Option<i64> {
    const DIGITS: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    if id.len() < 10 || !id.is_ascii() {
        return None;
    }
    let mut time: i64 = 0;
    for c in id[..10].to_ascii_uppercase().chars() {
        time = time * 32 + DIGITS.find(c)? as i64;
    }
    Some(time)
}

/// `sentAt`
pub fn sent_at(application: &Value) -> Option<i64> {
    stamp_ms(application.get("created_at")).or_else(|| ulid_time(s(application, "_id")))
}

/// `daysSince`
pub fn days_since(ms: Option<i64>) -> Option<i64> {
    ms.map(|ms| (chrono::Utc::now().timestamp_millis() - ms).div_euclid(86_400_000))
}

/// `tally`: the votes, counted.
pub fn tally(application: &Value) -> (usize, usize) {
    let mut yes = 0;
    let mut no = 0;
    for v in application
        .get("votes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match s(v, "vote") {
            "Yes" => yes += 1,
            "No" => no += 1,
            _ => {}
        }
    }
    (yes, no)
}

/// The forms as the reader sees them (`FormList`).
#[derive(Clone, Default)]
pub struct FormList {
    pub forms: Vec<Value>,
    pub manager: bool,
    pub reviews: Vec<String>,
}

impl FormList {
    fn of(v: &Value) -> Self {
        Self {
            forms: v
                .get("forms")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            manager: v.get("manager").and_then(Value::as_bool).unwrap_or(false),
            reviews: v
                .get("reviews")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// `isReviewer`: managers review them all.
    pub fn reviewer(&self) -> bool {
        self.manager || !self.reviews.is_empty()
    }

    /// `openForms`
    pub fn open(&self) -> Vec<&Value> {
        self.forms
            .iter()
            .filter(|f| f.get("open").and_then(Value::as_bool) == Some(true))
            .collect()
    }

    pub fn form(&self, id: &str) -> Option<&Value> {
        self.forms.iter().find(|f| s(f, "_id") == id)
    }
}

/// `store.ts`: what the app keeps of each server's applications.
#[derive(Default)]
pub struct AppsStore {
    forms: HashMap<String, FormList>,
    form_errors: HashSet<String>,
    asked_forms: HashSet<String>,
    pending: HashMap<String, usize>,
    asked_pending: HashSet<String>,
    /// `serverPerks` (`GET /servers/:id/perks`), for the votes' lock
    perks: HashMap<String, Value>,
    asked_perks: HashSet<String>,
}

impl AppsStore {
    pub fn forms(&self, server: &str) -> Option<&FormList> {
        self.forms.get(server)
    }
    pub fn pending(&self, server: &str) -> Option<usize> {
        self.pending.get(server).copied()
    }
}

struct Shared(Entity<AppsStore>);
impl gpui::Global for Shared {}

pub fn store(cx: &mut App) -> Entity<AppsStore> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let e = cx.new(|_| AppsStore::default());
    cx.set_global(Shared(e.clone()));
    e
}

/// A form's title from what the app keeps, for the settings window's
/// heading (reads only, so it works with `&App`).
pub fn form_title(cx: &App, server: &str, form: &str) -> Option<String> {
    let st = cx.try_global::<Shared>()?;
    st.0.read(cx).forms(server)?.form(form).map(|f| s(f, "title").to_owned())
}

/// `applicationsAvailable`: this node has applications (`[features] applications`).
pub fn applications_available(s: &AppState) -> bool {
    s.config.as_ref().is_some_and(|c| c.feature("applications"))
}

/// `applicationsOn`: applications show in this server now.
pub fn applications_on(s: &AppState, server: &str) -> bool {
    applications_available(s)
        && s.store
            .servers
            .get(server)
            .and_then(|sv| sv.applications.as_ref())
            .is_some_and(|a| a.enabled)
}

fn can_manage_server(s: &AppState, server: &str) -> bool {
    has(
        server_permissions(&s.store, server),
        ChannelPermission::ManageServer,
    )
}

/// Runs a GET at App level and hands the answer back.
fn spawn_get(
    state: &Entity<AppState>,
    path: String,
    cx: &mut App,
    done: impl FnOnce(Result<Value, String>, &mut App) + 'static,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = crate::runtime::run(async move { api.get::<Value>(&path).await }).await;
        let r = match result {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(t("Something went wrong").into_owned()),
        };
        let _ = cx.update(|cx| done(r, cx));
    })
    .detach();
}

/// `serverFormList`: the server's forms; asked for once (or again with `refresh`).
pub fn server_forms(
    state: &Entity<AppState>,
    server: &str,
    refresh: bool,
    cx: &mut App,
) -> Option<FormList> {
    let st = store(cx);
    let asked = st.read(cx).asked_forms.contains(server);
    if refresh || !asked {
        st.update(cx, |s, _| {
            s.asked_forms.insert(server.to_owned());
        });
        let sv = server.to_owned();
        let st2 = st.clone();
        spawn_get(
            state,
            format!("/servers/{}/member_applications/forms", seg(server)),
            cx,
            move |r, cx| {
                st2.update(cx, |s, cx| {
                    match r {
                        Ok(v) => {
                            s.form_errors.remove(&sv);
                            s.forms.insert(sv, FormList::of(&v));
                        }
                        Err(_) => {
                            s.asked_forms.remove(&sv);
                            s.form_errors.insert(sv);
                        }
                    }
                    cx.notify();
                });
            },
        );
    }
    st.read(cx).forms.get(server).cloned()
}

/// `serverFormsState`
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormsState {
    Loading,
    Failed,
    Ready,
}

pub fn forms_state(state: &Entity<AppState>, server: &str, cx: &mut App) -> FormsState {
    let st = store(cx);
    if st.read(cx).forms.contains_key(server) {
        return FormsState::Ready;
    }
    if st.read(cx).form_errors.contains(server) {
        return FormsState::Failed;
    }
    server_forms(state, server, false, cx);
    FormsState::Loading
}

/// `retryForms`
pub fn retry_forms(state: &Entity<AppState>, server: &str, cx: &mut App) {
    let st = store(cx);
    st.update(cx, |s, cx| {
        s.form_errors.remove(server);
        cx.notify();
    });
    server_forms(state, server, true, cx);
}

fn count_pending(state: &Entity<AppState>, server: &str, cx: &mut App) {
    let st = store(cx);
    let sv = server.to_owned();
    spawn_get(
        state,
        format!(
            "/servers/{}/member_applications?status=Pending&limit=1",
            seg(server)
        ),
        cx,
        move |r, cx| {
            st.update(cx, |s, cx| {
                match r {
                    Ok(v) => {
                        let n = v
                            .get("pending")
                            .and_then(Value::as_u64)
                            .map(|n| n as usize)
                            .unwrap_or_else(|| {
                                v.get("applications")
                                    .and_then(Value::as_array)
                                    .map(Vec::len)
                                    .unwrap_or(0)
                            });
                        s.pending.insert(sv, n);
                    }
                    Err(_) => {
                        s.asked_pending.remove(&sv);
                    }
                }
                cx.notify();
            });
        },
    );
}

/// `pendingCount`: applications waiting, for a reviewer; `None` until counted.
pub fn pending_count(state: &Entity<AppState>, server: &str, cx: &mut App) -> Option<usize> {
    let st = store(cx);
    if !st.read(cx).asked_pending.contains(server) {
        st.update(cx, |s, _| {
            s.asked_pending.insert(server.to_owned());
        });
        count_pending(state, server, cx);
    }
    st.read(cx).pending.get(server).copied()
}

/// `recount`: after a decision made here.
pub fn recount(state: &Entity<AppState>, server: &str, cx: &mut App) {
    if store(cx).read(cx).asked_pending.contains(server) {
        count_pending(state, server, cx);
    }
}

fn keep_pending(server: &str, n: usize, cx: &mut App) {
    let st = store(cx);
    st.update(cx, |s, cx| {
        s.asked_pending.insert(server.to_owned());
        s.pending.insert(server.to_owned(), n);
        cx.notify();
    });
}

// ----------------------------------------------------------- the words

/// `labels.status`
pub fn status_label(status: &str) -> String {
    match status {
        "Accepted" => t_ctx("application status", "Accepted"),
        "Refused" => t_ctx("application status", "Refused"),
        "Withdrawn" => t_ctx("application status", "Withdrawn"),
        _ => t_ctx("application status", "Waiting"),
    }
    .into_owned()
}

/// `labels.date`: a day (and time), as the app writes dates.
pub fn date(ms: Option<i64>, with_time: bool) -> String {
    match ms {
        Some(ms) => super::events::fmt(ms, if with_time { "%x %H:%M" } else { "%x" }),
        None => String::new(),
    }
}

/// `labels.days`
pub fn days(value: i64) -> String {
    zrzur_i18n::t_args(
        "{value, plural, =0 {Less than a day} one {# day} other {# days}}",
        &[("value", value.into())],
    )
}

/// `labels.accountAge`
pub fn account_age(value: i64) -> String {
    zrzur_i18n::t_args(
        "{days, plural, =0 {Account: less than a day old} one {Account: # day old} other {Account: # days old}}",
        &[("days", value.into())],
    )
}

/// `labels.memberFor`
pub fn member_for(value: i64) -> String {
    zrzur_i18n::t_args(
        "{days, plural, =0 {Member for less than a day} one {Member for # day} other {Member for # days}}",
        &[("days", value.into())],
    )
}

/// `labels.rules`: what a form asks of the person applying, one line each.
pub fn rules(s: &AppState, server: &str, form: &Value) -> Vec<String> {
    let mut out = vec![];
    let req = form.get("requirements").cloned().unwrap_or(Value::Null);
    let age = req
        .get("min_account_age_days")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if age > 0 {
        out.push(zrzur_i18n::t_args(
            "{min_account_age_days, plural, one {Your account is at least # day old.} other {Your account is at least # days old.}}",
            &[("min_account_age_days", age.into())],
        ));
    }
    let member = req
        .get("min_member_days")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if member > 0 {
        out.push(zrzur_i18n::t_args(
            "{min_member_days, plural, one {You have been a member for at least # day.} other {You have been a member for at least # days.}}",
            &[("min_member_days", member.into())],
        ));
    }
    let names: Vec<String> = req
        .get("roles_any")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|id| {
            s.store
                .servers
                .get(server)
                .and_then(|sv| sv.roles.get(id))
                .map(|r| r.name.clone())
        })
        .collect();
    if !names.is_empty() {
        out.push(zrzur_i18n::t_args(
            "You have one of these roles: {roles}",
            &[("roles", crate::ui::arg(names.join(", ")))],
        ));
    }
    let cooldown = form
        .get("cooldown_days")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if cooldown > 0 {
        out.push(crate::ui::tf(
            "{0, plural, one {After a refusal, you can apply again after # day.} other {After a refusal, you can apply again after # days.}}",
            &[cooldown.into()],
        ));
    }
    out
}

/// `isolate`: a name, title or date kept whole inside a sentence.
pub fn isolate(text: &str) -> String {
    format!("\u{2068}{text}\u{2069}")
}

/// `personName`: their nickname in the server, else their own name.
pub fn person_name(s: &AppState, server: &str, user: &str) -> String {
    if let Some(n) = s
        .store
        .member(server, user)
        .and_then(|m| m.nickname.clone())
        .filter(|n| !n.is_empty())
    {
        return n;
    }
    s.store
        .user(user)
        .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
        .unwrap_or_default()
}

/// `personAvatar`
pub fn person_avatar(s: &AppState, server: &str, user: &str) -> Option<String> {
    crate::ui::avatar::user_avatar(s, user, Some(server))
}

/// `StatusChip`: the state's mark in its colour and the words, on a faint tag.
pub fn status_chip(status: &str) -> AnyElement {
    let (icon, mark, fg) = match status {
        "Pending" => (L::Hourglass, tok::warning(), tok::fg_primary()),
        "Accepted" => (L::Check, tok::success(), tok::fg_primary()),
        "Refused" => (L::X, tok::danger(), tok::fg_primary()),
        _ => (L::Undo2, tok::fg_muted(), tok::fg_muted()),
    };
    hrow()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .pl(px(8.))
        .pr(px(9.))
        .rounded(px(8.))
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .bg(tok::rgba(240, 241, 248, 0.07))
        .text_color(fg)
        .child(Icon::new(icon).size(px(14.)).text_color(mark))
        .child(status_label(status))
        .into_any_element()
}

/// The page title with the `file-user` icon.
fn heading(text: impl Into<SharedString>) -> gpui::Div {
    hrow()
        .flex_none()
        .min_w_0()
        .gap(px(8.))
        .items_center()
        .child(
            Icon::new(L::FileUser)
                .size(px(20.))
                .text_color(tok::fg_secondary()),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(18.))
                .font_weight(FontWeight(650.))
                .child(text.into()),
        )
}

/// `Header placement="primary"`.
pub(crate) fn header() -> gpui::Div {
    hrow()
        .flex_none()
        .h(px(56.))
        .px(px(20.))
        .gap(px(10.))
        .items_center()
        .bg(tok::bg_page())
        .border_b_1()
        .border_color(tok::border_subtle())
}

/// A text box of several lines with its label and counter (`TextField`
/// with `rows`), as `modals::kit::field` draws a one-line box.
pub(crate) fn area(
    id: impl Into<gpui::ElementId>,
    state: &Entity<TextareaState>,
    label: Option<String>,
    max: usize,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let p = crate::ui::colors(cx);
    let st = state.read(cx);
    let len = st.value().chars().count();
    let focused = st.focus_handle(cx).is_focused(window);
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            hrow()
                .w_full()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if focused {
                            p.fg_primary
                        } else {
                            p.fg_secondary
                        })
                        .children(label),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if len * 10 >= max * 9 {
                            p.warning
                        } else {
                            p.fg_muted
                        })
                        .child(format!("{len}/{max}")),
                ),
        )
        .child(
            div()
                .id(id)
                .w_full()
                .min_h(px(72.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(p.field)
                .border_1()
                .border_color(if focused {
                    p.accent
                } else {
                    parts::field_border()
                })
                .text_size(px(15.))
                .text_color(p.fg_primary)
                .child(Textarea::new(state).appearance(false).w_full()),
        )
        .into_any_element()
}

// --------------------------------------------------------------- the page

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Pending,
    Accepted,
    Refused,
    Withdrawn,
    All,
}

impl Tab {
    fn status(self) -> Option<&'static str> {
        match self {
            Tab::Pending => Some("Pending"),
            Tab::Accepted => Some("Accepted"),
            Tab::Refused => Some("Refused"),
            Tab::Withdrawn => Some("Withdrawn"),
            Tab::All => None,
        }
    }
    fn id(self) -> &'static str {
        self.status().unwrap_or("all")
    }
}

/// `ApplicationView`: one application with its applicant.
#[derive(Clone)]
pub struct View {
    pub application: Value,
    pub user: Option<Value>,
    pub member: Option<Value>,
}

impl View {
    fn of(answer: &Value) -> Self {
        if answer.get("application").is_some_and(Value::is_object) {
            Self {
                application: answer["application"].clone(),
                user: answer.get("user").cloned(),
                member: answer.get("member").cloned(),
            }
        } else {
            Self {
                application: answer.clone(),
                user: None,
                member: None,
            }
        }
    }
}

type Then = Box<dyn FnOnce(&mut Page, &mut Context<Page>)>;

/// `ApplicationsPage` (`/server/:server/applications/:application?`).
pub struct Page {
    state: Entity<AppState>,
    store: Entity<AppsStore>,
    /// what the list was asked for: server, tab, form
    asked: Option<(String, Tab, String)>,
    tab: Tab,
    form: String,
    list: Vec<Value>,
    more: bool,
    loading: bool,
    error: Option<String>,
    people: HashMap<String, Value>,
    members: HashMap<String, Value>,
    focus: Option<String>,
    opened: Option<View>,
    open_error: Option<String>,
    /// the detail's own state
    pub(crate) busy: bool,
    pub(crate) detail_error: Option<String>,
    pub(crate) note: Entity<TextareaState>,
    clear_note: bool,
    /// the full-size picture of an answer, open
    pub(crate) picture: Option<(String, std::sync::Arc<gpui::Image>)>,
    /// answer pictures loaded with the session (`PrivatePicture`)
    pub(crate) pictures: HashMap<String, Option<std::sync::Arc<gpui::Image>>>,
}

impl Page {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let note = cx.new(|cx| {
            TextareaState::new(window, cx).spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 6)
                .placeholder(t("Write a private note").into_owned())
        });
        cx.subscribe(&note, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            state,
            store,
            asked: None,
            tab: Tab::Pending,
            form: String::new(),
            list: vec![],
            more: false,
            loading: false,
            error: None,
            people: HashMap::new(),
            members: HashMap::new(),
            focus: None,
            opened: None,
            open_error: None,
            busy: false,
            detail_error: None,
            note,
            clear_note: false,
            picture: None,
            pictures: HashMap::new(),
        }
    }

    pub(crate) fn state(&self) -> &Entity<AppState> {
        &self.state
    }

    /// Development commands: `applications <server|.> [id]`,
    /// `applications-tab <Pending|Accepted|Refused|Withdrawn|all>`,
    /// `applications-vote <Yes|No>`, `applications-note <text>`,
    /// `apply <server|.> [form]`.
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        let mut it = arg.split_whitespace();
        let first = it.next().map(str::to_owned);
        let second = it.next().map(str::to_owned);
        let server_of =
            |this: &Self, cx: &Context<Self>, first: &Option<String>| match first.as_deref() {
                Some(".") | None => this.state.read(cx).current_server().map(str::to_owned),
                Some(id) => Some(id.to_owned()),
            };
        match name {
            "applications" => {
                if let Some(server) = server_of(self, cx, &first) {
                    self.state.update(cx, |s, cx| {
                        s.navigate(
                            Route::ServerApplications {
                                server,
                                application: second,
                            },
                            cx,
                        )
                    });
                }
                true
            }
            "applications-tab" => {
                self.tab = match first.as_deref() {
                    Some("Accepted") => Tab::Accepted,
                    Some("Refused") => Tab::Refused,
                    Some("Withdrawn") => Tab::Withdrawn,
                    Some("all") => Tab::All,
                    _ => Tab::Pending,
                };
                cx.notify();
                true
            }
            "applications-vote" => {
                let v = if first.as_deref() == Some("No") {
                    "No"
                } else {
                    "Yes"
                };
                self.vote(v, cx);
                true
            }
            "applications-note" => {
                self.add_note(arg.to_owned(), cx);
                true
            }
            "apply" => {
                if let Some(server) = server_of(self, cx, &first) {
                    let st = self.state.clone();
                    if let Some(handle) = cx.active_window() {
                        let _ = handle.update(cx, move |_, window, cx| {
                            apply::apply(&st, &server, second.as_deref(), None, window, cx)
                        });
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Loads the list when the server, the tab or the form changes.
    fn ensure(&mut self, server: &str, focus: Option<String>, cx: &mut Context<Self>) {
        if self.asked.as_ref().map(|a| a.0.as_str()) != Some(server) {
            self.list.clear();
            self.people.clear();
            self.members.clear();
            self.form.clear();
            self.tab = Tab::Pending;
        }
        let key = (server.to_owned(), self.tab, self.form.clone());
        if self.asked.as_ref() != Some(&key) {
            self.asked = Some(key);
            self.load(None, cx);
        }
        if self.focus != focus {
            self.focus = focus.clone();
            self.open_error = None;
            self.detail_error = None;
            self.picture = None;
            match focus {
                None => self.opened = None,
                Some(id) => {
                    let known = self.list.iter().find(|a| s(a, "_id") == id).cloned();
                    if let Some(a) = &known
                        && self.opened.as_ref().map(|o| s(&o.application, "_id"))
                            != Some(id.as_str())
                    {
                        let user = s(a, "user").to_owned();
                        self.opened = Some(View {
                            application: a.clone(),
                            user: self.people.get(&user).cloned(),
                            member: self.members.get(&user).cloned(),
                        });
                    }
                    let had = known.is_some();
                    let path = format!("/servers/{}/member_applications/{}", seg(server), seg(&id));
                    kit::load(
                        &self.state,
                        cx,
                        move |api| async move { api.get::<Value>(&path).await },
                        move |this: &mut Self, r, cx| {
                            if this.focus.as_deref() != Some(id.as_str()) {
                                return;
                            }
                            match r {
                                Ok(v) => this.opened = Some(View::of(&v)),
                                Err(e) => {
                                    if !had {
                                        this.open_error = Some(e)
                                    }
                                }
                            }
                            cx.notify();
                        },
                    );
                }
            }
        }
    }

    fn load(&mut self, after: Option<String>, cx: &mut Context<Self>) {
        let Some((server, tab, form)) = self.asked.clone() else {
            return;
        };
        self.loading = true;
        self.error = None;
        let mut query = vec![];
        if let Some(st) = tab.status() {
            query.push(format!("status={st}"));
        }
        if !form.is_empty() {
            query.push(format!("form={}", seg(&form)));
        }
        if let Some(a) = &after {
            query.push(format!("after={}", seg(a)));
        }
        let path = format!(
            "/servers/{}/member_applications{}{}",
            seg(&server),
            if query.is_empty() { "" } else { "?" },
            query.join("&")
        );
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.get::<Value>(&path).await },
            move |this: &mut Self, r, cx| {
                if this.asked.as_ref() != Some(&(server.clone(), tab, form.clone())) {
                    return;
                }
                this.loading = false;
                match r {
                    Ok(page) => {
                        if let Some(n) = page.get("pending").and_then(Value::as_u64) {
                            keep_pending(&server, n as usize, cx);
                        }
                        for u in page
                            .get("users")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            this.people.insert(s(u, "_id").to_owned(), u.clone());
                        }
                        for m in page
                            .get("members")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            if let Some(user) = m
                                .get("_id")
                                .and_then(|i| i.get("user"))
                                .and_then(Value::as_str)
                            {
                                this.members.insert(user.to_owned(), m.clone());
                            }
                        }
                        let got: Vec<Value> = page
                            .get("applications")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        let count = got.len();
                        if after.is_some() {
                            let seen: HashSet<String> =
                                this.list.iter().map(|a| s(a, "_id").to_owned()).collect();
                            let fresh: Vec<Value> = got
                                .into_iter()
                                .filter(|a| !seen.contains(s(a, "_id")))
                                .collect();
                            this.more = !fresh.is_empty() && count >= PAGE;
                            this.list.extend(fresh);
                        } else {
                            this.more = count > 0 && count >= PAGE;
                            this.list = got;
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `nameOf`: as the list sent them, else as the app knows them.
    pub(crate) fn name_of(&self, server: &str, user: &str, cx: &App) -> String {
        if let Some(n) = self
            .members
            .get(user)
            .map(|m| s(m, "nickname"))
            .filter(|n| !n.is_empty())
        {
            return n.to_owned();
        }
        if let Some(u) = self.people.get(user) {
            let n = if s(u, "display_name").is_empty() {
                s(u, "username")
            } else {
                s(u, "display_name")
            };
            if !n.is_empty() {
                return n.to_owned();
            }
        }
        person_name(self.state.read(cx), server, user)
    }

    /// `changed`: an application changed here.
    pub(crate) fn changed(&mut self, next: View, cx: &mut Context<Self>) {
        let id = s(&next.application, "_id").to_owned();
        for a in self.list.iter_mut() {
            if s(a, "_id") == id {
                *a = next.application.clone();
            }
        }
        self.opened = Some(next);
        if let Some((server, ..)) = self.asked.clone() {
            recount(&self.state, &server, cx);
        }
        cx.notify();
    }

    /// `run`: one request on the opened application.
    fn run(
        &mut self,
        path_end: &'static str,
        body: Value,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) {
        let (Some((server, ..)), Some(view)) = (self.asked.clone(), self.opened.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.detail_error = None;
        cx.notify();
        let path = format!(
            "/servers/{}/member_applications/{}/{}",
            seg(&server),
            seg(s(&view.application, "_id")),
            path_end
        );
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.post::<Value>(&path, &body).await },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(v) => {
                        this.changed(View::of(&v), cx);
                        if let Some(f) = then {
                            f(this, cx);
                        }
                    }
                    Err(e) => this.detail_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn vote(&mut self, vote: &str, cx: &mut Context<Self>) {
        self.run("vote", serde_json::json!({ "vote": vote }), None, cx);
    }

    pub(crate) fn add_note(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.run(
            "notes",
            serde_json::json!({ "text": text }),
            Some(Box::new(|this: &mut Self, cx: &mut Context<Self>| {
                // the box empties on the next frame, where the window is at hand
                this.clear_note = true;
                cx.notify();
            })),
            cx,
        );
    }

    pub(crate) fn decide(
        &mut self,
        accept: bool,
        reason: String,
        then: Then,
        cx: &mut Context<Self>,
    ) {
        let reason = reason.trim().to_owned();
        let body = if reason.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::json!({ "reason": reason })
        };
        self.run(
            if accept { "accept" } else { "refuse" },
            body,
            Some(then),
            cx,
        );
    }

    fn render_list(
        &mut self,
        server: &str,
        forms: &FormList,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        if let Some(e) = self.error.clone() {
            let this = cx.entity().downgrade();
            return super::problem_box()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(t("The applications could not be loaded.").into_owned()),
                )
                .child(div().child(e))
                .child(
                    parts::button(
                        &p,
                        "applications-retry",
                        t("Try again").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.load(None, cx));
                    }),
                )
                .into_any_element();
        }
        if self.loading && self.list.is_empty() {
            return rows_skeleton();
        }
        if self.list.is_empty() {
            return kit::empty_state(
                Art::Pending,
                if self.tab == Tab::Pending { t("No applications are waiting") } else { t("No applications here") }.into_owned(),
                Some(t("When members apply with one of the server's forms, their applications show up here.").into_owned()),
                None,
            )
            .into_any_element();
        }
        let mut rows = v_flex().w_full().gap(px(8.));
        for a in self.list.clone() {
            let id = s(&a, "_id").to_owned();
            let user = s(&a, "user").to_owned();
            let name = self.name_of(server, &user, cx);
            let name = if name.is_empty() {
                t("Someone").into_owned()
            } else {
                name
            };
            let title = Some(s(&a, "title").to_owned())
                .filter(|t| !t.is_empty())
                .or_else(|| {
                    forms
                        .form(s(&a, "form"))
                        .map(|f| s(f, "title").to_owned())
                        .filter(|t| !t.is_empty())
                });
            let mut line: Vec<String> = vec![];
            line.extend(title);
            let d = date(sent_at(&a), false);
            if !d.is_empty() {
                line.push(d);
            }
            if a.get("votes")
                .and_then(Value::as_array)
                .is_some_and(|v| !v.is_empty())
            {
                let (yes, no) = tally(&a);
                line.push(crate::ui::tf(
                    "Yes {0} · No {1}",
                    &[(yes as i64).into(), (no as i64).into()],
                ));
            }
            let small = line
                .iter()
                .map(|x| isolate(x))
                .collect::<Vec<_>>()
                .join(" · ");
            let avatar = crate::ui::avatar::avatar(
                person_avatar(self.state.read(cx), server, &user),
                36.,
                &p,
                None,
            );
            let st = self.state.clone();
            let sv = server.to_owned();
            rows = rows.child(
                hrow()
                    .id(SharedString::from(format!("application-row-{id}")))
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(60.))
                    .py(px(10.))
                    .px(px(14.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(tok::card_border())
                    .bg(tok::box_bg())
                    .shadow(kit::card_lift())
                    .hover(|d| d.bg(tok::card_bg_hover()))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let route = Route::ServerApplications {
                            server: sv.clone(),
                            application: Some(id.clone()),
                        };
                        st.update(cx, |s, cx| s.navigate(route, cx));
                    })
                    .child(avatar)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                kit::auto_dir(&name)
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary())
                                    .truncate(),
                            )
                            .child(
                                kit::start(div())
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary())
                                    .truncate()
                                    .child(small),
                            ),
                    )
                    .child(status_chip(s(&a, "status")))
                    .child(kit::icon("caret-right", 16., tok::fg_muted())),
            );
        }
        let more = self.more.then(|| {
            let this = cx.entity().downgrade();
            let last = self.list.last().map(|a| s(a, "_id").to_owned());
            let loading = self.loading;
            hrow().justify_center().child(
                parts::button(
                    &p,
                    "applications-more",
                    t("Load more").into_owned(),
                    Variant::Tonal,
                )
                .when(!loading, |b| {
                    b.on_click(move |_, _, cx| {
                        let last = last.clone();
                        let _ = this.update(cx, |v, cx| v.load(last, cx));
                    })
                }),
            )
        });
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(rows)
            .children(more)
            .into_any_element()
    }
}

/// `SkeletonRow` × 3
fn rows_skeleton() -> AnyElement {
    // `pulse 1.6s ease-in-out infinite` (lane motion)
    crate::ui::kit::skeleton::pulse(rows_skeleton_still(), "skeleton-rows")
}

fn rows_skeleton_still() -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(8.))
        .children((0..3).map(|_| {
            div()
                .w_full()
                .h(px(60.))
                .rounded(px(14.))
                .bg(tok::bg_raised())
        }))
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Route::ServerApplications {
            server,
            application,
        } = crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx))
        else {
            return div().into_any_element();
        };
        if self.clear_note {
            self.clear_note = false;
            self.note.update(cx, |i, cx| i.set_value("", window, cx));
        }
        let p = crate::ui::colors(cx);
        let word = t_ctx("server applications", "Applications").into_owned();
        {
            let s = self.state.read(cx);
            // a node without applications, or a server not known: away
            if !applications_available(s) || !s.store.servers.contains_key(&server) {
                let st = self.state.clone();
                let known = s.store.servers.contains_key(&server);
                cx.defer(move |cx| {
                    let route = if known {
                        Route::Server(server)
                    } else {
                        Route::Home
                    };
                    st.update(cx, |s, cx| {
                        if matches!(s.route, Route::ServerApplications { .. }) {
                            s.navigate(route, cx)
                        }
                    });
                });
                return div().into_any_element();
            }
            // `ApplicationsOff`
            if !applications_on(s, &server) {
                let manage = can_manage_server(s, &server);
                let st = self.state.clone();
                let sv = server.clone();
                return super::page()
                    .child(header().child(heading(word)))
                    .child(super::body(
                        "applications-off",
                        super::problem_box()
                            .gap(px(12.))
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .child(
                                div().child(t("Applications are off in this server.").into_owned()),
                            )
                            .when(manage, |d| {
                                d.child(
                                    parts::button(
                                        &p,
                                        "applications-off-settings",
                                        t("Open server settings").into_owned(),
                                        Variant::Filled,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            let target = SettingsTarget::Server {
                                                server: sv.clone(),
                                                page: "applications".into(),
                                            };
                                            st.update(cx, |s, cx| s.open_settings(target, cx));
                                        },
                                    ),
                                )
                            }),
                    ))
                    .into_any_element();
            }
        }

        let state_of_forms = forms_state(&self.state, &server, cx);
        let forms = self
            .store
            .read(cx)
            .forms(&server)
            .cloned()
            .unwrap_or_default();
        let reviewer = forms.reviewer();
        if state_of_forms == FormsState::Ready && reviewer && !forms.forms.is_empty() {
            self.ensure(&server, application.clone(), cx);
        }
        let reviewed: Vec<Value> = forms
            .forms
            .iter()
            .filter(|f| forms.manager || forms.reviews.iter().any(|r| r == s(f, "_id")))
            .cloned()
            .collect();
        let waiting = if reviewer {
            pending_count(&self.state, &server, cx).unwrap_or(0)
        } else {
            0
        };

        // the header: the tabs and the form filter, or the way back
        let header = match &application {
            Some(_) => {
                let st = self.state.clone();
                let sv = server.clone();
                let title = self
                    .opened
                    .as_ref()
                    .filter(|o| Some(s(&o.application, "_id")) == application.as_deref())
                    .map(|o| {
                        let u = s(&o.application, "user").to_owned();
                        let n = self.name_of(&server, &u, cx);
                        if n.is_empty() {
                            t_ctx("server applications", "Application").into_owned()
                        } else {
                            n
                        }
                    })
                    .unwrap_or_else(|| word.clone());
                header()
                    .child(
                        hrow()
                            .id("applications-back")
                            .flex_none()
                            .gap(px(6.))
                            .items_center()
                            .cursor_pointer()
                            .text_size(px(15.))
                            .text_color(tok::fg_secondary())
                            .hover(|d| d.text_color(tok::fg_primary()))
                            .on_click(move |_, _, cx| {
                                let route = Route::ServerApplications {
                                    server: sv.clone(),
                                    application: None,
                                };
                                st.update(cx, |s, cx| s.navigate(route, cx));
                            })
                            .child(word.clone())
                            .child(kit::icon("caret-right", 16., tok::fg_secondary())),
                    )
                    .child(
                        kit::auto_dir(&title)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(18.))
                            .font_weight(FontWeight(650.)),
                    )
            }
            None => {
                let mut tabs = super::list_tabs();
                for tab in [
                    Tab::Pending,
                    Tab::Accepted,
                    Tab::Refused,
                    Tab::Withdrawn,
                    Tab::All,
                ] {
                    let label = match tab.status() {
                        Some(st) => status_label(st),
                        None => t("All").into_owned(),
                    };
                    let this = cx.entity().downgrade();
                    tabs = tabs.child(
                        super::list_tab(
                            format!("applications-tab-{}", tab.id()),
                            label,
                            self.tab == tab,
                        )
                        .when(tab == Tab::Pending && waiting > 0, |d| {
                            d.child(kit::list_count(waiting))
                        })
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                v.tab = tab;
                                cx.notify();
                            });
                        }),
                    );
                }
                let filter = (reviewed.len() > 1).then(|| {
                    let current = if self.form.is_empty() {
                        t("All forms").into_owned()
                    } else {
                        reviewed
                            .iter()
                            .find(|f| s(f, "_id") == self.form)
                            .map(|f| s(f, "title").to_owned())
                            .unwrap_or_default()
                    };
                    let this = cx.entity().downgrade();
                    let chosen = self.form.clone();
                    let options: Vec<(String, String)> =
                        std::iter::once((String::new(), t("All forms").into_owned()))
                            .chain(
                                reviewed
                                    .iter()
                                    .map(|f| (s(f, "_id").to_owned(), s(f, "title").to_owned())),
                            )
                            .collect();
                    parts::select(
                        &p,
                        "applications-form",
                        current,
                        200.,
                        move |mut menu, _, _| {
                            for (id, label) in options.clone() {
                                let this = this.clone();
                                let checked = id == chosen;
                                menu =
                                    menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                                        move |_, _, cx| {
                                            let id = id.clone();
                                            let _ = this.update(cx, |v, cx| {
                                                v.form = id;
                                                cx.notify();
                                            });
                                        },
                                    ));
                            }
                            menu
                        },
                    )
                });
                header()
                    .child(heading(word.clone()))
                    .child(super::list_divider())
                    .child(tabs)
                    .children(filter)
            }
        };

        // the body
        let content: AnyElement = match state_of_forms {
            FormsState::Loading => rows_skeleton(),
            FormsState::Failed => {
                let st = self.state.clone();
                let sv = server.clone();
                super::problem_box()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(t("The applications could not be loaded.").into_owned()),
                    )
                    .child(
                        parts::button(
                            &p,
                            "applications-forms-retry",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| retry_forms(&st, &sv, cx)),
                    )
                    .into_any_element()
            }
            FormsState::Ready if !reviewer => {
                super::problem_box()
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .child(div().child(
                        t("Only this server's reviewers see its applications.").into_owned(),
                    ))
                    .into_any_element()
            }
            FormsState::Ready if forms.forms.is_empty() => {
                let manage = can_manage_server(self.state.read(cx), &server);
                let st = self.state.clone();
                let sv = server.clone();
                super::problem_box()
                    .gap(px(12.))
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .child(
                        div().child(
                            t("There is no application form yet. Make one, and members can apply.")
                                .into_owned(),
                        ),
                    )
                    .when(manage, |d| {
                        d.child(
                            parts::button(
                                &p,
                                "applications-setup",
                                t("Set up applications").into_owned(),
                                Variant::Filled,
                            )
                            .on_click(move |_, _, cx| {
                                let target = SettingsTarget::Server {
                                    server: sv.clone(),
                                    page: "applications".into(),
                                };
                                st.update(cx, |s, cx| s.open_settings(target, cx));
                            }),
                        )
                    })
                    .into_any_element()
            }
            FormsState::Ready => match &application {
                Some(id) => {
                    if let Some(view) = self
                        .opened
                        .clone()
                        .filter(|o| s(&o.application, "_id") == id)
                    {
                        let form = forms.form(s(&view.application, "form")).cloned();
                        detail::render(self, &server, &view, form.as_ref(), window, cx)
                    } else if let Some(e) = self.open_error.clone() {
                        super::problem_box()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child(t("This application could not be loaded.").into_owned()),
                            )
                            .child(div().child(e))
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .h(px(240.))
                            .rounded(px(16.))
                            .bg(tok::bg_raised())
                            .into_any_element()
                    }
                }
                None => self.render_list(&server, &forms, cx),
            },
        };

        super::page()
            .relative()
            .child(header)
            .child(super::body("applications-body", content))
            .children(detail::picture_overlay(self, cx))
            .into_any_element()
    }
}

//! Teams (proposal 0008): the web's `components/app/interface/teams/`
//! `MyTeams.tsx` (`/teams`: invites for you, your teams, the applications
//! you sent, Find a team and Create a team) as [`TeamsView`], and
//! `TeamsDiscover.tsx` (Discover's Teams tab: teams recruiting, by game and
//! region) as [`TeamsDiscover`].
//!
//! A team's own page (`TeamPage`, with its Wings and Manage tabs) and its
//! form (`TeamForm`) open in place of the list ([`TeamsPage`],
//! [`open_team`]): `super::team_page`, `super::team_manage`,
//! `super::team_form`.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Task, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::frame::square_avatar;
use super::home_kit::{self as kit, Art, hrow, icon, tok};
use super::settings::parts::{self, Variant};
use crate::state::{AppState, Phase, Route, StateEvent};

/// `TEAM_LIMITS.teamsPerUser`
const TEAMS_PER_USER: i64 = 3;

/// `REGION_CHOICES`
pub(crate) const REGIONS: &[&str] = &["All", "Europe", "NorthAmerica", "SouthAmerica", "Mena", "Africa", "Asia", "Oceania"];

/// `PLAY_LANGUAGES` (`TEAM_LANGUAGES`): the languages a team can play in.
pub(crate) const PLAY_LANGUAGES: &[&str] = &[
    "ar", "en", "es", "pt", "fr", "de", "it", "nl", "pl", "ru", "uk", "tr", "fa", "ur", "hi", "id", "vi", "th", "zh", "ja", "ko",
];

/// A region's name (`useRegionName`).
pub(crate) fn region_label(value: &str) -> String {
    match value {
        "All" => t_ctx("world region", "All regions"),
        "Europe" => t_ctx("world region", "Europe"),
        "NorthAmerica" => t_ctx("world region", "North America"),
        "SouthAmerica" => t_ctx("world region", "South America"),
        "Mena" => t_ctx("world region", "Middle East & North Africa"),
        "Africa" => t_ctx("world region", "Africa"),
        "Asia" => t_ctx("world region", "Asia"),
        "Oceania" => t_ctx("world region", "Oceania"),
        other => return other.to_owned(),
    }
    .into_owned()
}

pub(crate) fn role_label(value: &str) -> String {
    match value {
        "Captain" => t_ctx("team role", "Captain"),
        "CoCaptain" => t_ctx("team role", "Co-captain"),
        "Member" => t_ctx("team role", "Member"),
        other => return other.to_owned(),
    }
    .into_owned()
}

pub(crate) fn request_status(value: &str) -> String {
    match value {
        "Pending" => t_ctx("team request", "Waiting"),
        "Accepted" => t_ctx("team request", "Accepted"),
        "Refused" => t_ctx("team request", "Refused"),
        "Withdrawn" => t_ctx("team request", "Withdrawn"),
        other => return other.to_owned(),
    }
    .into_owned()
}

/// `listOf(answer, key…)`: an array, or the first of the keys that is one.
pub(crate) fn list_of(answer: &Value, keys: &[&str]) -> Vec<Value> {
    if let Value::Array(a) = answer {
        return a.clone();
    }
    keys.iter()
        .find_map(|k| answer.get(*k).and_then(|v| v.as_array()).cloned())
        .unwrap_or_default()
}

/// A team's logo or banner (`teamFileUrl`): an id or a file object.
pub(crate) fn team_file(s: &AppState, team: &Value, key: &str, bucket: &str) -> Option<String> {
    super::team_page::crest::team_file(s, team, key, bucket)
}

/// Which page of Teams to show: the list, a team (on a tab), or the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TeamsPage {
    /// `/teams`
    List,
    /// `/team/:id`
    Team(String),
    /// `/team/:id/wings`
    Wings(String),
    /// `/team/:id/manage`
    Manage(String),
    /// `/team/:id/edit`
    Edit(String),
    /// `/teams/new`
    New,
}

/// The page Teams shows when it is drawn next.
struct OpenTeam(Option<TeamsPage>);
impl gpui::Global for OpenTeam {}

/// Opens Teams on `page` (a team's page, its tabs, the form, or the list).
pub fn open_team(state: &Entity<AppState>, cx: &mut App, page: TeamsPage) {
    cx.set_global(OpenTeam(Some(page)));
    state.update(cx, |s, cx| s.navigate(Route::Teams, cx));
    cx.refresh_windows();
}

/// `TeamLogo`: the logo, else its crest, else the monogram on its colour.
pub(crate) fn team_logo(s: &AppState, team: Option<&Value>, size: f32) -> AnyElement {
    match team {
        Some(t) => super::team_page::crest::team_avatar(s, t, size, None),
        None => square_avatar(None, "?", size),
    }
}

/// `TeamShortTag`: `[TAG]` after the name.
pub(crate) fn short_tag(team: Option<&Value>) -> Option<AnyElement> {
    let tag = team.and_then(|t| kit::js(t, "tag")).filter(|t| !t.is_empty())?;
    Some(
        div()
            .flex_none()
            .px(px(6.))
            .rounded(px(6.))
            .bg(tok::slate1())
            .text_size(px(12.))
            .line_height(px(18.))
            .font_weight(FontWeight::BOLD)
            .text_color(tok::fg_secondary())
            .child(tag.to_owned())
            .into_any_element(),
    )
}

// ------------------------------------------------------------- my teams

/// A page shown in place of the list.
enum Sub {
    Team(Entity<super::team_page::TeamPageView>),
    Form(Entity<super::team_form::TeamForm>),
}

pub struct TeamsView {
    state: Entity<AppState>,
    sub: Option<Sub>,
    teams: Option<Vec<(Value, String)>>,
    requests: Vec<Value>,
    error: Option<String>,
    busy: Option<String>,
    loaded: bool,
}

impl TeamsView {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |this: &mut Self, _, cx| this.ensure_loaded(cx)).detach();
        cx.subscribe(&state, |this: &mut Self, _, ev: &StateEvent, cx| {
            if let StateEvent::Dev(d) = ev
                && d.name == "teams-reload"
            {
                this.load(cx);
            }
        })
        .detach();
        let mut this = Self {
            state,
            sub: None,
            teams: None,
            requests: vec![],
            error: None,
            busy: None,
            loaded: false,
        };
        this.ensure_loaded(cx);
        this
    }

    fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if self.loaded {
            return;
        }
        let s = self.state.read(cx);
        if s.phase != Phase::Ready || s.api.is_none() {
            return;
        }
        self.loaded = true;
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let (mine, open) = futures::join!(api.teams_of_user(&me), api.teams_my_requests());
                Ok::<_, zrzur_core::ApiError>((mine?, open?))
            },
            |this: &mut Self, r, cx| {
                match r {
                    Ok((mine, open)) => {
                        // the role of each: on the team row, or in the members
                        let roles: Vec<(String, String)> = list_of(&mine, &["members", "memberships"])
                            .iter()
                            .filter_map(|m| {
                                let team = m.get("_id").and_then(|i| kit::js(i, "team")).or_else(|| kit::js(m, "team"))?;
                                Some((team.to_owned(), kit::js(m, "role").unwrap_or("Member").to_owned()))
                            })
                            .collect();
                        let teams = list_of(&mine, &["teams"])
                            .into_iter()
                            .map(|row| {
                                let team = row.get("team").filter(|t| t.is_object()).cloned().unwrap_or_else(|| row.clone());
                                let id = kit::js(&team, "_id").unwrap_or_default().to_owned();
                                let role = kit::js(&row, "role")
                                    .map(str::to_owned)
                                    .or_else(|| roles.iter().find(|(t, _)| *t == id).map(|(_, r)| r.clone()))
                                    .unwrap_or_else(|| "Member".into());
                                (team, role)
                            })
                            .collect();
                        this.teams = Some(teams);
                        // requests carry their team (`team_info`)
                        let infos = list_of(&open, &["teams"]);
                        this.requests = list_of(&open, &["requests"])
                            .into_iter()
                            .filter(|r| kit::js(r, "status") == Some("Pending"))
                            .map(|mut r| {
                                if r.get("team_info").is_none_or(|v| v.is_null()) {
                                    let info = match r.get("team") {
                                        Some(t @ Value::Object(_)) => Some(t.clone()),
                                        Some(Value::String(id)) => infos.iter().find(|t| kit::js(t, "_id") == Some(id.as_str())).cloned(),
                                        _ => None,
                                    };
                                    if let (Some(info), Some(o)) = (info, r.as_object_mut()) {
                                        o.insert("team_info".into(), info);
                                    }
                                }
                                r
                            })
                            .collect();
                        this.error = None;
                    }
                    Err(e) => {
                        this.error = Some(e);
                        if this.teams.is_none() {
                            this.teams = Some(vec![]);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    fn act(&mut self, id: String, action: &'static str, cx: &mut Context<Self>) {
        self.busy = Some(id.clone());
        self.error = None;
        cx.notify();
        let rid = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                match action {
                    "accept" => api.teams_accept_invite(&rid).await,
                    "decline" => api.teams_decline(&rid).await,
                    _ => api.teams_withdraw(&rid).await,
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(_) => this.load(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn person_row(&self, request: &Value, sub: String, actions: AnyElement, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let team = request.get("team_info").filter(|t| t.is_object());
        let name = team
            .and_then(|t| kit::js(t, "name"))
            .map(str::to_owned)
            .unwrap_or_else(|| t("A team").into_owned());
        hrow()
            .gap(px(12.))
            .items_center()
            .py(px(8.))
            .child(team_logo(s, team, 40.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                kit::auto_dir(&name)
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .children(short_tag(team)),
                    )
                    .child(kit::start(div().text_size(px(13.)).text_color(tok::fg_muted()).child(sub))),
            )
            .child(actions)
            .into_any_element()
    }
}

fn boxed(title: String, body: AnyElement) -> AnyElement {
    v_flex()
        .gap(px(8.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
        .child(kit::start(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(title)))
        .child(body)
        .into_any_element()
}

impl TeamsView {
    /// Shows `page` in place of the list (or the list again).
    fn show(&mut self, page: TeamsPage, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.state.clone();
        self.sub = match page.clone() {
            TeamsPage::List => {
                self.load(cx);
                None
            }
            TeamsPage::New => Some(Sub::Form(cx.new(|cx| super::team_form::TeamForm::new(st, None, window, cx)))),
            TeamsPage::Edit(id) => Some(Sub::Form(cx.new(|cx| super::team_form::TeamForm::new(st, Some(id), window, cx)))),
            TeamsPage::Team(id) | TeamsPage::Wings(id) | TeamsPage::Manage(id) => {
                let tab = match &page {
                    TeamsPage::Wings(_) => super::team_page::Tab::Wings,
                    TeamsPage::Manage(_) => super::team_page::Tab::Manage,
                    _ => super::team_page::Tab::Overview,
                };
                match &self.sub {
                    Some(Sub::Team(v)) if v.read(cx).team_id() == id => {
                        v.update(cx, |v, cx| v.set_tab(tab, cx));
                        return;
                    }
                    _ => Some(Sub::Team(cx.new(|cx| super::team_page::TeamPageView::new(st, id, tab, window, cx)))),
                }
            }
        };
        cx.notify();
    }
}

impl Render for TeamsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(page) = cx.try_global::<OpenTeam>().and_then(|o| o.0.clone()) {
            cx.set_global(OpenTeam(None));
            self.show(page, window, cx);
        }
        // (lane pagesx) `TeamsOff`
        if !super::pages::teams_off::teams_available(&self.state, cx) {
            return super::pages::teams_off::teams_off();
        }
        match &self.sub {
            Some(Sub::Team(v)) => return div().size_full().child(v.clone()).into_any_element(),
            Some(Sub::Form(v)) => return div().size_full().child(v.clone()).into_any_element(),
            None => {}
        }
        let p = super::colors(cx);
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        let count = self.teams.as_ref().map(|t| t.len()).unwrap_or(0) as i64;
        let at_limit = count >= TEAMS_PER_USER;
        let view = cx.entity();

        let st = self.state.clone();
        let find = parts::button(&p, "teams-find", t("Find a team").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
            super::discover::open_on(cx, super::discover::Tab::Teams);
            st.update(cx, |s, cx| s.navigate(Route::Discover, cx));
        });
        let st = self.state.clone();
        let create = parts::button(&p, "teams-create", t("Create a team").into_owned(), Variant::Filled)
            .when(at_limit, |d| d.opacity(0.5))
            .on_click(move |_, _, cx| {
                if !at_limit {
                    open_team(&st, cx, TeamsPage::New);
                }
            });
        let header = kit::page_header("users-three")
            .child(kit::header_title(t("Teams").into_owned(), 16.))
            .child(div().flex_1())
            .child(find)
            .child(create);

        let mut body = v_flex().w_full().max_w(px(960.)).mx_auto().p(px(24.)).gap(px(24.));
        if let Some(e) = &self.error {
            body = body.child(kit::start(div().text_size(px(14.)).text_color(tok::danger()).child(e.clone())));
        }

        let invites: Vec<&Value> = self
            .requests
            .iter()
            .filter(|r| kit::js(r, "kind") == Some("Invite") && kit::js(r, "user") == Some(me.as_str()))
            .collect();
        let applications: Vec<&Value> = self
            .requests
            .iter()
            .filter(|r| kit::js(r, "kind") == Some("Application") && kit::js(r, "user") == Some(me.as_str()))
            .collect();
        let busy = self.busy.is_some();

        if !invites.is_empty() {
            let mut list = v_flex();
            for r in invites {
                let id = kit::js(r, "_id").unwrap_or_default().to_owned();
                let by = kit::js(r, "by")
                    .map(|b| self.state.read(cx).store.display_name(b, None))
                    .unwrap_or_default();
                let (v1, v2, id1, id2) = (view.clone(), view.clone(), id.clone(), id.clone());
                let actions = hrow()
                    .gap(px(8.))
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("team-accept-{id}")),
                            t("Join").into_owned(),
                            Variant::Filled,
                        )
                        .when(busy, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            v1.update(cx, |this, cx| {
                                if this.busy.is_none() {
                                    this.act(id1.clone(), "accept", cx)
                                }
                            })
                        }),
                    )
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("team-decline-{id}")),
                            t("Decline").into_owned(),
                            Variant::Tonal,
                        )
                        .when(busy, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            v2.update(cx, |this, cx| {
                                if this.busy.is_none() {
                                    this.act(id2.clone(), "decline", cx)
                                }
                            })
                        }),
                    )
                    .into_any_element();
                let sub = kit::plain(&super::tf("Invited by <0>{0}</0>", &[kit::s(by)]));
                list = list.child(self.person_row(r, sub, actions, cx));
            }
            body = body.child(boxed(t("Invites").into_owned(), list.into_any_element()));
        }

        // your teams, as cards
        let mut mine = v_flex().gap(px(12.)).child(
            hrow()
                .items_baseline()
                .justify_between()
                .child(kit::start(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child(t("Your teams").into_owned()),
                ))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(tok::fg_muted())
                        .child(crate::ui::dir_text::says_line(super::tf("{0} of {1}", &[kit::n(count), kit::n(TEAMS_PER_USER)]))),
                ),
        );
        mine = match &self.teams {
            None => mine.child(v_flex().items_center().py(px(24.)).child(kit::progress())),
            Some(list) if list.is_empty() => {
                mine.child(kit::start(div().py(px(16.)).text_size(px(14.)).text_color(tok::fg_muted()).child(
                    t("You're not in a team yet. Create one, or find one that is recruiting.").into_owned(),
                )))
            }
            Some(list) => {
                let cols = ((f32::from(window.viewport_size().width) - 332. - 48.) / 312.)
                    .floor()
                    .clamp(1., 3.) as u16;
                let mut grid = div().grid().grid_cols(cols).gap(px(12.));
                for (team, role) in list {
                    grid = grid.child(self.team_card(team, role, cx));
                }
                mine.child(grid)
            }
        };
        if at_limit {
            mine = mine.child(kit::start(div().text_size(px(13.)).text_color(tok::fg_muted()).child(crate::ui::dir_text::says(super::tf(
                "{0, plural, one {A person can be in up to # team.} other {A person can be in up to # teams.}}",
                &[kit::n(TEAMS_PER_USER)],
            )))));
        }
        body = body.child(mine);

        if !applications.is_empty() {
            let mut list = v_flex();
            for r in applications {
                let id = kit::js(r, "_id").unwrap_or_default().to_owned();
                let v = view.clone();
                let id1 = id.clone();
                let actions = parts::button(
                    &p,
                    SharedString::from(format!("team-withdraw-{id}")),
                    t("Withdraw").into_owned(),
                    Variant::Tonal,
                )
                .when(busy, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        if this.busy.is_none() {
                            this.act(id1.clone(), "withdraw", cx)
                        }
                    })
                })
                .into_any_element();
                let sub = request_status(kit::js(r, "status").unwrap_or("Pending"));
                list = list.child(self.person_row(r, sub, actions, cx));
            }
            body = body.child(boxed(t("Applications sent").into_owned(), list.into_any_element()));
        }

        v_flex()
            .size_full()
            .bg(tok::bg_page())
            .text_color(tok::fg_primary())
            .child(header)
            .child(div().id("teams-scroll").flex_1().min_h_0().overflow_y_scroll().child(body))
            .into_any_element()
    }
}

impl TeamsView {
    /// A team of yours: a 64 px banner, the 56 px logo, name and tag, your
    /// role, its members, and a caret.
    fn team_card(&self, team: &Value, role: &str, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let id = kit::js(team, "_id").unwrap_or_default().to_owned();
        let name = kit::js(team, "name").unwrap_or_default().to_owned();
        let banner = team_file(s, team, "banner", "banners");
        let members = team.get("member_count").and_then(|m| m.as_i64()).unwrap_or(0);
        let home = team.get("home").and_then(|h| kit::js(h, "name")).map(str::to_owned);
        let tid = id.clone();
        let st = self.state.clone();
        v_flex()
            .id(SharedString::from(format!("team-card-{id}")))
            .overflow_hidden()
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .cursor_pointer()
            .hover(|d| d.bg(tok::card_bg_hover()).border_color(tok::border_strong()))
            .on_click(move |_, _, cx| open_team(&st, cx, TeamsPage::Team(tid.clone())))
            .child(
                div()
                    .h(px(64.))
                    .bg(tok::hex(0x141B3A))
                    .when_some(banner, |d, url| d.child(img(url).size_full().object_fit(ObjectFit::Cover))),
            )
            .child(
                hrow()
                    .gap(px(12.))
                    .items_center()
                    .p(px(12.))
                    .child(team_logo(s, Some(team), 56.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                hrow()
                                    .gap(px(6.))
                                    .items_center()
                                    .child(
                                        kit::auto_dir(&name)
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .children(short_tag(Some(team))),
                            )
                            .child(
                                hrow()
                                    .gap(px(8.))
                                    .items_center()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child(
                                        div()
                                            .px(px(8.))
                                            .rounded(px(999.))
                                            .bg(if role == "Captain" { tok::accent_14() } else { tok::slate1() })
                                            .text_color(if role == "Captain" {
                                                tok::accent_text()
                                            } else {
                                                tok::fg_secondary()
                                            })
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .line_height(px(20.))
                                            .child(role_label(role)),
                                    )
                                    .when(members > 0, |d| {
                                        d.child(crate::ui::dir_text::says(super::tf("{0, plural, one {# member} other {# members}}", &[kit::n(members)])))
                                    })
                                    .when_some(home, |d, h| d.child(kit::auto_dir(&h).truncate())),
                            ),
                    )
                    .child(icon("caret-right", 18., tok::fg_muted())),
            )
            .into_any_element()
    }
}

// ------------------------------------------------------- teams discover

/// Discover's Teams tab: "Teams looking for players", the regions as words,
/// the featured ones, the rest, Load more.
pub struct TeamsDiscover {
    state: Entity<AppState>,
    game: String,
    region: String,
    /// `language`: one of `PLAY_LANGUAGES`, or any
    language: String,
    teams: Option<Vec<Value>>,
    next: Option<String>,
    error: Option<String>,
    loading_more: bool,
    /// Your pending requests, for Applied / Invited on the cards
    mine: Vec<Value>,
    latest: u64,
    timer: Option<Task<()>>,
}

impl TeamsDiscover {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            game: String::new(),
            region: String::new(),
            language: String::new(),
            teams: None,
            next: None,
            error: None,
            loading_more: false,
            mine: vec![],
            latest: 0,
            timer: None,
        };
        cx.subscribe(&this.state, |this: &mut Self, _, ev: &StateEvent, cx| {
            if let StateEvent::Dev(d) = ev
                && d.name == "teams-language"
            {
                this.language = if d.arg == "any" { String::new() } else { d.arg.clone() };
                this.load(None, cx);
            }
        })
        .detach();
        this.load(None, cx);
        kit::load(
            &this.state,
            cx,
            |api| async move { api.teams_my_requests().await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.mine = list_of(&v, &["requests"]);
                    cx.notify();
                }
            },
        );
        this
    }

    /// The game typed in Discover's search (after a 350 ms pause).
    pub fn set_game(&mut self, game: String, cx: &mut Context<Self>) {
        self.game = game;
        self.timer = Some(cx.spawn(async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
            let _ = this.update(cx, |this, cx| this.load(None, cx));
        }));
    }

    fn load(&mut self, after: Option<String>, cx: &mut Context<Self>) {
        self.latest += 1;
        let ask = self.latest;
        let append = after.is_some();
        if append {
            self.loading_more = true;
        }
        let pairs: Vec<(&'static str, Option<String>)> = vec![
            ("game", (!self.game.trim().is_empty()).then(|| self.game.trim().to_owned())),
            ("region", (!self.region.is_empty()).then(|| self.region.clone())),
            ("language", (!self.language.is_empty()).then(|| self.language.clone())),
            ("after", after),
        ];
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.teams_discover(&pairs).await },
            move |this: &mut Self, r, cx| {
                if ask != this.latest {
                    return;
                }
                this.loading_more = false;
                match r {
                    Ok(v) => {
                        let page = list_of(&v, &["teams"]);
                        this.next = kit::js(&v, "next").map(str::to_owned);
                        let list = if append {
                            let mut all = this.teams.take().unwrap_or_default();
                            all.extend(page);
                            all
                        } else {
                            // `recruitingOrder`: featured first
                            let (mut f, rest): (Vec<Value>, Vec<Value>) = page
                                .into_iter()
                                .partition(|t| t.get("featured").and_then(|x| x.as_bool()).unwrap_or(false));
                            f.extend(rest);
                            f
                        };
                        this.teams = Some(list);
                        this.error = None;
                    }
                    Err(e) => {
                        this.error = Some(e);
                        if this.teams.is_none() {
                            this.teams = Some(vec![]);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    /// `teamStanding`
    fn standing(&self, team: &Value, me: &str) -> &'static str {
        let id = kit::js(team, "_id").unwrap_or_default();
        if team.get("chat").is_some_and(|c| !c.is_null()) || kit::js(team, "captain") == Some(me) {
            return "member";
        }
        let pending: Vec<&Value> = self
            .mine
            .iter()
            .filter(|r| kit::js(r, "team") == Some(id) && kit::js(r, "status") == Some("Pending"))
            .collect();
        if pending.iter().any(|r| kit::js(r, "kind") == Some("Invite")) {
            "invited"
        } else if pending.iter().any(|r| kit::js(r, "kind") == Some("Application")) {
            "applied"
        } else {
            "none"
        }
    }

    fn card(&self, team: &Value, me: &str, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let p = super::colors(cx);
        let id = kit::js(team, "_id").unwrap_or_default().to_owned();
        let name = kit::js(team, "name").unwrap_or_default().to_owned();
        let about = team
            .get("recruiting")
            .and_then(|r| kit::js(r, "note"))
            .filter(|n| !n.is_empty())
            .or_else(|| kit::js(team, "description"))
            .unwrap_or_default()
            .to_owned();
        let games: Vec<String> = team
            .get("games")
            .and_then(|g| g.as_array())
            .into_iter()
            .flatten()
            .filter_map(|g| g.as_str().map(str::to_owned))
            .collect();
        let region = kit::js(team, "region").map(region_label);
        let language = team
            .get("languages")
            .and_then(|l| l.as_array())
            .and_then(|l| l.first())
            .and_then(|l| l.as_str())
            .map(super::discover::language_label);
        let members = team.get("member_count").and_then(|m| m.as_i64()).unwrap_or(0);
        let featured = team.get("featured").and_then(|x| x.as_bool()).unwrap_or(false);
        let banner = team_file(s, team, "banner", "banners");
        let rtl = super::is_rtl();
        let standing = self.standing(team, me);

        let mut tags = div().flex().flex_wrap().gap(px(4.));
        for g in games.iter().take(5) {
            tags = tags.child(
                hrow()
                    .h(px(22.))
                    .px(px(8.))
                    .items_center()
                    .rounded(px(999.))
                    .bg(tok::fg_5())
                    .text_size(px(12.))
                    .text_color(tok::fg_secondary())
                    .child(div().text_color(tok::fg_muted()).child("#"))
                    .child(g.clone()),
            );
        }
        let mut meta = hrow().gap(px(10.)).text_size(px(12.)).text_color(tok::fg_muted());
        if let Some(r) = region {
            meta = meta.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(icon("globe", 14., tok::fg_muted()))
                    .child(r),
            );
        }
        if let Some(l) = language {
            meta = meta.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(icon("translate", 14., tok::fg_muted()))
                    .child(l),
            );
        }
        let action = match standing {
            "member" => t("Open"),
            "applied" => t_ctx("team request", "Waiting"),
            "invited" => t("Invites"),
            _ => t("Apply"),
        };
        let tid = id.clone();
        let st = self.state.clone();
        v_flex()
            .id(SharedString::from(format!("discover-team-{id}")))
            .relative()
            .min_w_0()
            .min_h(px(360.))
            .overflow_hidden()
            .rounded(px(16.))
            .border_1()
            .border_color(if featured {
                tok::rgba(224, 25, 95, 0.55)
            } else {
                tok::card_border()
            })
            .bg(tok::box_bg())
            .shadow(kit::card_lift())
            .cursor_pointer()
            .hover(|d| d.bg(tok::card_bg_hover()).border_color(tok::border_strong()))
            .on_click(move |_, _, cx| open_team(&st, cx, TeamsPage::Team(tid.clone())))
            .child(
                div()
                    .relative()
                    .h(px(100.))
                    .bg(tok::hex(0x141B3A))
                    .when_some(banner, |d, url| d.child(img(url).size_full().object_fit(ObjectFit::Cover)))
                    .child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .when(!rtl, |d| d.right(px(8.)))
                            .when(rtl, |d| d.left(px(8.)))
                            .h(px(24.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .rounded(px(999.))
                            .bg(tok::bg_raised())
                            .border_1()
                            .border_color(tok::border_soft())
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .child(t("Recruiting").into_owned()),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(70.))
                    .when(!rtl, |d| d.left(px(8.)))
                    .when(rtl, |d| d.right(px(8.)))
                    .p(px(4.))
                    .rounded(px(18.))
                    .bg(tok::box_bg())
                    .child(team_logo(s, Some(team), 52.)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .gap(px(6.))
                    .pt(px(38.))
                    .px(px(12.))
                    .pb(px(12.))
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                kit::auto_dir(&name)
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .children(short_tag(Some(team))),
                    )
                    .child(meta)
                    .child(if about.is_empty() {
                        kit::start(
                            div()
                                .text_size(px(13.))
                                .text_color(tok::fg_muted())
                                .child(t("No description yet.").into_owned()),
                        )
                    } else {
                        kit::auto_dir(&about)
                            .line_clamp(3)
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(tok::fg_secondary())
                    })
                    .when(!games.is_empty(), |d| d.child(tags))
                    .child(div().flex_1())
                    .child(
                        hrow()
                            .items_center()
                            .justify_between()
                            .child(
                                hrow()
                                    .gap(px(6.))
                                    .items_center()
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary())
                                    .child(icon("users", 16., tok::fg_secondary()))
                                    .child(crate::ui::dir_text::says(super::tf("{0, plural, one {# member} other {# members}}", &[kit::n(members)]))),
                            )
                            .child(parts::button(
                                &p,
                                SharedString::from(format!("team-open-{id}")),
                                action.into_owned(),
                                Variant::Tonal,
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Render for TeamsDiscover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::colors(cx);
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        let view = cx.entity();
        let mut out = v_flex().gap(px(16.));
        out = out.child(
            v_flex()
                .gap(px(8.))
                .py(px(24.))
                .px(px(24.))
                .rounded(px(20.))
                .bg(tok::hex(0x141B3A))
                .child(kit::start(
                    div()
                        .text_size(px(36.))
                        .line_height(px(44.))
                        .font_weight(FontWeight::BOLD)
                        .child(kit::plain(&t("Teams looking for <0>players</0>"))),
                ))
                .child(kit::start(
                    div()
                        .text_size(px(15.))
                        .text_color(tok::fg_secondary())
                        .child(crate::ui::dir_text::says(t("Open a team to apply, or start your own."))),
                )),
        );
        let mut words = div()
            .flex()
            .flex_wrap()
            .gap_x(px(16.))
            .gap_y(px(4.))
            .when(super::is_rtl(), |d| d.flex_row_reverse());
        for value in REGIONS {
            let current = self.region == if *value == "All" { "" } else { value };
            let v = view.clone();
            words = words.child(
                div()
                    .id(SharedString::from(format!("team-region-{value}")))
                    .cursor_pointer()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if current { tok::fg_primary() } else { tok::fg_muted() })
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.region = if *value == "All" { String::new() } else { (*value).to_owned() };
                            this.load(None, cx);
                        })
                    })
                    .child(if *value == "All" {
                        t("All").into_owned()
                    } else {
                        region_label(value)
                    }),
            );
        }
        // the language: a word with a list (`WordMenu`)
        words = words.child(self.language_menu(cx));
        out = out.child(words);

        let cols = {
            let w = f32::from(window.viewport_size().width);
            if w >= 1100. {
                4
            } else if w >= 900. {
                3
            } else {
                2
            }
        };
        match &self.teams {
            None => out = out.child(v_flex().items_center().py(px(36.)).child(kit::progress())),
            Some(list) if list.is_empty() && self.error.is_some() => {
                out = out.child(kit::start(
                    div().text_color(tok::danger()).child(self.error.clone().unwrap_or_default()),
                ));
            }
            Some(list) if list.is_empty() => {
                let filtered = !self.game.trim().is_empty() || !self.region.is_empty() || !self.language.is_empty();
                let st = self.state.clone();
                let create = parts::button(&p, "teams-empty-create", t("Create a team").into_owned(), Variant::Tonal)
                    .on_click(move |_, _, cx| open_team(&st, cx, TeamsPage::New))
                    .into_any_element();
                out = out.child(kit::empty_state(
                    Art::Communities,
                    if filtered {
                        t("No team matches these filters.")
                    } else {
                        t("No team is recruiting right now.")
                    }
                    .into_owned(),
                    Some(t("Own a server? Make a team for it and recruit players here.").into_owned()),
                    Some(create),
                ));
            }
            Some(list) => {
                let featured: Vec<&Value> = list
                    .iter()
                    .filter(|t| t.get("featured").and_then(|x| x.as_bool()).unwrap_or(false))
                    .collect();
                let strip = featured.len() >= 2;
                if strip {
                    let mut grid = div().grid().grid_cols(cols).gap(px(8.));
                    for team in &featured {
                        grid = grid.child(self.card(team, &me, cx));
                    }
                    out = out.child(
                        v_flex()
                            .gap(px(8.))
                            .child(
                                hrow()
                                    .gap(px(8.))
                                    .items_center()
                                    .child(icon("seal-check", 20., tok::accent_text()))
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(t("Featured teams").into_owned()),
                                    ),
                            )
                            .child(grid),
                    );
                }
                let mut grid = div().grid().grid_cols(cols).gap(px(8.));
                for team in list
                    .iter()
                    .filter(|t| !strip || !t.get("featured").and_then(|x| x.as_bool()).unwrap_or(false))
                {
                    grid = grid.child(self.card(team, &me, cx));
                }
                out = out.child(grid);
                if let Some(next) = self.next.clone() {
                    let v = view.clone();
                    out = out.child(
                        hrow().justify_center().child(
                            parts::button(&p, "teams-more", t("Load more").into_owned(), Variant::Tonal)
                                .when(self.loading_more, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    let next = next.clone();
                                    v.update(cx, |this, cx| {
                                        if !this.loading_more {
                                            this.load(Some(next), cx)
                                        }
                                    })
                                }),
                        ),
                    );
                }
            }
        }
        out
    }
}

impl TeamsDiscover {
    /// `WordMenu` for the language: the chosen one's name (or "Any
    /// language") with a caret; the list opens under it.
    fn language_menu(&self, cx: &Context<Self>) -> AnyElement {
        use gpui_component::button::{Button, ButtonVariants as _};
        use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
        let chosen = !self.language.is_empty();
        let label = if chosen {
            super::language_names::language_name(&self.language)
        } else {
            t("Any language").into_owned()
        };
        let me = cx.entity().downgrade();
        let current = self.language.clone();
        Button::new("discover-team-language")
            .ghost()
            .p_0()
            .h(px(28.))
            .child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if chosen { tok::fg_primary() } else { tok::fg_muted() })
                    .child(kit::auto_dir(&label))
                    .child(icon("caret-down", 16., if chosen { tok::fg_primary() } else { tok::fg_muted() })),
            )
            .dropdown_menu(move |mut menu, _, _| {
                let options = std::iter::once(String::new()).chain(PLAY_LANGUAGES.iter().map(|c| (*c).to_owned()));
                for code in options {
                    let name = if code.is_empty() {
                        t("Any language").into_owned()
                    } else {
                        super::language_names::language_name(&code)
                    };
                    let me = me.clone();
                    let checked = code == current;
                    menu = menu.item(PopupMenuItem::new(name).checked(checked).on_click(move |_, _, cx| {
                        let code = code.clone();
                        let _ = me.update(cx, |this, cx| {
                            this.language = code;
                            this.load(None, cx);
                        });
                    }));
                }
                menu
            })
            .into_any_element()
    }
}

/// Development commands: `teams` opens Your teams; `team <id>`,
/// `team-wings <id>`, `team-manage <id>`, `team-edit <id>` a team's page;
/// `team-new` the form; `teams-language <code>` filters Discover's Teams tab
/// (through the state's dev event, see [`TeamsDiscover`]).
pub fn dev(cmd: &str, arg: &str, state: &Entity<AppState>, cx: &mut App) -> bool {
    let page = match cmd {
        "teams" => TeamsPage::List,
        "team" => TeamsPage::Team(arg.trim().to_owned()),
        "team-wings" => TeamsPage::Wings(arg.trim().to_owned()),
        "team-manage" => TeamsPage::Manage(arg.trim().to_owned()),
        "team-edit" => TeamsPage::Edit(arg.trim().to_owned()),
        "team-new" => TeamsPage::New,
        _ => return false,
    };
    open_team(state, cx, page);
    true
}

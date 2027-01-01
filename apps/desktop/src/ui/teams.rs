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
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Task, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::frame::square_avatar;
use super::home_kit::{self as kit, hrow, icon, tok};
use super::settings::parts::{self, Variant};
use crate::state::{AppState, Phase, Route, StateEvent};

/// `TEAM_LIMITS.teamsPerUser`
const TEAMS_PER_USER: i64 = 3;

/// `REGION_CHOICES`
pub(crate) const REGIONS: &[&str] = &[
    "All",
    "Europe",
    "NorthAmerica",
    "SouthAmerica",
    "Mena",
    "Africa",
    "Asia",
    "Oceania",
];

/// `PLAY_LANGUAGES` (`TEAM_LANGUAGES`): the languages a team can play in.
pub(crate) const PLAY_LANGUAGES: &[&str] = &[
    "ar", "en", "es", "pt", "fr", "de", "it", "nl", "pl", "ru", "uk", "tr", "fa", "ur", "hi", "id",
    "vi", "th", "zh", "ja", "ko",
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

/// A team card's banner (`MyTeams`): the uploaded one while the team's level
/// allows a banner (`teamLimits(team).banner`), else none (the art is drawn).
pub(crate) fn card_banner(s: &AppState, team: &Value) -> Option<String> {
    banner_allowed(team)
        .then(|| team_file(s, team, "banner", "banners"))
        .flatten()
}

/// Whether a team shows its uploaded banner (`teamLimits(team).banner`).
pub(crate) fn banner_allowed(team: &Value) -> bool {
    super::team_page::crest::limits_of(team).banner
}

/// (debug) Teams made up for `teams-fake`: each picks other looks, so the
/// list shows that what a team picked is what it draws.
fn fake_teams() -> Vec<(Value, String)> {
    let team = |id: &str, name: &str, tag: &str, crest: Value, colour: Option<&str>, level: i64| {
        let mut t = serde_json::json!({
            "_id": id, "name": name, "tag": tag, "crest": crest, "member_count": 3,
            "recruiting": { "open": false }, "captain": "",
            "perks": { "level": level, "wings": level * 2, "limits": { "team_banner": level > 0, "team_tag_colour": level > 0 } }
        });
        if let Some(c) = colour {
            t["tag_colour"] = Value::String(c.into());
        }
        t
    };
    vec![
        (
            team(
                "DEVTEAM1",
                "Desert Falcons",
                "DF",
                serde_json::json!({ "shape": "hexagon", "symbol": "saker", "colour": "gold", "accent": "night" }),
                Some("#0f8a7e"),
                1,
            ),
            "CoCaptain".into(),
        ),
        (
            team(
                "DEVTEAM2",
                "صقور الشمال",
                "صق",
                serde_json::json!({ "shape": "round", "symbol": "headset", "colour": "violet" }),
                Some("#c25a12"),
                1,
            ),
            "Member".into(),
        ),
        // below the level: its colour pauses, its own tone shows
        (
            team(
                "DEVTEAM3",
                "Night Owls",
                "NO",
                serde_json::json!({ "shape": "royal", "symbol": "moon", "colour": "cobalt", "accent": "silver" }),
                Some("#12ab34"),
                0,
            ),
            "Member".into(),
        ),
    ]
}

/// A team event from the socket, by the team it is about (`onTeamEvent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TeamEvent {
    /// The team changed (`TeamUpdate`), someone's place in it changed
    /// (`TeamMemberUpdate`), or a request to it changed (`TeamRequestUpdate`)
    Changed(String),
    /// The team ended (`TeamDelete`)
    Deleted(String),
}

impl TeamEvent {
    pub(crate) fn team(&self) -> &str {
        match self {
            TeamEvent::Changed(t) | TeamEvent::Deleted(t) => t,
        }
    }
}

/// The team event in a socket event, if it is one.
pub(crate) fn team_event(e: &zrzur_core::types::EventV1) -> Option<TeamEvent> {
    use zrzur_core::types::EventV1;
    match e {
        EventV1::TeamUpdate(team) => Some(TeamEvent::Changed(team.id.clone())),
        EventV1::TeamDelete { id } => Some(TeamEvent::Deleted(id.clone())),
        EventV1::TeamMemberUpdate { team, .. } => Some(TeamEvent::Changed(team.clone())),
        EventV1::TeamRequestUpdate(request) => Some(TeamEvent::Changed(request.team.clone())),
        _ => None,
    }
}

/// Which page of Teams to show: the list or a team (on a tab); the form is a
/// card over either.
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
struct OpenTeam(Option<TeamsPage>, bool);
impl gpui::Global for OpenTeam {}

/// Opens Teams on `page` (a team's page, its tabs, the form, or the list).
pub fn open_team(state: &Entity<AppState>, cx: &mut App, page: TeamsPage) {
    show_next(state, cx, page, false);
}

/// Opens a team that was just saved: its page reads it again.
pub fn open_saved(state: &Entity<AppState>, cx: &mut App, id: String) {
    show_next(state, cx, TeamsPage::Team(id), true);
}

fn show_next(state: &Entity<AppState>, cx: &mut App, page: TeamsPage, fresh: bool) {
    cx.set_global(OpenTeam(Some(page), fresh));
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
    let tag = team
        .and_then(|t| kit::js(t, "tag"))
        .filter(|t| !t.is_empty())?;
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
}

pub struct TeamsView {
    state: Entity<AppState>,
    sub: Option<Sub>,
    teams: Option<Vec<(Value, String)>>,
    requests: Vec<Value>,
    error: Option<String>,
    busy: Option<String>,
    loaded: bool,
    /// (0058) the page's own width: a split screen's half is narrower than the window
    pane: super::discover::PaneWidth,
}

/// Cards to a row in a page this wide, and whether its header has no room for
/// the two buttons (they get a row of their own)
fn teams_look(page: f32) -> (u16, bool) {
    (
        ((page - 48.) / 432.).floor().clamp(1., 2.) as u16,
        page < 520.,
    )
}

impl TeamsView {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |this: &mut Self, _, cx| this.ensure_loaded(cx))
            .detach();
        cx.subscribe(&state, |this: &mut Self, _, ev: &StateEvent, cx| match ev {
            StateEvent::Dev(d) if d.name == "teams-reload" => this.load(cx),
            // (debug) `teams-fake`: made-up teams with their own crests and
            // colours join the list (nothing is sent); `team-event <id>`: a
            // made-up socket event about that team, as another device's edit
            StateEvent::Dev(d) if d.name == "teams-fake" => {
                if let Some(teams) = &mut this.teams {
                    teams.extend(fake_teams());
                    cx.notify();
                }
            }
            StateEvent::Dev(d) if d.name == "team-event" => {
                let event = zrzur_core::types::EventV1::TeamMemberUpdate {
                    team: d.arg.trim().to_owned(),
                    user: "dev".into(),
                    member: None,
                };
                this.state.update(cx, |_, cx| {
                    cx.emit(StateEvent::Gateway(std::sync::Arc::new(event)))
                });
            }
            // `onTeamEvent`: a team of yours changed, ended, or someone came
            // or went; the list reads it again (a disbanded team leaves at once)
            StateEvent::Gateway(e) => {
                if let Some(ev) = team_event(e)
                    && this.loaded
                {
                    if let TeamEvent::Deleted(id) = &ev
                        && let Some(teams) = &mut this.teams
                    {
                        teams.retain(|(t, _)| kit::js(t, "_id") != Some(id.as_str()));
                        cx.notify();
                    }
                    this.load(cx);
                }
            }
            _ => {}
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
            pane: Default::default(),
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
                        let roles: Vec<(String, String)> =
                            list_of(&mine, &["members", "memberships"])
                                .iter()
                                .filter_map(|m| {
                                    let team = m
                                        .get("_id")
                                        .and_then(|i| kit::js(i, "team"))
                                        .or_else(|| kit::js(m, "team"))?;
                                    Some((
                                        team.to_owned(),
                                        kit::js(m, "role").unwrap_or("Member").to_owned(),
                                    ))
                                })
                                .collect();
                        let teams = list_of(&mine, &["teams"])
                            .into_iter()
                            .map(|row| {
                                let team = row
                                    .get("team")
                                    .filter(|t| t.is_object())
                                    .cloned()
                                    .unwrap_or_else(|| row.clone());
                                let id = kit::js(&team, "_id").unwrap_or_default().to_owned();
                                let role = kit::js(&row, "role")
                                    .map(str::to_owned)
                                    .or_else(|| {
                                        roles.iter().find(|(t, _)| *t == id).map(|(_, r)| r.clone())
                                    })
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
                                        Some(Value::String(id)) => infos
                                            .iter()
                                            .find(|t| kit::js(t, "_id") == Some(id.as_str()))
                                            .cloned(),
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

    fn person_row(
        &self,
        request: &Value,
        sub: String,
        actions: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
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
                    .child(kit::start(
                        div()
                            .text_size(px(13.))
                            .text_color(tok::fg_muted())
                            .child(sub),
                    )),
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
        .child(kit::start(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .child(title),
        ))
        .child(body)
        .into_any_element()
}

impl TeamsView {
    /// Shows `page` in place of the list (or the list again).
    fn show(&mut self, page: TeamsPage, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.state.clone();
        // the form opens over the list, or over its team
        let form = match &page {
            TeamsPage::New => Some(None),
            TeamsPage::Edit(id) => Some(Some(id.clone())),
            _ => None,
        };
        if let Some(team) = form {
            let st = st.clone();
            window.defer(cx, move |window, cx| {
                super::team_form::open(window, cx, &st, team)
            });
        }
        self.sub = match page.clone() {
            TeamsPage::New => return,
            TeamsPage::List => {
                self.load(cx);
                None
            }
            TeamsPage::Team(id)
            | TeamsPage::Wings(id)
            | TeamsPage::Manage(id)
            | TeamsPage::Edit(id) => {
                let tab = match &page {
                    TeamsPage::Wings(_) => super::team_page::Tab::Wings,
                    TeamsPage::Manage(_) => super::team_page::Tab::Manage,
                    _ => super::team_page::Tab::Overview,
                };
                match &self.sub {
                    Some(Sub::Team(v)) if v.read(cx).team_id() == id => {
                        v.update(cx, |v, cx| {
                            v.set_tab(tab, cx);
                            if fresh {
                                v.load(cx);
                            }
                        });
                        return;
                    }
                    _ => Some(Sub::Team(cx.new(|cx| {
                        super::team_page::TeamPageView::new(st, id, tab, window, cx)
                    }))),
                }
            }
        };
        cx.notify();
    }
}

impl Render for TeamsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((page, fresh)) = cx
            .try_global::<OpenTeam>()
            .and_then(|o| Some((o.0.clone()?, o.1)))
        {
            cx.set_global(OpenTeam(None, false));
            self.show(page, fresh, window, cx);
        }
        // (lane pagesx) `TeamsOff`
        if !super::pages::teams_off::teams_available(&self.state, cx) {
            return super::pages::teams_off::teams_off();
        }
        match &self.sub {
            Some(Sub::Team(v)) => return div().size_full().child(v.clone()).into_any_element(),
            None => {}
        }
        let p = super::colors(cx);
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        let count = self.teams.as_ref().map(|t| t.len()).unwrap_or(0) as i64;
        let at_limit = count >= TEAMS_PER_USER;
        let view = cx.entity();

        let st = self.state.clone();
        let find = parts::button(
            &p,
            "teams-find",
            t("Find a team").into_owned(),
            Variant::Tonal,
        )
        .on_click(move |_, _, cx| {
            super::discover::open_on(cx, super::discover::Tab::Teams);
            st.update(cx, |s, cx| s.navigate(Route::Discover, cx));
        });
        let st = self.state.clone();
        let create = parts::button(
            &p,
            "teams-create",
            t("Create a team").into_owned(),
            Variant::Filled,
        )
        .when(at_limit, |d| d.opacity(0.5))
        .on_click(move |_, window, cx| {
            if !at_limit {
                super::team_form::open(window, cx, &st, None);
            }
        });
        let header = kit::page_header("users-three")
            .child(kit::header_title(t("Teams").into_owned(), 16.))
            .child(div().flex_1());
        let (cols, narrow) = teams_look(
            self.pane
                .get()
                .unwrap_or(f32::from(window.viewport_size().width) - 332.),
        );

        let mut body = v_flex()
            .w_full()
            .max_w(px(960.))
            .mx_auto()
            .p(px(24.))
            .gap(px(24.));
        let header = if narrow {
            body = body.child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(create)
                    .child(find),
            );
            header
        } else {
            header.child(find).child(create)
        };
        if let Some(e) = &self.error {
            body = body.child(kit::start(
                div()
                    .text_size(px(14.))
                    .text_color(tok::danger())
                    .child(e.clone()),
            ));
        }

        let invites: Vec<&Value> = self
            .requests
            .iter()
            .filter(|r| {
                kit::js(r, "kind") == Some("Invite") && kit::js(r, "user") == Some(me.as_str())
            })
            .collect();
        let applications: Vec<&Value> = self
            .requests
            .iter()
            .filter(|r| {
                kit::js(r, "kind") == Some("Application") && kit::js(r, "user") == Some(me.as_str())
            })
            .collect();
        let busy = self.busy.is_some();

        if !invites.is_empty() {
            let mut list = v_flex();
            for r in invites {
                let id = kit::js(r, "_id").unwrap_or_default().to_owned();
                let by = kit::js(r, "by")
                    .map(|b| crate::ui::people::name_in(&self.state.read(cx).store, b, None))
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
                .child(div().text_size(px(13.)).text_color(tok::fg_muted()).child(
                    crate::ui::dir_text::says_line(super::tf(
                        "{0} of {1}",
                        &[kit::n(count), kit::n(TEAMS_PER_USER)],
                    )),
                )),
        );
        mine = match &self.teams {
            None => mine.child(v_flex().items_center().py(px(24.)).child(kit::progress())),
            Some(list) if list.is_empty() => mine.child(kit::start(
                div()
                    .py(px(16.))
                    .text_size(px(14.))
                    .text_color(tok::fg_muted())
                    .child(crate::ui::dir_text::says(t(
                        "You're not in a team yet. Create one, or find one that is recruiting.",
                    ))),
            )),
            Some(list) => {
                // large cards, two to a row at most (one on a narrow window)
                let mut grid = kit::cells(cols as usize, 12., 12.);
                for (team, role) in list {
                    grid = grid.child(self.team_card(team, role, cx));
                }
                mine.child(grid.done())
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
            body = body.child(boxed(
                t("Applications sent").into_owned(),
                list.into_any_element(),
            ));
        }

        v_flex()
            .size_full()
            .bg(tok::bg_page())
            .text_color(tok::fg_primary())
            .relative()
            .child(self.pane.probe_for(teams_look))
            .child(header)
            .child(
                div()
                    .id("teams-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .into_any_element()
    }
}

impl TeamsView {
    /// A team of yours: a 96 px banner, the 64 px logo (a crest bare at 72)
    /// over its edge, name and tag, your role, its members, and a caret.
    fn team_card(&self, team: &Value, role: &str, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let id = kit::js(team, "_id").unwrap_or_default().to_owned();
        let name = kit::js(team, "name").unwrap_or_default().to_owned();
        // `teamLimits(team).banner`: the banner is a paid look and pauses below its level
        let banner = card_banner(s, team);
        let members = team
            .get("member_count")
            .and_then(|m| m.as_i64())
            .unwrap_or(0);
        let home = team
            .get("home")
            .and_then(|h| kit::js(h, "name"))
            .map(str::to_owned);
        let tid = id.clone();
        let st = self.state.clone();
        let radius = crate::ui::kit::shape::card();
        v_flex()
            .id(SharedString::from(format!("team-card-{id}")))
            .group("team-card")
            .relative()
            .overflow_hidden()
            .rounded(px(radius))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .cursor_pointer()
            .hover(|d| {
                d.bg(tok::card_bg_hover())
                    .border_color(tok::border_strong())
            })
            .on_click(move |_, _, cx| open_team(&st, cx, TeamsPage::Team(tid.clone())))
            .child(
                // `CardBanner` with `TeamArt`: the uploaded banner, else one
                // drawn from the team colour, as the team page draws it
                div()
                    .relative()
                    .h(px(96.))
                    .overflow_hidden()
                    .child(super::team_page::crest::team_art(team, banner, None)),
            )
            .child(
                hrow()
                    .gap(px(14.))
                    .items_start()
                    .px(px(16.))
                    .pb(px(16.))
                    // `CardLogo`: the crest over the banner's edge
                    .child(div().flex_none().mt(px(-36.)).child(
                        super::team_page::crest::team_logo_over_banner(
                            s,
                            team,
                            64.,
                            18.,
                            tok::box_bg(),
                            Some(("team-card", tok::card_bg_hover())),
                            None,
                        ),
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .pt(px(10.))
                            .gap(px(6.))
                            .child(
                                hrow()
                                    .gap(px(6.))
                                    .items_center()
                                    .child(
                                        kit::auto_dir(&name)
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(17.))
                                            .line_height(px(24.))
                                            .font_weight(FontWeight::BOLD),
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
                                            .bg(if role == "Captain" {
                                                tok::accent_14()
                                            } else {
                                                tok::slate1()
                                            })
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
                                        d.child(crate::ui::dir_text::says(super::tf(
                                            "{0, plural, one {# member} other {# members}}",
                                            &[kit::n(members)],
                                        )))
                                    })
                                    .when_some(home, |d, h| d.child(kit::auto_dir(&h).truncate())),
                            ),
                    )
                    .child(
                        div()
                            .pt(px(24.))
                            .child(icon("caret-right", 18., tok::fg_muted())),
                    ),
            )
            // the card's corners stay round over the banner (GPUI clips square)
            .child(super::team_page::crest::corner_mask(
                radius,
                tok::bg_page(),
                tok::card_border(),
                Some(("team-card", tok::border_strong())),
            ))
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
    /// (0058) Discover's own width
    pane: super::discover::PaneWidth,
}

impl TeamsDiscover {
    pub fn new(
        state: Entity<AppState>,
        pane: super::discover::PaneWidth,
        cx: &mut Context<Self>,
    ) -> Self {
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
            pane,
        };
        cx.subscribe(&this.state, |this: &mut Self, _, ev: &StateEvent, cx| {
            if let StateEvent::Dev(d) = ev
                && d.name == "teams-language"
            {
                this.language = if d.arg == "any" {
                    String::new()
                } else {
                    d.arg.clone()
                };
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
    /// Birds lit in the `Hero`: the teams on screen
    pub fn lit(&self) -> usize {
        self.teams.as_ref().map_or(0, Vec::len)
    }

    pub fn set_game(&mut self, game: String, cx: &mut Context<Self>) {
        self.game = game;
        self.timer = Some(cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(350))
                    .await;
                let _ = this.update(cx, |this, cx| this.load(None, cx));
            },
        ));
    }

    fn load(&mut self, after: Option<String>, cx: &mut Context<Self>) {
        self.latest += 1;
        let ask = self.latest;
        let append = after.is_some();
        if append {
            self.loading_more = true;
        }
        let pairs: Vec<(&'static str, Option<String>)> = vec![
            (
                "game",
                (!self.game.trim().is_empty()).then(|| self.game.trim().to_owned()),
            ),
            (
                "region",
                (!self.region.is_empty()).then(|| self.region.clone()),
            ),
            (
                "language",
                (!self.language.is_empty()).then(|| self.language.clone()),
            ),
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
                            let (mut f, rest): (Vec<Value>, Vec<Value>) =
                                page.into_iter().partition(|t| {
                                    t.get("featured").and_then(|x| x.as_bool()).unwrap_or(false)
                                });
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
        } else if pending
            .iter()
            .any(|r| kit::js(r, "kind") == Some("Application"))
        {
            "applied"
        } else {
            "none"
        }
    }

    /// `TeamCard`: the Discover `ListingCard` with the team's art and
    /// avatar, its tag after the name, region and languages, its games, its
    /// members, Featured and Recruiting, and the way in for where you stand.
    fn card(&self, team: &Value, me: &str, window: &Window, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let id = kit::js(team, "_id").unwrap_or_default().to_owned();
        let limits = super::team_page::crest::limits_of(team);
        let strs = |key: &str| -> Vec<String> {
            team.get(key)
                .and_then(|g| g.as_array())
                .into_iter()
                .flatten()
                .filter_map(|g| g.as_str().map(str::to_owned))
                .collect()
        };
        let languages = strs("languages");
        // `teamListing`
        let item = super::discover::Listing {
            bot: false,
            id: id.clone(),
            name: kit::js(team, "name").unwrap_or_default().to_owned(),
            description: team
                .get("recruiting")
                .and_then(|r| kit::js(r, "note"))
                .filter(|n| !n.is_empty())
                .or_else(|| kit::js(team, "description"))
                .unwrap_or_default()
                .to_owned(),
            icon: None,
            banner: None,
            verified: false,
            official: false,
            featured: false,
            promoted: false,
            link: None,
            boost: None,
            tags: strs("games"),
            category: None,
            language: languages.first().cloned(),
            count: team
                .get("member_count")
                .and_then(|m| m.as_i64())
                .unwrap_or(0),
            online: 0,
        };
        let featured = team
            .get("featured")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let recruiting = team
            .get("recruiting")
            .and_then(|r| r.get("open"))
            .and_then(|o| o.as_bool())
            .unwrap_or(false);
        // the banner is a paid look: it pauses below its level
        let banner = if limits.banner {
            team_file(s, team, "banner", "banners")
        } else {
            None
        };
        let region = kit::js(team, "region")
            .filter(|r| !r.is_empty() && *r != "All")
            .map(region_label);

        // `Meta`: region, then up to three languages
        let meta = (region.is_some() || !languages.is_empty()).then(|| {
            let muted = tok::fg_muted();
            let part = |name: &'static str, text: String| {
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(icon(name, 14., muted))
                    .child(crate::ui::dir_text::auto_line(text))
            };
            div()
                .flex()
                .flex_wrap()
                .when(super::is_rtl(), |d| d.flex_row_reverse())
                .gap_x(px(12.))
                .gap_y(px(4.))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(muted)
                .when_some(region, |d, r| d.child(part("globe", r)))
                .when(!languages.is_empty(), |d| {
                    let words: Vec<String> = languages
                        .iter()
                        .take(3)
                        .map(|l| super::discover::language_label(l))
                        .collect();
                    d.child(part("translate", words.join(" · ")))
                })
                .into_any_element()
        });
        let mut marks = Vec::new();
        if featured {
            marks.push(super::discover_parts::pill(
                "paid",
                "seal-check",
                t("Featured").into_owned(),
            ));
        }
        if recruiting {
            marks.push(super::discover_parts::pill(
                "",
                "megaphone",
                t("Recruiting").into_owned(),
            ));
        }
        let label = match self.standing(team, me) {
            // as on the tag card: you go to it
            "member" => t("View team"),
            "invited" => t("Join"),
            "applied" => t("Application sent"),
            _ => t("Apply to join"),
        };
        let open = {
            let st = self.state.clone();
            let tid = id.clone();
            std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
                open_team(&st, cx, TeamsPage::Team(tid.clone()))
            })
        };
        let press = open.clone();
        let action = super::discover_parts::primary_button(
            SharedString::from(format!("team-open-{id}")),
            label.into_owned(),
            super::discover_parts::Look::Secondary,
            false,
            false,
            window,
        )
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            press(window, cx)
        })
        .into_any_element();
        let allowed = Some(limits.tag_colour);
        super::discover_parts::listing_card(
            &item,
            super::discover_parts::CardInput {
                art: Some(super::team_page::crest::team_art(team, banner, allowed)),
                icon_el: Some(super::team_page::crest::team_avatar(s, team, 52., allowed)),
                after_name: short_tag(Some(team)),
                meta,
                marks,
                highlight: featured,
                action: Some(action),
                // `WALL`: cards as tall as their content
                min_h: Some(0.),
                ..super::discover_parts::CardInput::new(open)
            },
            window,
            cx,
        )
    }
}

impl Render for TeamsDiscover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::colors(cx);
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        let view = cx.entity();
        // the `Hero` ("Teams looking for players") is Discover's sky, drawn
        // by discover.rs above this view
        let mut out = v_flex().gap(px(16.));
        let phone = super::discover_parts::phone(window);
        // `Words`: 18/24 600 (16 on phones), wrapping from 601 px, gap 4/24
        let mut words = div()
            .flex()
            .when(!phone, |d| d.flex_wrap().gap_x(px(24.)).gap_y(px(4.)))
            .when(phone, |d| d.gap(px(16.)))
            .when(super::is_rtl(), |d| d.flex_row_reverse());
        for value in REGIONS {
            let current = self.region == if *value == "All" { "" } else { value };
            let v = view.clone();
            words = words.child(
                div()
                    .id(SharedString::from(format!("team-region-{value}")))
                    .flex_none()
                    .flex()
                    .items_center()
                    .min_h(px(44.))
                    .when(phone, |d| d.min_w(px(44.)).justify_center())
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_size(px(if phone { 16. } else { 18. }))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if current {
                        tok::fg_primary()
                    } else {
                        tok::fg_muted()
                    })
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.region = if *value == "All" {
                                String::new()
                            } else {
                                (*value).to_owned()
                            };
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
        // `[data-word-menu]`: flex-shrink 0, never cut
        words = words.child(div().flex_none().flex().child(self.language_menu(cx)));
        out = out.child(words);

        // `Rows`: 4 from 1100, 3 from 900, 2 from 601, else 1
        let cols = self.pane.columns(window);
        match &self.teams {
            // `Skeletons` (8) in the wall, as tall as cards
            None => {
                let mut wall = super::discover_parts::rows(cols);
                for sk in super::discover_parts::skeletons(8, window) {
                    wall = wall.child(sk);
                }
                out = out.child(wall);
            }
            Some(list) if list.is_empty() && self.error.is_some() => {
                out = out.child(kit::start(
                    div()
                        .text_color(tok::danger())
                        .child(self.error.clone().unwrap_or_default()),
                ));
            }
            Some(list) if list.is_empty() => {
                let filtered = !self.game.trim().is_empty()
                    || !self.region.is_empty()
                    || !self.language.is_empty();
                let st = self.state.clone();
                let create = parts::button(
                    &p,
                    "teams-empty-create",
                    t("Create a team").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| super::team_form::open(window, cx, &st, None))
                .into_any_element();
                // Discover's `Empty`: no box, the icon (32) and the words alone
                out = out.child(
                    v_flex()
                        .items_center()
                        .gap(px(8.))
                        .py(px(40.))
                        .px(px(16.))
                        .text_center()
                        .child(icon("users-three", 32., tok::fg_secondary()))
                        .child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(24.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_primary())
                                .child(crate::ui::dir_text::says(
                                    if filtered {
                                        t("No team matches these filters.")
                                    } else {
                                        t("No team is recruiting right now.")
                                    }
                                    .into_owned(),
                                )),
                        )
                        .child(
                            div()
                                .max_w(px(420.))
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(tok::fg_secondary())
                                .child(crate::ui::dir_text::says(
                                    t("Own a server? Make a team for it and recruit players here.")
                                        .into_owned(),
                                )),
                        )
                        .child(div().mt(px(8.)).child(create)),
                );
            }
            Some(list) => {
                let featured: Vec<&Value> = list
                    .iter()
                    .filter(|t| t.get("featured").and_then(|x| x.as_bool()).unwrap_or(false))
                    .collect();
                let strip = featured.len() >= 2;
                if strip {
                    // `Strip`: one row that scrolls sideways, cells
                    // minmax(260px, (100% - 24px) / 4), 85% on phones
                    let vw = self.pane.vw(window);
                    let pad = (vw * 0.03).clamp(16., 40.);
                    let width = (vw - if phone { 0. } else { 72. } - 2. * pad).max(0.);
                    let cell = if phone {
                        width * 0.85
                    } else {
                        ((width - 24.) / 4.).max(260.)
                    };
                    let mut row = hrow().gap(px(8.)).pb(px(4.));
                    for team in &featured {
                        row = row.child(
                            div()
                                .flex_none()
                                .flex()
                                .w(px(cell))
                                .child(self.card(team, &me, window, cx)),
                        );
                    }
                    let strip_row = div()
                        .id("discover-teams-strip")
                        .w_full()
                        .overflow_x_scroll()
                        .child(row);
                    out = out.child(super::discover_parts::section(
                        "seal-check",
                        t("Featured teams").into_owned(),
                        None,
                        strip_row.into_any_element(),
                    ));
                }
                let mut grid = super::discover_parts::rows(cols);
                let mut others = 0;
                for team in list.iter().filter(|t| {
                    !strip || !t.get("featured").and_then(|x| x.as_bool()).unwrap_or(false)
                }) {
                    others += 1;
                    grid = grid.child(self.card(team, &me, window, cx));
                }
                if others > 0 {
                    out = out.child(grid);
                }
                if let Some(next) = self.next.clone() {
                    let v = view.clone();
                    out = out.child(
                        hrow().justify_center().py(px(16.)).child(
                            parts::button(
                                &p,
                                "teams-more",
                                t("Load more").into_owned(),
                                Variant::Tonal,
                            )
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
        // (lane controls) the app's one select with the word as its trigger
        use crate::ui::kit::select::{Select, SelectItem, chevron};
        let chosen = !self.language.is_empty();
        let label = if chosen {
            super::language_names::language_name(&self.language)
        } else {
            t("Any language").into_owned()
        };
        let me = cx.entity().downgrade();
        let current = self.language.clone();
        Select::menu("discover-team-language", label, move |mut menu, _, _| {
            let options = std::iter::once(String::new())
                .chain(PLAY_LANGUAGES.iter().map(|c| (*c).to_owned()));
            for code in options {
                let name = if code.is_empty() {
                    t("Any language").into_owned()
                } else {
                    super::language_names::language_name(&code)
                };
                let me = me.clone();
                let checked = code == current;
                menu = menu.item(SelectItem::new(name).checked(checked).on_click(
                    move |_, _, cx| {
                        let code = code.clone();
                        let _ = me.update(cx, |this, cx| {
                            this.language = code;
                            this.load(None, cx);
                        });
                    },
                ));
            }
            menu
        })
        .compact()
        .menu_min_w(200.)
        .trigger(move |ts, _, _| {
            let color = if chosen {
                tok::fg_primary()
            } else {
                tok::fg_muted()
            };
            // a word of the `Words` row: 44 high, never cut
            hrow()
                .h(px(44.))
                .flex_none()
                .whitespace_nowrap()
                .gap(px(4.))
                .items_center()
                .text_size(px(18.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(
                    div()
                        .flex_none()
                        .child(crate::ui::dir_text::says_line(ts.label)),
                )
                .child(chevron(ts.open, 16., color))
                .into_any_element()
        })
        .into_any_element()
    }
}

/// Development commands: `teams` opens Your teams; `team <id>`,
/// `team-wings <id>`, `team-manage <id>`, `team-edit <id>` a team's page;
/// `team-new [1-4]` the form (at a step); `teams-language <code>` filters Discover's Teams tab
/// (through the state's dev event, see [`TeamsDiscover`]).
pub fn dev(cmd: &str, arg: &str, state: &Entity<AppState>, cx: &mut App) -> bool {
    let page = match cmd {
        "teams" => TeamsPage::List,
        "team" => TeamsPage::Team(arg.trim().to_owned()),
        "team-wings" => TeamsPage::Wings(arg.trim().to_owned()),
        "team-manage" => TeamsPage::Manage(arg.trim().to_owned()),
        "team-edit" => TeamsPage::Edit(arg.trim().to_owned()),
        "team-new" => {
            let step = arg.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
            super::team_form::OPEN_AT.store(step, std::sync::atomic::Ordering::Relaxed);
            TeamsPage::New
        }
        _ => return false,
    };
    open_team(state, cx, page);
    true
}

#[cfg(test)]
mod look_tests {
    use super::super::team_page::crest;
    use super::*;
    use serde_json::json;

    /// A team as `GET /users/<id>/teams` sends it (the shape of a real answer)
    fn answer_team() -> Value {
        json!({
            "_id": "01M9DT1K29YP85X07ZNR70AX9E",
            "name": "Zrzur",
            "tag": "ZR",
            "crest": { "shape": "blade", "symbol": "headset", "colour": "violet", "accent": "gold" },
            "server": "01M7AD5WEYHG4GVN2BP4PBQRN6",
            "captain": "01M6XE37Y06843W5ZR54RFECDW",
            "recruiting": { "open": true },
            "record": { "tournaments": 0, "wins": 0, "matches_won": 0, "matches_lost": 0 },
            "member_count": 2,
            "perks": { "level": 1, "wings": 1, "limits": {
                "team_banner": true, "team_tag_colour": true, "team_members": 50, "team_cocaptains": 5
            } },
            "created_at": "2026-12-09T16:26:34.441Z",
            "updated_at": "2026-12-10T11:28:19.543Z"
        })
    }

    #[test]
    fn the_list_card_and_the_page_draw_one_team_alike() {
        let team = answer_team();
        // the card reads the perks the team carries; the page merges the
        // perks route over them: both come to the same limits and colour
        let card = crest::limits_of(&team);
        let mut page_team = team.clone();
        page_team["level"] = json!(1);
        page_team["limits"] = json!({ "team_banner": true, "team_tag_colour": true });
        let page = crest::limits_of(&page_team);
        assert!(card.banner && page.banner);
        assert_eq!(
            crest::team_colour(&team, card.tag_colour),
            crest::team_colour(&team, page.tag_colour)
        );
        // the crest is read whole, the second colour too
        let c = crest::Crest::from_value(&team["crest"]).unwrap();
        assert_eq!(
            (
                c.shape.as_str(),
                c.symbol.as_str(),
                c.colour.as_str(),
                c.accent.as_deref()
            ),
            ("blade", "headset", "violet", Some("gold"))
        );
    }

    #[test]
    fn the_team_colour_shows_while_its_level_allows_one() {
        let mut team = answer_team();
        team["tag_colour"] = json!("#12ab34");
        assert!(banner_allowed(&team));
        assert_eq!(
            crest::team_colour(&team, crest::limits_of(&team).tag_colour),
            crest::hex_colour("#12ab34")
        );
        // below the level: no banner, and its own tone instead of the colour
        team["perks"] = json!({ "level": 0, "wings": 0, "limits": { "team_banner": false, "team_tag_colour": false } });
        assert!(!banner_allowed(&team));
        assert_ne!(
            crest::team_colour(&team, crest::limits_of(&team).tag_colour),
            crest::hex_colour("#12ab34")
        );
    }

    #[test]
    fn team_events_name_their_team() {
        let read = |v: Value| serde_json::from_value::<zrzur_core::types::EventV1>(v).unwrap();
        let mut update = answer_team();
        update["type"] = json!("TeamUpdate");
        assert_eq!(
            team_event(&read(update)),
            Some(TeamEvent::Changed("01M9DT1K29YP85X07ZNR70AX9E".into()))
        );
        assert_eq!(
            team_event(&read(json!({ "type": "TeamDelete", "id": "T1" }))),
            Some(TeamEvent::Deleted("T1".into()))
        );
        let left = read(json!({ "type": "TeamMemberUpdate", "team": "T2", "user": "U1" }));
        assert_eq!(
            team_event(&left).map(|e| e.team().to_owned()),
            Some("T2".into())
        );
        assert_eq!(team_event(&read(json!({ "type": "Bees" }))), None);
    }
}

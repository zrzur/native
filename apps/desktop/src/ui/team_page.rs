//! A team's page (proposal 0008), the web's `teams/TeamPage.tsx` with
//! `TeamWings.tsx` and the shared `teams/parts.tsx`: the head (banner, logo,
//! name and tag, your role, level, home server, region, members,
//! recruiting) with the way in (accept an invite, apply, withdraw), Edit
//! team, Team chat, Report and Leave; then the tabs Overview (about, record,
//! trophies, members), Wings and, for captains and co-captains, Manage
//! ([`super::team_manage`]).
//!
//! It opens in place of the Teams list ([`super::teams::open_team`]).

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args, t_ctx};

use super::home_kit::{self as kit, hrow, icon, tok};
use super::modals::kit as fields;
use super::settings::parts::{self, Variant};
use super::teams::{self, TeamsPage, list_of, open_team, region_label, role_label};
use crate::state::{AppState, Phase, Route, StateEvent};

#[path = "team_crest.rs"]
pub mod crest;

/// `TEAM_LIMITS` (the ones these pages need)
pub(crate) mod limits {
    pub const MESSAGE: usize = 300;
    pub const ANSWER: usize = 300;
    pub const REASON: usize = 200;
}

// ------------------------------------------------------------ the parts

/// `Box`: padding 16, gap 12, the box colours.
pub(crate) fn boxed() -> gpui::Div {
    v_flex()
        .gap(px(12.))
        .min_w_0()
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
}

/// A box's heading (15/650).
pub(crate) fn box_title(text: impl Into<SharedString>) -> gpui::Div {
    kit::start(
        div()
            .flex_1()
            .min_w_0()
            .text_size(px(15.))
            .line_height(px(22.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(text.into()),
    )
}

/// `TextField` with rows (the web's `autosize`): the label and its counter,
/// the text box (at least 72 high) and the helper or the problem under it.
pub(crate) fn textarea_field(
    id: &'static str,
    state: &Entity<TextareaState>,
    label: String,
    max: usize,
    problem: Option<String>,
    window: &Window,
    cx: &gpui::App,
) -> AnyElement {
    let p = super::colors(cx);
    let st = state.read(cx);
    let len = st.value().chars().count();
    let focused = st.focus_handle(cx).is_focused(window);
    let invalid = problem.is_some() || len > max;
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
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if focused {
                            p.fg_primary
                        } else {
                            p.fg_secondary
                        })
                        .child(label),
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
        .child(crate::ui::kit::text_field::textarea_field(
            id,
            state,
            crate::ui::kit::text_field::FieldLook::default().invalid(invalid),
            window,
            cx,
        ))
        .when_some(problem, |d, h| {
            d.child(kit::start(
                div().text_size(px(12.)).text_color(tok::danger()).child(h),
            ))
        })
        .into_any_element()
}

/// `Note`: 13/20 secondary.
pub(crate) fn note(text: impl Into<SharedString>) -> gpui::Div {
    kit::start(
        div()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary())
            .child(crate::ui::dir_text::says(text.into())),
    )
}

/// `Chip`: outlined, 22 high, 12/600; `tone` "open" or "wings" lights its icon.
pub(crate) fn chip(
    icon_name: Option<&'static str>,
    text: impl Into<SharedString>,
    tone: Option<&str>,
) -> gpui::Div {
    let lit = tone.is_some();
    hrow()
        .flex_none()
        .gap(px(6.))
        .items_center()
        .min_h(px(22.))
        .px(px(8.))
        .rounded(px(999.))
        .border_1()
        .border_color(if tone == Some("wings") {
            tok::rgba(224, 25, 95, 0.55)
        } else {
            tok::border_strong()
        })
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .text_color(if lit {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        })
        .when_some(icon_name, |d, n| {
            d.child(icon(
                n,
                14.,
                if lit { tok::accent() } else { tok::fg_muted() },
            ))
        })
        .child(text.into())
}

/// `Facts`: what, then its value, in columns of at least 140.
pub(crate) fn facts(items: Vec<(String, AnyElement)>) -> AnyElement {
    let mut grid = div()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap_x(px(16.))
        .gap_y(px(12.));
    for (label, value) in items {
        grid = grid.child(
            v_flex()
                .min_w(px(140.))
                .flex_1()
                .gap(px(2.))
                .child(kit::start(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_muted())
                        .child(label),
                ))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(tok::fg_primary())
                        .child(value),
                ),
        );
    }
    grid.into_any_element()
}

/// `TeamProblem`: what went wrong, in a box.
pub(crate) fn problem(text: &str) -> AnyElement {
    kit::start(
        div()
            .px(px(16.))
            .py(px(12.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(tok::danger())
            .child(text.to_owned()),
    )
    .into_any_element()
}

/// `Empty`: a quiet line with the people icon.
pub(crate) fn empty_line(text: impl Into<SharedString>) -> AnyElement {
    hrow()
        .gap(px(8.))
        .items_center()
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(icon("users-three", 20., tok::fg_muted()))
        .child(kit::auto_dir(&text.into()))
        .into_any_element()
}

/// `PersonRow`: picture, name and what they are, then the actions.
pub(crate) fn person_row(
    picture: AnyElement,
    name: &str,
    subs: Vec<AnyElement>,
    actions: Option<AnyElement>,
) -> gpui::Div {
    hrow()
        .gap(px(12.))
        .items_center()
        .min_w_0()
        .min_h(px(48.))
        .py(px(4.))
        .child(picture)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(kit::start(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(kit::auto_dir(name)),
                ))
                .children(subs),
        )
        .children(actions)
}

/// [`person_row`] whose picture and name open the person's profile
pub(crate) fn person_row_of(
    state: &gpui::Entity<AppState>,
    user: &str,
    picture: AnyElement,
    name: &str,
    subs: Vec<AnyElement>,
    actions: Option<AnyElement>,
) -> gpui::Div {
    let person = person_row(picture, name, subs, None);
    hrow()
        .gap(px(12.))
        .items_center()
        .min_w_0()
        .child(
            super::people::opens_profile(
                SharedString::from(format!("team-person-{user}")),
                state,
                user,
                None,
                person,
            )
            .flex_1(),
        )
        .children(actions)
}

/// A row's small second line (12, secondary).
pub(crate) fn sub_line(text: &str) -> AnyElement {
    kit::auto_dir(text)
        .text_size(px(12.))
        .text_color(tok::fg_secondary())
        .into_any_element()
}

/// `nameOf(personOf(id))`: the person's name, or "…" until known.
pub(crate) fn name_of(s: &AppState, user: &str) -> String {
    // (lane people) asked for once; "Loading…"/"Unknown user", never the id
    crate::ui::people::name(s, user, None)
}

/// The person's picture (32).
pub(crate) fn person_picture(
    p: &crate::theme::Palette,
    s: &AppState,
    user: &str,
    size: f32,
    cx: &gpui::App,
) -> AnyElement {
    let face = super::avatar::avatar(super::avatar::user_avatar(s, user, None), size, p, None);
    super::profile::worn::around(s, user, size, "team", face.into_any_element(), cx)
}

/// `LevelLock`: a lock, the Wings it needs and (for a team that exists) Give Wings.
pub(crate) fn level_lock(state: &Entity<AppState>, team: Option<&Value>, wings: i64) -> AnyElement {
    let mut row = hrow()
        .flex_wrap()
        .gap(px(4.))
        .items_center()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(icon("lock-simple", 14., tok::fg_secondary()))
        .child(crate::ui::dir_text::says(super::tf(
            "{0, plural, one {Needs # Wing} other {Needs # Wings}}",
            &[kit::n(wings)],
        )));
    if let Some(team) = team {
        let id = kit::js(team, "_id").unwrap_or_default().to_owned();
        let st = state.clone();
        row = row.child("·").child(
            div()
                .id("team-lock-give-wings")
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::accent_text())
                .hover(|d| d.underline())
                .on_click(move |_, window, cx| give_wings(&st, &id, window, cx))
                .child(t("Give Wings").into_owned()),
        );
    }
    row.into_any_element()
}

/// `supercharge_team`: the Wings window for a team. Not native yet (the
/// dialog lane owns it); logged until it is.
pub fn give_wings(state: &Entity<AppState>, team: &str, window: &mut Window, cx: &mut gpui::App) {
    crate::ui::modals::plus_wings::open_supercharge_team(
        window,
        cx,
        state,
        team,
        serde_json::Value::Null,
    );
}

/// A `ConfirmButton`: the first press arms it ("Press again to confirm"),
/// the second acts; it disarms itself after 5 s (the view keeps `armed`).
pub(crate) fn confirm_button(
    p: &crate::theme::Palette,
    id: impl Into<SharedString>,
    label: String,
    confirm: Option<String>,
    armed: bool,
    danger: bool,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let text = if armed {
        confirm.unwrap_or_else(|| t("Press again to confirm").into_owned())
    } else {
        label
    };
    parts::button(
        p,
        gpui::ElementId::Name(id.into()),
        text,
        if armed || danger {
            Variant::Danger
        } else {
            Variant::Tonal
        },
    )
    .when(disabled, |d| d.opacity(0.5))
}

/// A team label for a date (`labels.date`): «7 December 2026».
pub(crate) fn date_label(v: Option<&Value>) -> Option<String> {
    let v = v?;
    let secs = match v {
        Value::Number(n) => n
            .as_i64()
            .map(|ms| if ms > 10_000_000_000 { ms / 1000 } else { ms })?,
        Value::String(s) if !s.is_empty() => {
            chrono::DateTime::parse_from_rfc3339(s).ok()?.timestamp()
        }
        _ => return None,
    };
    Some(super::time::timestamp(
        secs,
        zrzur_markdown::TimestampStyle::LongDate,
    ))
}

/// `labels.number`
pub(crate) fn number(v: i64) -> String {
    zrzur_i18n::current().format_number(v)
}

/// A member row of the API (`memberOf`): (user, role, joined).
pub(crate) fn member_of(row: &Value) -> (String, String, Option<Value>) {
    let user = row
        .get("_id")
        .and_then(|i| kit::js(i, "user"))
        .or_else(|| kit::js(row, "user"))
        .unwrap_or_default()
        .to_owned();
    (
        user,
        kit::js(row, "role").unwrap_or("Member").to_owned(),
        row.get("joined_at").cloned(),
    )
}

/// `sortMembers`: captain, co-captains, members, then who joined first.
pub(crate) fn sort_members(members: &[Value]) -> Vec<Value> {
    let rank = |r: &str| match r {
        "Captain" => 0,
        "CoCaptain" => 1,
        _ => 2,
    };
    let at = |v: &Value| -> f64 {
        match v.get("joined_at") {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::INFINITY),
            Some(Value::String(s)) => chrono::DateTime::parse_from_rfc3339(s)
                .map(|d| d.timestamp_millis() as f64)
                .unwrap_or(f64::INFINITY),
            _ => f64::INFINITY,
        }
    };
    let mut out = members.to_vec();
    out.sort_by(|a, b| {
        rank(kit::js(a, "role").unwrap_or("Member"))
            .cmp(&rank(kit::js(b, "role").unwrap_or("Member")))
            .then(
                at(a)
                    .partial_cmp(&at(b))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    out
}

/// `canRecruit`
pub(crate) fn can_recruit(role: Option<&str>) -> bool {
    matches!(role, Some("Captain") | Some("CoCaptain"))
}

/// The pages' header: back, the people icon and the title (`Title`).
pub(crate) fn header(
    state: &Entity<AppState>,
    back: TeamsPage,
    label: String,
    title: String,
) -> gpui::Div {
    let st = state.clone();
    let rtl = super::is_rtl();
    hrow()
        .flex_none()
        .h(px(56.))
        .px(px(20.))
        .gap(px(8.))
        .items_center()
        .bg(tok::bg_page())
        .border_b_1()
        .border_color(tok::border_subtle())
        .child(
            div()
                .id("team-back")
                .flex_none()
                .p(px(2.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
                .on_click(move |_, _, cx| open_team(&st, cx, back.clone()))
                // the arrow points back along the line: the other way in Arabic
                .child(
                    div()
                        .when(rtl, |d| d.flex().flex_row_reverse())
                        .child(if rtl {
                            icon("caret-right", 20., tok::fg_secondary())
                        } else {
                            icon("arrow-left", 20., tok::fg_secondary())
                        }),
                ),
        )
        .child(icon("users-three", 20., tok::fg_secondary()))
        .child(
            kit::auto_dir(&title)
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

// --------------------------------------------------------------- the page

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Overview,
    Wings,
    Manage,
}

/// `ApplyForm`: a short message and the team's questions.
struct Apply {
    message: Entity<TextareaState>,
    answers: Vec<Entity<InputState>>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

pub struct TeamPageView {
    state: Entity<AppState>,
    id: String,
    tab: Tab,
    team: Option<Value>,
    members: Vec<Value>,
    /// `GET /teams/:id/perks`, when the server has Wings for teams
    perks: Option<Value>,
    /// Your pending requests about this team
    mine: Vec<Value>,
    failed: Option<String>,
    error: Option<String>,
    busy: bool,
    apply: Option<Apply>,
    /// "Leave team" asks once more
    leave_armed: bool,
    disarm: Option<Task<()>>,
    manage: Option<Entity<super::team_manage::TeamManage>>,
    latest: u64,
    loaded: bool,
    _subs: Vec<Subscription>,
}

impl TeamPageView {
    pub fn new(
        state: Entity<AppState>,
        id: String,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subs = vec![
            cx.observe(&state, |this: &mut Self, _, cx| this.ensure_loaded(cx)),
            cx.subscribe_in(
                &state,
                window,
                |this: &mut Self, _, ev: &StateEvent, window, cx| {
                    match ev {
                        StateEvent::Dev(d) => match d.name.as_str() {
                            "team-apply" => this.start_apply(window, cx),
                            "team-reload" => this.load(cx),
                            _ => {}
                        },
                        // `onTeamEvent`: this team changed (its looks, its people,
                        // a request to it) — read it again; it ended — back to the list
                        StateEvent::Gateway(e) => match super::teams::team_event(e) {
                            Some(super::teams::TeamEvent::Deleted(id)) if id == this.id => {
                                super::teams::open_team(
                                    &this.state,
                                    cx,
                                    super::teams::TeamsPage::List,
                                )
                            }
                            Some(ev) if ev.team() == this.id && this.loaded => {
                                this.load(cx);
                                if let Some(m) = &this.manage {
                                    m.update(cx, |m, cx| m.load_requests(cx));
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                },
            ),
        ];
        let mut this = Self {
            state,
            id,
            tab,
            team: None,
            members: vec![],
            perks: None,
            mine: vec![],
            failed: None,
            error: None,
            busy: false,
            apply: None,
            leave_armed: false,
            disarm: None,
            manage: None,
            latest: 0,
            loaded: false,
            _subs: subs,
        };
        this.ensure_loaded(cx);
        this
    }

    pub fn team_id(&self) -> &str {
        &self.id
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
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

    /// `load`: the team, its members, your requests and its Wings, at once.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.latest += 1;
        let ask = self.latest;
        let id = self.id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let (team, members, mine, perks) = futures::join!(
                    api.team_get(&id),
                    api.team_members(&id),
                    api.teams_my_requests(),
                    api.team_perks(&id)
                );
                Ok::<_, zrzur_core::ApiError>((
                    team?,
                    members?,
                    mine.unwrap_or(Value::Null),
                    perks.ok(),
                ))
            },
            move |this: &mut Self, r, cx| {
                if ask != this.latest {
                    return;
                }
                match r {
                    Ok((team, members, mine, perks)) => {
                        this.state.update(cx, |s, _| {
                            kit::keep_users(s, &team);
                            kit::keep_users(s, &members);
                            kit::keep_users(s, &mine);
                        });
                        let team = team
                            .get("team")
                            .filter(|t| t.is_object())
                            .cloned()
                            .unwrap_or(team);
                        this.members = list_of(&members, &["members"]);
                        let id = this.id.clone();
                        this.mine = list_of(&mine, &["requests"])
                            .into_iter()
                            .filter(|r| {
                                let team = r
                                    .get("team")
                                    .map(|t| kit::js(t, "_id").or(t.as_str()))
                                    .unwrap_or_default();
                                team == Some(id.as_str()) && kit::js(r, "status") == Some("Pending")
                            })
                            .collect();
                        this.perks = perks;
                        this.team = Some(team);
                        this.failed = None;
                        this.fetch_unknown(cx);
                        if let Some(m) = &this.manage {
                            let (team, members) =
                                (this.team.clone().unwrap_or_default(), this.members.clone());
                            let (role, lim, lock) = (
                                this.my_role(cx).unwrap_or_default(),
                                this.limits(),
                                this.lock_wings(),
                            );
                            m.update(cx, |m, cx| {
                                m.update_team(team, members, role, lim, lock, cx)
                            });
                        }
                    }
                    Err(e) => this.failed = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `personOf`: people the app does not know yet are asked for once.
    fn fetch_unknown(&mut self, cx: &mut Context<Self>) {
        let unknown: Vec<String> = {
            let s = self.state.read(cx);
            self.members
                .iter()
                .map(|m| member_of(m).0)
                .filter(|u| !u.is_empty() && !s.store.users.contains_key(u))
                .take(50)
                .collect()
        };
        if unknown.is_empty() {
            return;
        }
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let mut found = vec![];
                for u in unknown {
                    if let Ok(user) = api.user(&u).await {
                        found.push(user);
                    }
                }
                Ok::<_, zrzur_core::ApiError>(found)
            },
            |this: &mut Self, r, cx| {
                if let Ok(users) = r {
                    this.state.update(cx, |s, _| {
                        for u in users {
                            s.store.users.entry(u.id.clone()).or_insert(u);
                        }
                    });
                    cx.notify();
                }
            },
        );
    }

    fn me(&self, cx: &gpui::App) -> String {
        self.state.read(cx).store.me.clone().unwrap_or_default()
    }

    fn my_role_in(&self, me: &str) -> Option<String> {
        self.members
            .iter()
            .map(member_of)
            .find(|(u, _, _)| u == me)
            .map(|(_, r, _)| r)
    }

    fn my_role(&self, cx: &gpui::App) -> Option<String> {
        self.my_role_in(&self.me(cx))
    }

    /// The team with its Wings, as the perks route says them (`withPerks`).
    fn with_perks(&self) -> Option<Value> {
        let mut team = self.team.clone()?;
        if let Some(perks) = &self.perks {
            let (level, wings, lim) = read_perks(perks);
            if let Some(o) = team.as_object_mut() {
                o.insert("level".into(), json!(level));
                o.insert("wings".into(), json!(wings));
                let mut merged = lim.as_object().cloned().unwrap_or_default();
                if let Some(own) = o.get("limits").and_then(|l| l.as_object()) {
                    for (k, v) in own {
                        merged.insert(k.clone(), v.clone());
                    }
                }
                o.insert("limits".into(), Value::Object(merged));
            }
        }
        Some(team)
    }

    /// `unlockLevel`: the Wings of the first level (2 unless the server says).
    pub(crate) fn lock_wings(&self) -> i64 {
        perk_levels(self.perks.as_ref())
            .first()
            .map(|l| l.1)
            .unwrap_or(2)
    }

    pub(crate) fn limits(&self) -> crest::Limits {
        self.with_perks()
            .map(|t| crest::limits_of(&t))
            .unwrap_or_else(|| crest::level_limits(0))
    }

    fn run(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let request = match action {
            "accept" | "decline" => self
                .mine
                .iter()
                .find(|r| kit::js(r, "kind") == Some("Invite")),
            "withdraw" => self
                .mine
                .iter()
                .find(|r| kit::js(r, "kind") == Some("Application")),
            _ => None,
        }
        .and_then(|r| kit::js(r, "_id"))
        .unwrap_or_default()
        .to_owned();
        let (team, me) = (self.id.clone(), self.me(cx));
        self.busy = true;
        self.error = None;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                match action {
                    "accept" => api.teams_accept_invite(&request).await,
                    "decline" => api.teams_decline(&request).await,
                    "withdraw" => api.teams_withdraw(&request).await,
                    _ => api.team_remove_member(&team, &me).await,
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(_) => this.load(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn start_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = &self.team else { return };
        if self.apply.is_some() {
            return;
        }
        let questions = questions_of(team);
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 6)
                .placeholder(t("Say who you are and what you play.").into_owned())
        });
        let answers: Vec<Entity<InputState>> = questions
            .iter()
            .map(|_| cx.new(|cx| InputState::new(window, cx)))
            .collect();
        let mut subs = vec![cx.subscribe_in(
            &message,
            window,
            |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
        )];
        for a in &answers {
            subs.push(
                cx.subscribe_in(a, window, |_: &mut Self, _, _: &InputEvent, _, cx| {
                    cx.notify()
                }),
            );
        }
        self.apply = Some(Apply {
            message,
            answers,
            busy: false,
            error: None,
            _subs: subs,
        });
        cx.notify();
    }

    fn send_apply(&mut self, cx: &mut Context<Self>) {
        let Some(a) = &mut self.apply else { return };
        let message = a
            .message
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(limits::MESSAGE)
            .collect::<String>();
        let answers: Vec<String> = a
            .answers
            .iter()
            .map(|x| {
                x.read(cx)
                    .value()
                    .trim()
                    .chars()
                    .take(limits::ANSWER)
                    .collect()
            })
            .collect();
        let mut body = json!({ "answers": answers });
        if !message.is_empty() {
            body["message"] = json!(message);
        }
        a.busy = true;
        a.error = None;
        let id = self.id.clone();
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.team_apply(&id, &body).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(_) => {
                        this.apply = None;
                        this.load(cx);
                    }
                    Err(e) => {
                        if let Some(a) = &mut this.apply {
                            a.busy = false;
                            a.error = Some(e);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    fn arm_leave(&mut self, cx: &mut Context<Self>) {
        self.leave_armed = true;
        self.disarm = Some(cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.leave_armed = false;
                    cx.notify();
                });
            },
        ));
        cx.notify();
    }
}

/// The team's questions for applicants.
fn questions_of(team: &Value) -> Vec<String> {
    team.get("recruiting")
        .and_then(|r| r.get("questions"))
        .and_then(|q| q.as_array())
        .into_iter()
        .flatten()
        .filter_map(|q| q.as_str().map(str::to_owned))
        .collect()
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// `readTeamPerks`: (level, wings, limits by our names).
pub(crate) fn read_perks(raw: &Value) -> (i64, i64, Value) {
    let num = |v: Option<&Value>| v.and_then(|x| x.as_i64());
    let sc = raw.get("supercharge");
    let level = num(raw.get("level"))
        .or_else(|| num(sc.and_then(|s| s.get("level"))))
        .unwrap_or(0);
    let wings = num(raw.get("wings"))
        .or_else(|| num(raw.get("count")))
        .or_else(|| num(raw.get("supercharges")))
        .or_else(|| num(sc.and_then(|s| s.get("count"))))
        .unwrap_or(0);
    let src = raw.get("limits").filter(|l| l.is_object()).unwrap_or(raw);
    let mut out = serde_json::Map::new();
    for (key, name) in [
        ("team_members", "members"),
        ("team_cocaptains", "cocaptains"),
        ("team_questions", "questions"),
        ("team_banner", "banner"),
        ("team_tag_colour", "tag_colour"),
        ("team_animated_logo", "animated_logo"),
        ("team_featured", "featured"),
    ] {
        if let Some(v) = src.get(key).filter(|v| v.is_number() || v.is_boolean()) {
            out.insert(name.into(), v.clone());
        }
    }
    if !out.contains_key("tag_colour")
        && let Some(b) = out.get("banner").cloned()
    {
        out.insert("tag_colour".into(), b);
    }
    (level, wings, Value::Object(out))
}

/// The levels the perks route lists: (level, wings, limits); the default one level otherwise.
pub(crate) fn perk_levels(raw: Option<&Value>) -> Vec<(i64, i64, crest::Limits)> {
    let mut levels: Vec<(i64, i64, crest::Limits)> = raw
        .and_then(|r| r.get("levels"))
        .and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let level = e.get("level").and_then(|x| x.as_i64()).unwrap_or(0);
            let wings = ["wings", "supercharges", "count"]
                .iter()
                .find_map(|k| e.get(*k).and_then(|x| x.as_i64()))
                .unwrap_or(0);
            let src = e.get("limits").or_else(|| e.get("perks")).unwrap_or(e);
            (level > 0).then(|| {
                (
                    level,
                    wings,
                    crest::read_limits(Some(src), crest::level_limits(0)),
                )
            })
        })
        .collect();
    levels.sort_by_key(|l| l.0);
    if levels.is_empty() {
        levels.push((1, 2, crest::level_limits(1)));
    }
    levels
}

impl Render for TeamPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self
            .team
            .as_ref()
            .and_then(|t| kit::js(t, "name"))
            .map(str::to_owned)
            .unwrap_or_else(|| t("Team").into_owned());
        let head = header(
            &self.state,
            TeamsPage::List,
            t("My teams").into_owned(),
            title,
        );
        let mut body = v_flex()
            .w_full()
            .max_w(px(1008.))
            .mx_auto()
            .p(px(24.))
            .gap(px(20.));
        if let Some(e) = &self.failed {
            body = body.child(problem(e));
        } else if self.team.is_none() {
            body = body.child(v_flex().items_center().py(px(36.)).child(kit::progress()));
        } else {
            body = body.child(self.render_head(cx));
            if self.apply.is_some() {
                body = body.child(self.render_apply(window, cx));
            }
            let me = self.me(cx);
            let role = self.my_role_in(&me);
            let tab = match self.tab {
                Tab::Manage if can_recruit(role.as_deref()) => Tab::Manage,
                Tab::Wings if role.is_some() => Tab::Wings,
                _ => Tab::Overview,
            };
            if role.is_some() {
                body = body.child(self.render_tabs(tab, can_recruit(role.as_deref()), cx));
            }
            match tab {
                Tab::Wings => body = body.child(self.render_wings(cx)),
                Tab::Manage => {
                    if self.manage.is_none() {
                        let (st, team, members) = (
                            self.state.clone(),
                            self.team.clone().unwrap_or_default(),
                            self.members.clone(),
                        );
                        let (role, lim, lock) = (
                            role.clone().unwrap_or_default(),
                            self.limits(),
                            self.lock_wings(),
                        );
                        let page = cx.entity().downgrade();
                        self.manage = Some(cx.new(|cx| {
                            super::team_manage::TeamManage::new(
                                st, team, members, role, lim, lock, page, window, cx,
                            )
                        }));
                    }
                    if let Some(m) = &self.manage {
                        body = body.child(m.clone());
                    }
                }
                Tab::Overview => body = body.child(self.render_overview(cx)),
            }
        }
        v_flex()
            .size_full()
            .bg(tok::bg_page())
            .text_color(tok::fg_primary())
            .child(head)
            .child(
                div()
                    .id("team-page-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}

impl TeamPageView {
    // the head box: banner, identity, actions
    fn render_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = super::colors(cx);
        let view = cx.entity();
        let s = self.state.read(cx);
        let Some(team) = &self.team else {
            return div().into_any_element();
        };
        let me = s.store.me.clone().unwrap_or_default();
        let role = self.my_role_in(&me);
        let captain = role.as_deref() == Some("Captain");
        let limits = self.limits();
        let name = kit::js(team, "name").unwrap_or_default().to_owned();
        let banner = limits
            .banner
            .then(|| crest::team_file(s, team, "banner", "banners"))
            .flatten();
        let level = self
            .perks
            .as_ref()
            .map(|p| read_perks(p).0)
            .or_else(|| crest::level_of(team))
            .unwrap_or(0);
        // its home server: the joined one, or the name and icon it carries
        let home_id = kit::js(team, "server")
            .or_else(|| team.get("home").and_then(|h| kit::js(h, "_id")))
            .map(str::to_owned);
        let joined = home_id.as_ref().and_then(|id| s.store.servers.get(id));
        let home_name = joined.map(|h| h.name.clone()).or_else(|| {
            team.get("home")
                .and_then(|h| kit::js(h, "name"))
                .map(str::to_owned)
        });
        let home_icon = match joined {
            Some(h) => h.icon.as_ref().and_then(|f| super::avatar::file_url(s, f)),
            None => team
                .get("home")
                .and_then(|h| h.get("icon"))
                .filter(|i| !i.is_null())
                .and_then(|f| kit::file_url_of(s, f, "icons")),
        };
        let is_joined = joined.is_some();
        let homeless = team.get("home").is_none_or(|h| h.is_null()) && !is_joined;
        let recruiting = team
            .get("recruiting")
            .and_then(|r| r.get("open"))
            .and_then(|o| o.as_bool())
            .unwrap_or(false);
        let invite = self
            .mine
            .iter()
            .any(|r| kit::js(r, "kind") == Some("Invite"));
        let application = self
            .mine
            .iter()
            .any(|r| kit::js(r, "kind") == Some("Application"));
        let chat = kit::js(team, "chat")
            .filter(|c| !c.is_empty())
            .map(str::to_owned);
        let busy = self.busy;
        let rtl = super::is_rtl();

        // the facts under the name
        let mut meta = div()
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(6.))
            .items_center();
        if let Some(r) = &role {
            meta = meta.child(chip(
                if r == "Captain" { Some("crown") } else { None },
                role_label(r),
                None,
            ));
        }
        if level > 0 {
            meta = meta.child(chip(
                Some("feather"),
                if level > 1 {
                    super::tf("Level {0}", &[kit::n(level)])
                } else {
                    t("Team features on").into_owned()
                },
                Some("wings"),
            ));
        }
        if let Some(hn) = home_name {
            let st = self.state.clone();
            let hid = home_id.clone().unwrap_or_default();
            meta = meta.child(
                hrow()
                    .id("team-home")
                    .flex_none()
                    .gap(px(6.))
                    .items_center()
                    .min_h(px(22.))
                    .px(px(8.))
                    .rounded(px(999.))
                    .border_1()
                    .border_color(tok::border_strong())
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_secondary())
                    .when(is_joined, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.text_color(tok::fg_primary()))
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| s.open_server(&hid, cx))
                            })
                    })
                    .child(match home_icon {
                        Some(u) => super::frame::square_avatar(Some(u), &hn, 14.),
                        None => icon("house", 14., tok::fg_muted()).into_any_element(),
                    })
                    .child(kit::auto_dir(&hn)),
            );
        }
        if let Some(r) = kit::js(team, "region").filter(|r| !r.is_empty()) {
            meta = meta.child(chip(Some("globe"), region_label(r), None));
        }
        meta = meta.child(chip(
            Some("users"),
            super::tf(
                "{0} of {1, plural, one {# member} other {# members}}",
                &[
                    kit::s(number(self.members.len() as i64)),
                    kit::n(limits.members),
                ],
            ),
            None,
        ));
        if recruiting {
            meta = meta.child(chip(
                Some("megaphone"),
                t("Recruiting").into_owned(),
                Some("open"),
            ));
        }

        // the actions
        let mut actions = div()
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(8.))
            .items_center();
        let act = |id: &'static str, label: String, variant: Variant, what: &'static str| {
            let v = view.clone();
            parts::button(&p, id, label, variant)
                .when(busy, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        if !this.busy {
                            this.run(what, cx)
                        }
                    })
                })
        };
        if invite {
            actions = actions
                .child(act(
                    "team-join",
                    t("Join").into_owned(),
                    Variant::Filled,
                    "accept",
                ))
                .child(act(
                    "team-decline",
                    t("Decline").into_owned(),
                    Variant::Tonal,
                    "decline",
                ));
        } else if application {
            actions = actions
                .child(chip(
                    Some("clock"),
                    t("Application sent").into_owned(),
                    None,
                ))
                .child(act(
                    "team-withdraw",
                    t("Withdraw").into_owned(),
                    Variant::Tonal,
                    "withdraw",
                ));
        } else if role.is_none() && recruiting {
            let v = view.clone();
            let applying = self.apply.is_some();
            actions = actions.child(
                parts::button(
                    &p,
                    "team-apply",
                    t("Apply to join").into_owned(),
                    Variant::Filled,
                )
                .when(busy || applying, |d| d.opacity(0.5))
                .on_click(move |_, window, cx| {
                    v.update(cx, |this, cx| this.start_apply(window, cx))
                }),
            );
        }
        if captain {
            let st = self.state.clone();
            let id = self.id.clone();
            actions = actions.child(
                parts::button(&p, "team-edit", t("Edit team").into_owned(), Variant::Tonal)
                    .child(icon("pencil-simple", 16., tok::fg_primary()))
                    .flex_row_reverse()
                    .on_click(move |_, window, cx| {
                        super::team_form::open(window, cx, &st, Some(id.clone()))
                    }),
            );
        }
        if role.is_some()
            && let Some(chat) = chat
        {
            let st = self.state.clone();
            actions = actions.child(
                parts::button(&p, "team-chat", t("Team chat").into_owned(), Variant::Tonal)
                    .child(icon("chat-circle", 16., tok::fg_primary()))
                    .flex_row_reverse()
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.navigate(Route::Conversation(chat.clone()), cx)
                        })
                    }),
            );
        }
        if role.is_none() {
            let st = self.state.clone();
            let (id, label) = (self.id.clone(), name.clone());
            actions = actions.child(
                parts::button(
                    &p,
                    "team-report",
                    t("Report team").into_owned(),
                    Variant::Text,
                )
                .on_click(move |_, window, cx| {
                    super::menus::hooks::open(
                        super::menus::hooks::Dialog::ReportContent {
                            kind: "Team",
                            id: id.clone(),
                            message: None,
                            label: Some(label.clone()),
                        },
                        window,
                        cx,
                        &st,
                    )
                }),
            );
        }
        if role.is_some() && !captain {
            let v = view.clone();
            actions = actions.child(
                confirm_button(
                    &p,
                    "team-leave",
                    t("Leave team").into_owned(),
                    None,
                    self.leave_armed,
                    false,
                    busy,
                )
                .on_click(move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        if this.busy {
                            return;
                        }
                        if this.leave_armed {
                            this.leave_armed = false;
                            this.disarm = None;
                            this.run("leave", cx);
                        } else {
                            this.arm_leave(cx);
                        }
                    })
                }),
            );
        }

        // `LogoRing`: a logo in a rounded frame; a crest bare, at its full size
        let logo = crest::team_logo_over_banner(
            s,
            team,
            80.,
            20.,
            tok::box_bg(),
            None,
            Some(limits.tag_colour),
        );
        let mut head = boxed()
            .p_0()
            .relative()
            .overflow_hidden()
            .child(div().relative().h(px(160.)).w_full().child(crest::team_art(
                team,
                banner,
                Some(limits.tag_colour),
            )))
            .child(
                hrow()
                    .gap(px(16.))
                    .items_end()
                    .px(px(16.))
                    .mt(px(-44.))
                    .child(logo)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .pb(px(2.))
                            .child(
                                hrow()
                                    .gap(px(8.))
                                    .items_center()
                                    .min_w_0()
                                    .child(
                                        kit::auto_dir(&name)
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(22.))
                                            .line_height(px(30.))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .children(teams::short_tag(Some(team))),
                            )
                            .child(meta),
                    ),
            )
            .child(div().px(px(16.)).child(actions));
        if let Some(e) = &self.error {
            head = head.child(div().px(px(16.)).child(problem(e)));
        }
        if role.is_some() && homeless {
            let st = self.state.clone();
            let id = self.id.clone();
            head = head.child(
                hrow()
                    .mx(px(16.))
                    .gap(px(8.))
                    .items_center()
                    .flex_wrap()
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(tok::rgba(243, 185, 107, 0.45))
                    .child(icon("house", 16., tok::warning()))
                    .child(
                        div().flex_1().min_w_0().text_size(px(13.)).child(
                            if captain {
                                t("This team has no home server any more. Pick a new one to keep changing the team.")
                            } else {
                                t("This team has no home server any more. The captain picks a new one.")
                            }
                            .into_owned(),
                        ),
                    )
                    .when(captain, |d| {
                        d.child(
                            parts::button(&p, "team-pick-home", t("Pick a home server").into_owned(), Variant::Filled)
                                .on_click(move |_, window, cx| super::team_form::open(window, cx, &st, Some(id.clone()))),
                        )
                    }),
            );
        }
        let _ = rtl;
        head.child(div().h(px(4.)))
            // the box's corners stay round over the banner (GPUI clips square)
            .child(crest::corner_mask(
                crate::ui::kit::shape::card(),
                tok::bg_page(),
                tok::card_border(),
                None,
            ))
            .into_any_element()
    }

    fn render_tabs(&self, tab: Tab, recruiter: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut row = hrow().gap(px(4.)).items_center().flex_none();
        let mut items = vec![
            (Tab::Overview, "team-tab-overview", t("Overview")),
            (Tab::Wings, "team-tab-wings", t("Wings")),
        ];
        if recruiter {
            items.push((Tab::Manage, "team-tab-manage", t("Manage")));
        }
        for (value, id, label) in items {
            let selected = value == tab;
            let st = self.state.clone();
            let team = self.id.clone();
            row = row.child(
                hrow()
                    .id(id)
                    .h(px(32.))
                    .px(px(12.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if selected {
                        tok::fg_primary()
                    } else {
                        tok::fg_secondary()
                    })
                    .when(selected, |d| d.bg(tok::slate1()))
                    .when(!selected, |d| {
                        d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                    })
                    .on_click(move |_, _, cx| {
                        let page = match value {
                            Tab::Overview => TeamsPage::Team(team.clone()),
                            Tab::Wings => TeamsPage::Wings(team.clone()),
                            Tab::Manage => TeamsPage::Manage(team.clone()),
                        };
                        open_team(&st, cx, page)
                    })
                    .child(label.into_owned()),
            );
        }
        let _ = cx;
        row.into_any_element()
    }

    /// `TeamOverview`: about, record, trophies and the roster.
    fn render_overview(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = super::colors(cx);
        let s = self.state.read(cx);
        let Some(team) = &self.team else {
            return div().into_any_element();
        };
        let description = kit::js(team, "description")
            .unwrap_or_default()
            .trim()
            .to_owned();
        let games = strings(team.get("games"));
        let languages = strings(team.get("languages"));
        let mut items: Vec<(String, AnyElement)> = vec![];
        if !games.is_empty() {
            items.push((
                t_ctx("team fact", "Games").into_owned(),
                kit::auto_dir(&games.join(" · ")).into_any_element(),
            ));
        }
        if let Some(r) = kit::js(team, "region").filter(|r| !r.is_empty()) {
            items.push((
                t_ctx("team fact", "Region").into_owned(),
                div().child(region_label(r)).into_any_element(),
            ));
        }
        if !languages.is_empty() {
            let names: Vec<String> = languages
                .iter()
                .map(|c| super::language_names::language_name(c))
                .collect();
            items.push((
                t_ctx("team fact", "Languages").into_owned(),
                div().child(names.join(" · ")).into_any_element(),
            ));
        }
        if let Some(d) = date_label(team.get("created_at")) {
            items.push((
                t_ctx("team fact", "Founded").into_owned(),
                div().child(d).into_any_element(),
            ));
        }
        let note_text = team
            .get("recruiting")
            .filter(|r| r.get("open").and_then(|o| o.as_bool()).unwrap_or(false))
            .and_then(|r| kit::js(r, "note"))
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        let about = boxed()
            .child(box_title(t("About").into_owned()))
            .child(if description.is_empty() {
                note(t("No description yet.").into_owned()).into_any_element()
            } else {
                kit::auto_dir(&description)
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .into_any_element()
            })
            .when(!items.is_empty(), |d| d.child(facts(items)))
            .when_some(note_text, |d, n| {
                d.child(
                    hrow()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(13.))
                        .text_color(tok::fg_secondary())
                        .child(icon("megaphone", 14., tok::fg_secondary()))
                        .child(kit::auto_dir(&n)),
                )
            });

        let rec = team.get("record");
        let num = |k: &str| {
            rec.and_then(|r| r.get(k))
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
        };
        let record_facts = facts(vec![
            (
                t("Tournaments").into_owned(),
                div().child(number(num("tournaments"))).into_any_element(),
            ),
            (
                t("Tournament wins").into_owned(),
                div().child(number(num("wins"))).into_any_element(),
            ),
            (
                t("Matches won").into_owned(),
                div().child(number(num("matches_won"))).into_any_element(),
            ),
            (
                t("Matches lost").into_owned(),
                div().child(number(num("matches_lost"))).into_any_element(),
            ),
        ]);
        let trophies = team
            .get("trophies")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        let mut record = boxed()
            .child(box_title(t_ctx("team record", "Record").into_owned()))
            .child(record_facts);
        if trophies.is_empty() {
            record = record.child(note(t("No trophies yet.").into_owned()));
        } else {
            let mut list = v_flex();
            for trophy in &trophies {
                let placed = trophy.get("placed").and_then(|p| p.as_i64()).unwrap_or(0);
                let place = match placed {
                    1 => t("Champion").into_owned(),
                    2 => t("Runner-up").into_owned(),
                    n => t_args("Place {value}", &[("value", kit::n(n))]),
                };
                let mut sub = place;
                if let Some(sv) = kit::js(trophy, "server_name").filter(|x| !x.is_empty()) {
                    sub = format!("{sub} · {sv}");
                }
                if let Some(d) = date_label(trophy.get("at")) {
                    sub = format!("{sub} · {d}");
                }
                let name = kit::js(trophy, "tournament_name")
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| t("Tournament").into_owned());
                let colour = match placed {
                    1 => tok::hex(0xF2B71F),
                    2 => tok::hex(0xB9C1CD),
                    3 => tok::hex(0xA8632E),
                    _ => tok::fg_muted(),
                };
                let mark = div()
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("medal", 20., colour));
                list = list.child(person_row(
                    mark.into_any_element(),
                    &name,
                    vec![sub_line(&sub)],
                    None,
                ));
            }
            record = record.child(list);
        }

        let mut people = boxed().child(box_title(t("Members").into_owned()));
        if self.members.is_empty() {
            people = people.child(empty_line(t("No members yet.").into_owned()));
        } else {
            let mut list = v_flex();
            for m in sort_members(&self.members) {
                let (user, role, _) = member_of(&m);
                let name = name_of(s, &user);
                let st = self.state.clone();
                let known = s.store.users.contains_key(&user);
                let uid = user.clone();
                let row = person_row(
                    person_picture(&p, s, &user, 32., cx),
                    &name,
                    vec![],
                    Some(
                        chip(
                            if role == "Captain" {
                                Some("crown")
                            } else {
                                None
                            },
                            role_label(&role),
                            None,
                        )
                        .into_any_element(),
                    ),
                )
                .id(SharedString::from(format!("team-member-{user}")))
                .when(known, |d| {
                    d.cursor_pointer().on_click(move |_, window, cx| {
                        super::profile::open(window, cx, &st, &uid, None)
                    })
                });
                list = list.child(row);
            }
            people = people.child(list);
        }
        v_flex()
            .gap(px(20.))
            .child(about)
            .child(record)
            .child(people)
            .into_any_element()
    }

    /// `ApplyForm`
    fn render_apply(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = super::colors(cx);
        let Some(a) = &self.apply else {
            return div().into_any_element();
        };
        let team = self.team.clone().unwrap_or_default();
        let name = kit::js(&team, "name").unwrap_or_default().to_owned();
        let questions = questions_of(&team);
        let mut b = boxed()
            .child(box_title(super::tf("Apply to {0}", &[kit::s(name)])))
            .child(textarea_field(
                "team-apply-message",
                &a.message,
                t("Message (optional)").into_owned(),
                limits::MESSAGE,
                None,
                window,
                cx,
            ));
        for (i, (q, input)) in questions.iter().zip(a.answers.iter()).enumerate() {
            b = b.child(
                fields::field(SharedString::from(format!("team-apply-answer-{i}")), input)
                    .label(q.clone())
                    .counter(limits::ANSWER)
                    .render(window, cx),
            );
        }
        let incomplete = a
            .answers
            .iter()
            .any(|x| x.read(cx).value().trim().is_empty());
        if let Some(e) = &a.error {
            b = b.child(problem(e));
        }
        let (v1, v2) = (cx.entity(), cx.entity());
        let busy = a.busy;
        b.child(
            hrow()
                .gap(px(8.))
                .child(
                    parts::button(
                        &p,
                        "team-apply-send",
                        t("Send application").into_owned(),
                        Variant::Filled,
                    )
                    .when(busy || incomplete, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        v1.update(cx, |this, cx| {
                            let ready = this.apply.as_ref().is_some_and(|a| {
                                !a.busy
                                    && a.answers
                                        .iter()
                                        .all(|x| !x.read(cx).value().trim().is_empty())
                            });
                            if ready {
                                this.send_apply(cx)
                            }
                        })
                    }),
                )
                .child(
                    parts::button(
                        &p,
                        "team-apply-cancel",
                        t("Cancel").into_owned(),
                        Variant::Text,
                    )
                    .on_click(move |_, _, cx| {
                        v2.update(cx, |this, cx| {
                            this.apply = None;
                            cx.notify();
                        })
                    }),
                ),
        )
        .into_any_element()
    }

    /// `TeamWings`: the level, the Wings, the way to give more, and what each level unlocks.
    fn render_wings(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = super::colors(cx);
        let s = self.state.read(cx);
        let Some(team) = &self.team else {
            return div().into_any_element();
        };
        let (level, wings) = match &self.perks {
            Some(pk) => {
                let (l, w, _) = read_perks(pk);
                (l, w)
            }
            None => (
                crest::level_of(team).unwrap_or(0),
                team.get("wings").and_then(|w| w.as_i64()).unwrap_or(0),
            ),
        };
        let levels = perk_levels(self.perks.as_ref());
        let single = levels.len() < 2;
        let next = self
            .perks
            .as_ref()
            .and_then(|_| levels.iter().find(|l| l.1 > wings).cloned());
        let server_level = self
            .perks
            .as_ref()
            .and_then(|pk| pk.get("server_level"))
            .and_then(|x| x.as_i64())
            .unwrap_or(0);
        let home = (level > 0 && server_level >= level)
            .then(|| {
                team.get("home")
                    .and_then(|h| kit::js(h, "name"))
                    .map(str::to_owned)
            })
            .flatten();
        let on = level > 0;
        let status_title = if single {
            if on {
                t("Team features on")
            } else {
                t("Team features off")
            }
            .into_owned()
        } else if on {
            super::tf("Level {0}", &[kit::n(level)])
        } else {
            t("No level yet").into_owned()
        };
        let mut line = super::tf(
            "{0, plural, one {# Wing} other {# Wings}}",
            &[kit::n(wings)],
        );
        match &next {
            None => {
                line = format!(
                    "{line} · {}",
                    if single {
                        t("everything is on")
                    } else {
                        t("highest level reached")
                    }
                );
            }
            Some(n) => {
                let more = (n.1 - wings).max(0);
                let rest = if single {
                    super::tf(
                        "{0, plural, one {# more turns them on} other {# more turn them on}}",
                        &[kit::n(more)],
                    )
                } else {
                    super::tf(
                        "{0} more to level {1}",
                        &[kit::s(number(more)), kit::s(number(n.0))],
                    )
                };
                line = format!("{line} · {rest}");
            }
        }
        let fill = match &next {
            Some(n) if n.1 > 0 => (wings as f32 / n.1 as f32).clamp(0., 1.),
            _ => 1.,
        };
        let st = self.state.clone();
        let id = self.id.clone();
        let first_wings = levels.first().map(|l| l.1).unwrap_or(2);
        let status = boxed()
            .child(hrow().child(box_title(t("Wings").into_owned())))
            .child(
                hrow()
                    .gap(px(12.))
                    .items_center()
                    // `Seal`: the feather, grey while off and the accent once on;
                    // drawn bare (design rules: no icon in a tile or a circle)
                    .child(icon("feather", 32., if on { tok::accent() } else { tok::fg_muted() }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(kit::start(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(status_title)))
                            .child(kit::start(div().text_size(px(13.)).text_color(tok::fg_secondary()).child(line)))
                            .when_some(home, |d, h| {
                                d.child(
                                    hrow()
                                        .gap(px(4.))
                                        .items_center()
                                        .text_size(px(13.))
                                        .text_color(tok::fg_secondary())
                                        .child(icon("house", 14., tok::fg_secondary()))
                                        .child(kit::auto_dir(&h)),
                                )
                            }),
                    )
                    .child(
                        parts::button(&p, "team-give-wings", t("Give Wings").into_owned(), Variant::Filled)
                            .child(icon("feather", 16., gpui::white()))
                            .flex_row_reverse()
                            .on_click(move |_, window, cx| give_wings(&st, &id, window, cx)),
                    ),
            )
            .child(
                div().from_start().h(px(6.)).w_full().rounded(px(3.)).bg(tok::slate1()).child(
                    div().h_full().w(gpui::relative(fill)).rounded(px(3.)).bg(tok::accent()),
                ),
            )
            .child(note(super::tf(
                "{0, plural, one {Members give the team Wings; # Wing turns on all the team features below. A home server with Wings does the same.} other {Members give the team Wings; # Wings turn on all the team features below. A home server with Wings does the same.}}",
                &[kit::n(first_wings)],
            )));
        let mut out = v_flex().gap(px(20.)).child(status);
        if self.perks.is_some() {
            let mut grid = div()
                .flex()
                .flex_wrap()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .gap(px(12.));
            for (lvl, need, lim) in &levels {
                let unlocked = level >= *lvl;
                let mut perks = v_flex().gap(px(8.));
                for (ic, value, label, off) in perk_lines(lim) {
                    perks = perks.child(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .when(off, |d| d.opacity(0.5))
                            .child(icon(
                                ic,
                                16.,
                                if unlocked && !off {
                                    tok::accent()
                                } else {
                                    tok::fg_muted()
                                },
                            ))
                            .child(
                                kit::auto_dir(&value)
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child(label),
                            ),
                    );
                }
                grid = grid.child(
                    boxed()
                        .flex_1()
                        .min_w(px(260.))
                        .when(unlocked, |d| d.border_color(tok::rgba(224, 25, 95, 0.55)))
                        .child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .child(box_title(if single {
                                    t("Team features").into_owned()
                                } else {
                                    super::tf("Level {0}", &[kit::n(*lvl)])
                                }))
                                .child(div().text_size(px(12.)).text_color(tok::fg_muted()).child(
                                    if unlocked {
                                        t("Unlocked").into_owned()
                                    } else {
                                        super::tf(
                                            "{0, plural, one {From # Wing} other {From # Wings}}",
                                            &[kit::n(*need)],
                                        )
                                    },
                                )),
                        )
                        .child(perks),
                );
            }
            out = out.child(grid);
        }
        let _ = s;
        out.into_any_element()
    }
}

/// `useTeamPerkLines`: (icon, value, label, off).
fn perk_lines(l: &crest::Limits) -> Vec<(&'static str, String, String, bool)> {
    vec![
        (
            "image",
            t("Banner").into_owned(),
            t("On the team page and Discover").into_owned(),
            !l.banner,
        ),
        (
            "gif",
            t("Animated logo").into_owned(),
            t("A moving team logo").into_owned(),
            !l.animated_logo,
        ),
        ("users", number(l.members), t("Members").into_owned(), false),
        (
            "crown",
            number(l.cocaptains),
            t("Co-captains").into_owned(),
            false,
        ),
        (
            "megaphone",
            t("Featured on Discover").into_owned(),
            t("Highlighted in Recruiting now").into_owned(),
            !l.featured,
        ),
    ]
}

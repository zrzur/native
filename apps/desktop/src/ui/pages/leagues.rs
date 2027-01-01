//! (lane pages) Leagues, ported from `src/interface/leagues/Leagues.tsx` and
//! `components/client/leagues.ts`.
//!
//! | web                                  | here                              |
//! |--------------------------------------|-----------------------------------|
//! | `LeaguesRoute`, `LeaguesFrame`       | [`Page::render`], `frame`         |
//! | `SeasonList`                         | `render_list`                     |
//! | `SeasonPage`                         | `render_season`                   |
//! | `useLeagueLabels` (state, rank) + `useTeamLabels` (region, number, date) | [`state_label`], [`region_label`], [`date_label`] |
//! | `leaguesAvailable`, `leagueApi.list/table` | [`available`], `load_list`, `load_season` |
//! | teams `parts` (Box, BoxHead, Chip, Empty, Loading, Note, Tabs, TeamLogo) and `GameArt` | `boxed`, `box_head`, `chip`, `empty`, `square_avatar` |
//!
//! `GET /leagues?state=`, `GET /leagues/:season?limit=50&offset=`.

use chrono::{DateTime, Local, TimeZone, Utc};
use gpui::{
    AnyElement, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::super::frame::square_avatar;
use super::super::home_kit::{self as kit, hrow, js, tok};
use super::super::settings::parts::{self, Variant};
use crate::state::{AppState, Route};

const PAGE: usize = 50;
const STATES: [&str; 3] = ["Active", "Upcoming", "Closed"];
/// `LEAGUE_FULL_POINTS_ENTRIES`
const FULL_POINTS_ENTRIES: i64 = 8;

/// `leaguesAvailable`: leagues and teams both on.
pub fn available(s: &AppState) -> bool {
    s.config
        .as_ref()
        .is_some_and(|c| c.feature("leagues") && c.feature("teams"))
}

/// A season's state in the reader's language.
pub fn state_label(value: &str) -> String {
    match value {
        "Upcoming" => t_ctx("league season", "Upcoming"),
        "Active" => t_ctx("league season", "Active"),
        "Closed" => t_ctx("league season", "Finished"),
        other => return other.to_owned(),
    }
    .into_owned()
}

/// A region's name (`useRegionName`).
pub fn region_label(value: &str) -> String {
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

/// A stamp of the API: an ISO time or milliseconds.
fn stamp(v: Option<&Value>) -> Option<DateTime<Local>> {
    match v? {
        Value::String(s) => DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&Local)),
        Value::Number(n) => Utc
            .timestamp_millis_opt(n.as_i64()?)
            .single()
            .map(|d| d.with_timezone(&Local)),
        _ => None,
    }
}

/// `date`: one date format for teams and tournaments, «7 ديسمبر 2026».
pub fn date_label(v: Option<&Value>) -> String {
    let Some(d) = stamp(v) else {
        return String::new();
    };
    let pattern = match zrzur_i18n::locale().code() {
        "zh-Hans" => "%Y年%-m月%-d日",
        "de" => "%-d. %B %Y",
        "es" => "%-d de %B de %Y",
        _ => "%-d %B %Y",
    };
    crate::ui::dir_text::line(d.format_localized(pattern, chrono_locale()).to_string()).to_string()
}

fn num(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

/// `rank`: "#3"
fn rank(n: i64) -> String {
    format!("#{n}")
}

enum Load<T> {
    Loading,
    Done(T),
    Failed(String),
}

/// `Leagues` (`/leagues/:season?`).
pub struct Page {
    state: Entity<AppState>,
    /// `SeasonList`
    tab: &'static str,
    list_asked: Option<&'static str>,
    list: Load<Vec<Value>>,
    /// `SeasonPage`
    season_asked: Option<String>,
    season: Load<Value>,
    rows: Vec<Value>,
    total: usize,
    more: bool,
}

impl Page {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            tab: "Active",
            list_asked: None,
            list: Load::Loading,
            season_asked: None,
            season: Load::Loading,
            rows: vec![],
            total: 0,
            more: false,
        }
    }

    /// `leagues [season]`, `leagues-tab <Active|Upcoming|Closed>`
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        match name {
            "leagues" => {
                let season = arg.split_whitespace().next().map(str::to_owned);
                self.state
                    .update(cx, |s, cx| s.navigate(Route::Leagues { season }, cx));
                true
            }
            "leagues-tab" => {
                if let Some(t) = STATES.iter().find(|s| s.eq_ignore_ascii_case(arg.trim())) {
                    self.tab = t;
                    cx.notify();
                }
                true
            }
            _ => false,
        }
    }

    fn load_list(&mut self, cx: &mut Context<Self>) {
        let wanted = self.tab;
        self.list_asked = Some(wanted);
        self.list = Load::Loading;
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.leagues(None, None, Some(wanted)).await },
            move |this: &mut Self, r, cx| {
                // only the newest request fills the list
                if this.list_asked != Some(wanted) {
                    return;
                }
                this.list = match r {
                    Ok(Value::Array(a)) => Load::Done(a),
                    Ok(_) => Load::Done(vec![]),
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
        );
    }

    fn load_season(&mut self, id: String, offset: usize, cx: &mut Context<Self>) {
        if offset == 0 {
            self.season = Load::Loading;
            self.rows.clear();
        } else {
            self.more = true;
        }
        let season = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.league_table(&season, PAGE as u32, offset as u32).await },
            move |this: &mut Self, r, cx| {
                this.more = false;
                if this.season_asked.as_deref() != Some(id.as_str()) {
                    return;
                }
                match r {
                    Ok(table) => {
                        let rows = table
                            .get("rows")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        this.total =
                            table.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
                        if offset == 0 {
                            this.rows = rows;
                            this.season =
                                Load::Done(table.get("season").cloned().unwrap_or(Value::Null));
                        } else {
                            this.rows.extend(rows);
                        }
                    }
                    Err(e) => this.season = Load::Failed(e),
                }
                cx.notify();
            },
        );
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.list_asked != Some(self.tab) {
            self.load_list(cx);
        }
        let this = cx.entity().downgrade();
        let mut tabs = super::list_tabs().flex_none();
        for value in STATES {
            let this = this.clone();
            tabs = tabs.child(
                super::list_tab(
                    format!("leagues-tab-{value}"),
                    state_label(value),
                    self.tab == value,
                )
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| {
                        v.tab = value;
                        cx.notify();
                    });
                }),
            );
        }
        let content: AnyElement = match &self.list {
            Load::Failed(e) => problem(e.clone(), cx),
            Load::Loading => super::skeletons(),
            Load::Done(list) if list.is_empty() => empty(
                match self.tab {
                    "Active" => t("No season is running right now."),
                    "Upcoming" => t("No season is planned yet."),
                    _ => t("No season has finished yet."),
                }
                .into_owned(),
            ),
            Load::Done(list) => {
                let mut cards = v_flex().gap(px(8.));
                for season in list {
                    cards = cards.child(self.season_card(season, cx));
                }
                cards.into_any_element()
            }
        };
        v_flex()
            .gap(px(16.))
            .child(
                kit::start(div())
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(crate::ui::dir_text::says(t("Teams earn ranking points from their places in public tournaments. Each season is one game in one region."))),
            )
            .child(tabs)
            .child(content)
            .into_any_element()
    }

    /// One season of the list: its game, name, game and region, dates, state.
    fn season_card(&self, season: &Value, _cx: &mut Context<Self>) -> AnyElement {
        let id = js(season, "_id").unwrap_or_default().to_owned();
        let name = js(season, "name").unwrap_or_default().to_owned();
        let game = season.get("game").cloned().unwrap_or(Value::Null);
        let game_name = js(&game, "name").unwrap_or_default().to_owned();
        let state = js(season, "state").unwrap_or_default().to_owned();
        let st = self.state.clone();
        let target = id.clone();
        hrow()
            .id(SharedString::from(format!("league-season-{id}")))
            .items_center()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .shadow(kit::card_lift())
            .hover(|d| d.bg(tok::card_bg_hover()))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let route = Route::Leagues {
                    season: Some(target.clone()),
                };
                st.update(cx, |s, cx| s.navigate(route, cx));
            })
            .child(game_art(self.state.read(_cx), &game, 48.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        kit::auto_dir(&name)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary()),
                    )
                    .child(
                        kit::start(div())
                            .text_size(px(13.))
                            .text_color(tok::fg_secondary())
                            .child(format!(
                                "{game_name} · {}",
                                region_label(js(season, "region").unwrap_or_default())
                            )),
                    )
                    .child(
                        kit::start(div())
                            .text_size(px(13.))
                            .text_color(tok::fg_muted())
                            .child(format!(
                                "{} – {}",
                                date_label(season.get("starts_at")),
                                date_label(season.get("ends_at"))
                            )),
                    ),
            )
            .child(chip(None, state_label(&state), state == "Active"))
            .child(kit::icon("caret-right", 16., tok::fg_muted()))
            .into_any_element()
    }

    fn render_season(
        &mut self,
        id: String,
        cx: &mut Context<Self>,
    ) -> (Option<String>, AnyElement) {
        if self.season_asked.as_deref() != Some(id.as_str()) {
            self.season_asked = Some(id.clone());
            self.load_season(id.clone(), 0, cx);
        }
        let season = match &self.season {
            Load::Failed(e) => return (None, problem(e.clone(), cx)),
            Load::Loading => return (None, super::skeletons()),
            Load::Done(s) => s.clone(),
        };
        let p = crate::ui::colors(cx);
        let name = js(&season, "name").unwrap_or_default().to_owned();
        let state = js(&season, "state").unwrap_or_default().to_owned();
        let game = season.get("game").cloned().unwrap_or(Value::Null);

        // the head: game art, name, chips
        let head = boxed(
            hrow()
                .items_center()
                .gap(px(16.))
                .child(game_art(self.state.read(cx), &game, 64.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(8.))
                        .child(
                            kit::auto_dir(&name)
                                .text_size(px(20.))
                                .font_weight(FontWeight(650.))
                                .text_color(tok::header_primary()),
                        )
                        .child(
                            hrow()
                                .flex_wrap()
                                .gap(px(6.))
                                .child(chip(None, state_label(&state), state == "Active"))
                                .child(chip(
                                    Some(
                                        kit::icon("game-controller", 14., tok::fg_secondary())
                                            .into_any_element(),
                                    ),
                                    js(&game, "name").unwrap_or_default().to_owned(),
                                    false,
                                ))
                                .child(chip(
                                    Some(
                                        kit::icon("globe", 14., tok::fg_secondary())
                                            .into_any_element(),
                                    ),
                                    region_label(js(&season, "region").unwrap_or_default()),
                                    false,
                                ))
                                .child(chip(
                                    Some(
                                        kit::icon("calendar", 14., tok::fg_secondary())
                                            .into_any_element(),
                                    ),
                                    format!(
                                        "{} – {}",
                                        date_label(season.get("starts_at")),
                                        date_label(season.get("ends_at"))
                                    ),
                                    false,
                                )),
                        ),
                )
                .into_any_element(),
        );

        // the table
        let table_title = if state == "Closed" {
            t("Final standings")
        } else {
            t("Standings")
        }
        .into_owned();
        let mut table_box = v_flex().gap(px(12.)).child(box_head(
            None,
            table_title,
            (self.total > 0).then(|| {
                crate::ui::tf(
                    "{0, plural, one {# team} other {# teams}}",
                    &[self.total.into()],
                )
            }),
        ));
        if self.rows.is_empty() {
            table_box = table_box.child(empty(t("No team has points yet. Points come when a public tournament of this game ends.").into_owned()));
        } else {
            table_box = table_box.child(self.table(cx));
            if self.rows.len() < self.total {
                let this = cx.entity().downgrade();
                let id2 = id.clone();
                let busy = self.more;
                table_box = table_box.child(
                    div().child(
                        parts::button(
                            &p,
                            "league-more",
                            t("Show more").into_owned(),
                            Variant::Tonal,
                        )
                        .when(busy, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                if !v.more {
                                    let offset = v.rows.len();
                                    v.load_season(id2.clone(), offset, cx);
                                }
                            });
                        }),
                    ),
                );
            }
        }
        let table_box = boxed(table_box.into_any_element());

        // how points work
        let points = season.get("points").cloned().unwrap_or(Value::Null);
        let tiers = [
            (t("1st place"), num(&points, "first")),
            (t("2nd place"), num(&points, "second")),
            (t("3rd and 4th"), num(&points, "top4")),
            (t("5th to 8th"), num(&points, "top8")),
            (t("Took part"), num(&points, "played")),
        ];
        let mut tier_list = v_flex().gap(px(2.));
        for (place, value) in tiers {
            tier_list = tier_list.child(point_line(
                place.into_owned(),
                crate::ui::tf(
                    "{0, plural, one {# point} other {# points}}",
                    &[value.into()],
                ),
            ));
        }
        let rules = [
            crate::ui::tf(
                "A team's best {0, plural, one {# result counts} other {# results count}}, at most {1} from one server.",
                &[
                    num(&season, "best_results").into(),
                    num(&season, "per_server").into(),
                ],
            ),
            crate::ui::tf(
                "A tournament counts when it is public, of this game and region, and has at least {0} Zrzur teams.",
                &[num(&season, "min_entries").into()],
            ),
            zrzur_i18n::t_args(
                "With fewer than {LEAGUE_FULL_POINTS_ENTRIES} teams, a tournament gives half points.",
                &[("LEAGUE_FULL_POINTS_ENTRIES", FULL_POINTS_ENTRIES.into())],
            ),
            t("Level teams are ordered by titles, then by top-4 places.").into_owned(),
        ];
        let mut rule_list = v_flex().gap(px(6.));
        for r in rules {
            rule_list = rule_list.child(
                hrow()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .mt(px(8.))
                            .size(px(4.))
                            .rounded_full()
                            .bg(tok::fg_muted()),
                    )
                    .child(
                        kit::start(div())
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(tok::fg_secondary())
                            .child(r),
                    ),
            );
        }
        let rules_box = boxed(
            v_flex()
                .gap(px(12.))
                .child(box_head(
                    Some(
                        Icon::new(L::ListChecks)
                            .size(px(18.))
                            .text_color(tok::fg_secondary())
                            .into_any_element(),
                    ),
                    t("How points work").into_owned(),
                    None,
                ))
                .child(tier_list)
                .child(rule_list)
                .into_any_element(),
        );

        // prizes
        let prizes = season
            .get("prizes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut prize_box = v_flex().gap(px(12.)).child(box_head(
            Some(
                Icon::new(L::Award)
                    .size(px(18.))
                    .text_color(tok::fg_secondary())
                    .into_any_element(),
            ),
            t("Prizes").into_owned(),
            None,
        ));
        if prizes.is_empty() {
            prize_box = prize_box.child(note(t("This season has no prizes.").into_owned()));
        } else {
            let mut list = v_flex().gap(px(2.));
            for prize in &prizes {
                let from = num(prize, "from");
                let to = num(prize, "to");
                let place = if from == to {
                    rank(from)
                } else {
                    format!("{} – {}", rank(from), rank(to))
                };
                let wings = prize
                    .get("wings")
                    .and_then(Value::as_i64)
                    .filter(|w| *w > 0);
                let what = match wings {
                    Some(w) => {
                        crate::ui::tf("{0, plural, one {# Wing} other {# Wings}}", &[w.into()])
                    }
                    None => js(prize, "note")
                        .map(str::to_owned)
                        .unwrap_or_else(|| t("To be announced").into_owned()),
                };
                list = list.child(point_line(place, what));
            }
            prize_box = prize_box.child(list).child(note(
                t("Prizes are not decided yet. Nothing is paid out for now.").into_owned(),
            ));
        }
        let prize_box = boxed(prize_box.into_any_element());

        let body = v_flex()
            .gap(px(16.))
            .child(head)
            .child(table_box)
            .child(
                hrow()
                    .items_start()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().child(rules_box))
                    .child(div().flex_1().min_w_0().child(prize_box)),
            )
            .into_any_element();
        (Some(name), body)
    }

    /// `Table`: rank, team, points, played, titles, top 4.
    fn table(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let cell = |text: String, w: f32, bold: bool| {
            div()
                .flex_none()
                .w(px(w))
                .text_size(px(14.))
                .when(bold, |d| {
                    d.font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                })
                .when(!bold, |d| d.text_color(tok::fg_secondary()))
                .child(text)
        };
        let head_cell = |text: String, w: f32| {
            div()
                .flex_none()
                .w(px(w))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .overflow_hidden()
                .whitespace_nowrap()
                .child(text)
        };
        let mut table = v_flex().w_full().child(
            hrow()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(8.))
                .border_b_1()
                .border_color(tok::border_subtle())
                .child(head_cell("#".into(), 36.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_muted())
                        .child(t("Team").into_owned()),
                )
                .child(head_cell(t("Points").into_owned(), 64.))
                .child(
                    div()
                        .id("league-played-head")
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Tournaments played this season").into_owned(),
                        ))
                        .child(head_cell(t_ctx("league table", "Played").into_owned(), 64.)),
                )
                .child(head_cell(t("Titles").into_owned(), 56.))
                .child(
                    div()
                        .id("league-top4-head")
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Places 1 to 4").into_owned(),
                        ))
                        .child(head_cell(t("Top 4").into_owned(), 56.)),
                ),
        );
        for row in &self.rows {
            let r = num(row, "rank");
            let team = row.get("team").cloned().unwrap_or(Value::Null);
            let team_id = js(&team, "_id").unwrap_or_default().to_owned();
            let team_name = js(&team, "name").unwrap_or_default().to_owned();
            let tag = js(&team, "tag").unwrap_or_default().to_owned();
            let logo = team
                .get("logo")
                .filter(|v| !v.is_null())
                .and_then(|f| kit::file_url_of(s, f, "icons"));
            let podium: Option<Hsla> = match r {
                1 => Some(tok::hex(0xf5c451)),
                2 => Some(tok::hex(0xc9ced8)),
                3 => Some(tok::hex(0xd99a6c)),
                _ => None,
            };
            table = table.child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(tok::border_subtle())
                    .child(
                        div()
                            .flex_none()
                            .w(px(36.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(podium.unwrap_or(tok::fg_secondary()))
                            .child(r.to_string()),
                    )
                    .child(
                        hrow()
                            .id(SharedString::from(format!("league-team-{team_id}")))
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .items_center()
                            .cursor_pointer()
                            .on_click({
                                let st = self.state.clone();
                                move |_, _, cx| open_team(&st, &team_id, cx)
                            })
                            .child(square_avatar(logo, &team_name, 24.))
                            .child(
                                kit::auto_dir(&team_name)
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary()),
                            )
                            .when(!tag.is_empty(), |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(tok::fg_muted())
                                        .child(tag),
                                )
                            }),
                    )
                    .child(cell(num(row, "points").to_string(), 64., true))
                    .child(cell(num(row, "played").to_string(), 64., false))
                    .child(cell(num(row, "titles").to_string(), 56., false))
                    .child(cell(num(row, "top4").to_string(), 56., false)),
            );
        }
        div()
            .id("league-table-scroll")
            .w_full()
            .overflow_x_scroll()
            .child(div().min_w(px(480.)).child(table))
            .into_any_element()
    }
}

/// A team opens on its page in the app (`/team/:id`, `ui/team_page.rs`).
fn open_team(state: &gpui::Entity<AppState>, id: &str, cx: &mut gpui::App) {
    super::super::teams::open_team(
        state,
        cx,
        super::super::teams::TeamsPage::Team(id.to_owned()),
    );
}

/// `GameArt` of a league's game: its cover, or its initials.
fn game_art(state: &AppState, game: &Value, size: f32) -> AnyElement {
    // (privacy lane) an outside cover only through the media proxy
    let cover = js(game, "cover")
        .filter(|c| c.starts_with("https://"))
        .and_then(|c| crate::ui::avatar::proxy_file(state, c));
    square_avatar(cover, js(game, "name").unwrap_or("?"), size)
}

/// `Box` of the teams pages.
fn boxed(body: AnyElement) -> AnyElement {
    v_flex()
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
        .child(body)
        .into_any_element()
}

/// `BoxHead`: an icon, the title, a quiet note at the end.
fn box_head(icon: Option<AnyElement>, title: String, aside: Option<String>) -> impl IntoElement {
    hrow()
        .items_center()
        .gap(px(8.))
        .children(icon)
        .child(
            kit::start(div())
                .flex_1()
                .min_w_0()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::header_primary())
                .child(title),
        )
        .children(aside.map(|a| {
            div()
                .text_size(px(13.))
                .text_color(tok::fg_muted())
                .child(a)
        }))
}

/// `Chip`; `open` is the green tone of a running season.
fn chip(icon: Option<AnyElement>, text: String, open: bool) -> impl IntoElement {
    hrow()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(24.))
        .px(px(8.))
        .rounded(px(999.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(open, |d| {
            d.bg(tok::success().opacity(0.16))
                .text_color(tok::success())
        })
        .when(!open, |d| {
            d.bg(tok::fg_primary().opacity(0.07))
                .text_color(tok::fg_secondary())
        })
        .children(icon)
        .child(text)
}

/// `PointList` line: the place, then the value.
fn point_line(place: String, value: String) -> impl IntoElement {
    hrow()
        .items_center()
        .gap(px(12.))
        .py(px(6.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .child(
            kit::start(div())
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child(place),
        )
        .child(
            kit::auto_dir(&value)
                .flex_none()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary()),
        )
}

fn note(text: String) -> impl IntoElement {
    kit::start(div())
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(crate::ui::dir_text::says(text))
}

/// `Empty`
fn empty(text: String) -> AnyElement {
    v_flex()
        .items_center()
        .p(px(24.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
        // (lane sweep) the full stop of an Arabic sentence at its left end
        .child(
            div()
                .text_center()
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child(crate::ui::dir_text::says(text)),
        )
        .into_any_element()
}

/// `TeamProblem`
fn problem(error: String, cx: &mut Context<Page>) -> AnyElement {
    let p = crate::ui::colors(cx);
    let this = cx.entity().downgrade();
    super::problem_box()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::danger())
                .child(t("Something went wrong.").into_owned()),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(tok::fg_secondary())
                .child(error),
        )
        .child(
            parts::button(
                &p,
                "leagues-retry",
                t("Try again").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |v, cx| {
                    v.list_asked = None;
                    v.season_asked = None;
                    cx.notify();
                });
            }),
        )
        .into_any_element()
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let season = match &crate::ui::tabs::route_for(cx.entity_id(), s) {
            Route::Leagues { season } => season.clone(),
            _ => None,
        };
        let on = available(s);
        let (title, body, back) = if !on {
            (
                None,
                empty(t("Leagues aren't available here.").into_owned()),
                false,
            )
        } else if let Some(id) = season {
            let (title, body) = self.render_season(id, cx);
            (title, body, true)
        } else {
            (None, self.render_list(cx), false)
        };
        let st = self.state.clone();
        let title = title.unwrap_or_else(|| t("Leagues").into_owned());
        let header = hrow()
            .flex_none()
            .h(px(56.))
            .px(px(20.))
            .gap(px(8.))
            .items_center()
            .bg(tok::bg_page())
            .border_b_1()
            .border_color(tok::border_subtle())
            .when(back, |d| {
                d.child(
                    div()
                        .id("leagues-back")
                        .flex_none()
                        .size(px(28.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::fg_primary().opacity(0.07)))
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Back to leagues").into_owned(),
                        ))
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| s.navigate(Route::Leagues { season: None }, cx))
                        })
                        // the arrow turns round in right-to-left
                        .child(kit::icon("caret-left", 20., tok::fg_secondary())),
                )
            })
            .child(kit::icon("trophy", 22., tok::icon_muted()))
            .child(
                kit::auto_dir(&title)
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::header_primary()),
            );
        super::page()
            .child(header)
            .child(super::body("leagues-body", body))
    }
}

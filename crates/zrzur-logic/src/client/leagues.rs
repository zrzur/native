//! Port of `components/client/leagues.ts`.
//!
//! Zrzur Leagues: the types and routes of proposal 0030 (workspace
//! `docs/proposals/0030-leagues.md`). A season is one game in one region; Zrzur teams earn
//! ranking points from their places in finished public tournaments. Prizes are placeholders:
//! nothing is paid. The answers are kept as JSON (the web does not check them either); only the
//! lists are made lists. Routes (none in `zrzur-core/src/routes.rs` yet): see [`api`].

use serde_json::{Value, json};

use super::wire::{ApiRequest, Method, enc, num, str_of};

/// Whether this Zrzur turns Leagues on (`features.leagues`, needs teams); pass `features`
pub fn leagues_available(features: &Value) -> bool {
    features.get("leagues").and_then(Value::as_bool) == Some(true)
        && features.get("teams").and_then(Value::as_bool) == Some(true)
}

/// `LeagueState` values, in the order the pages list them
pub const LEAGUE_STATES: &[&str] = &["Active", "Upcoming", "Closed"];

/// Below this many team entries a tournament gives half points
pub const LEAGUE_FULL_POINTS_ENTRIES: u32 = 8;

fn as_array(value: Option<&Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

/// A season with `prizes` always a list (`seasonOf`). Fields: `_id`, `name`, `game {id, name,
/// cover?}`, `region`, `starts_at`, `ends_at`, `points {first, second, top4, top8, played}`,
/// `best_results`, `per_server`, `min_entries`, `prizes [{from, to, wings?, note?}]`,
/// `closed_at?`, `final_table?`, `prize_hooks?`, `state`.
pub fn season_of(value: Option<&Value>) -> Value {
    let mut season = match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Default::default(),
    };
    let prizes = as_array(season.get("prizes"));
    season.insert("prizes".into(), Value::Array(prizes));
    Value::Object(season)
}

/// The game in the shape the tournaments' game art reads (`game: {id, name, cover?}`)
pub fn league_game_art(game: &Value) -> Value {
    let id = str_of(game.get("id")).unwrap_or("");
    let name = game.get("name").cloned().unwrap_or(Value::Null);
    let mut game_ref = json!({
        "id": id,
        "name": name,
        "source": if id.starts_with("steam:") { "Steam" } else { "Igdb" },
    });
    if let Some(cover) = game.get("cover").filter(|c| !c.is_null()) {
        game_ref["cover"] = cover.clone();
    }
    json!({ "game": { "name": name }, "game_ref": game_ref })
}

/// The badge a team page shows first: an active season, then the best rank. `badges`: the
/// league marks (`{season, name, game, region, state, rank, points}`).
pub fn lead_badge(badges: &[Value]) -> Option<&Value> {
    let mut sorted: Vec<&Value> = badges.iter().collect();
    sorted.sort_by(|a, b| {
        let not_active = |v: &Value| (str_of(v.get("state")) != Some("Active")) as i32;
        let by_state = not_active(a) - not_active(b);
        if by_state != 0 {
            return by_state.cmp(&0);
        }
        let diff = num(a.get("rank")).unwrap_or(f64::NAN) - num(b.get("rank")).unwrap_or(f64::NAN);
        diff.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    sorted.first().copied()
}

/// `URLSearchParams` encoding (`application/x-www-form-urlencoded`)
fn form_enc(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b' ' => out.push('+'),
            b if b.is_ascii_alphanumeric() || matches!(b, b'*' | b'-' | b'.' | b'_') => {
                out.push(b as char)
            }
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A league table (`GET /leagues/:season`)
#[derive(Clone, Debug, PartialEq)]
pub struct LeagueTable {
    pub season: Value,
    /// `{rank, team {_id, name, tag, logo?, crest?}, points, counted, played, titles, top4}`
    pub rows: Vec<Value>,
    pub total: f64,
}

/// One team in a season (`GET /leagues/:season/teams/:team`)
#[derive(Clone, Debug, PartialEq)]
pub struct LeagueTeamDetail {
    pub season: Value,
    pub row: Option<Value>,
    /// `{_id, season, team, tournament, tournament_name, server, placement, entries, points, at, counted}`
    pub results: Vec<Value>,
}

/// Every route of the feature (`leagueApi`)
pub mod api {
    use super::*;

    /// `GET /leagues?game=&region=&state=` (the filters that are set; answer: [`read_list`])
    pub fn list(game: Option<&str>, region: Option<&str>, state: Option<&str>) -> ApiRequest {
        let parts: Vec<String> = [("game", game), ("region", region), ("state", state)]
            .into_iter()
            .filter_map(|(k, v)| {
                v.filter(|v| !v.is_empty())
                    .map(|v| format!("{k}={}", form_enc(v)))
            })
            .collect();
        let suffix = if parts.is_empty() {
            String::new()
        } else {
            format!("?{}", parts.join("&"))
        };
        ApiRequest::new(Method::Get, format!("/leagues{suffix}"), None)
    }

    /// The seasons; not a list → none
    pub fn read_list(answer: &Value) -> Vec<Value> {
        as_array(Some(answer))
            .iter()
            .map(|s| season_of(Some(s)))
            .collect()
    }

    /// `GET /leagues/:season?limit=&offset=` (the web's defaults: 50, 0)
    pub fn table(season: &str, limit: u32, offset: u32) -> ApiRequest {
        ApiRequest::new(
            Method::Get,
            format!("/leagues/{}?limit={limit}&offset={offset}", enc(season)),
            None,
        )
    }

    pub fn read_table(answer: &Value) -> LeagueTable {
        let total = match answer.get("total") {
            None | Some(Value::Null) => 0.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => {
                let s = s.trim();
                if s.is_empty() {
                    0.0
                } else {
                    s.parse().unwrap_or(f64::NAN)
                }
            }
            Some(Value::Bool(b)) => *b as i32 as f64,
            Some(_) => f64::NAN,
        };
        LeagueTable {
            season: season_of(answer.get("season")),
            rows: as_array(answer.get("rows")),
            total,
        }
    }

    /// `GET /leagues/:season/teams/:team`
    pub fn team(season: &str, team: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Get,
            format!("/leagues/{}/teams/{}", enc(season), enc(team)),
            None,
        )
    }

    pub fn read_team(answer: &Value) -> LeagueTeamDetail {
        LeagueTeamDetail {
            season: season_of(answer.get("season")),
            row: answer.get("row").filter(|r| !r.is_null()).cloned(),
            results: as_array(answer.get("results")),
        }
    }

    /// `GET /teams/:team/leagues`: a team's league marks (an empty list when leagues are off;
    /// answer: [`read_badges`])
    pub fn badges(team: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("/teams/{}/leagues", enc(team)), None)
    }

    pub fn read_badges(answer: &Value) -> Vec<Value> {
        as_array(Some(answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(season: &str, state: &str, rank: i64) -> Value {
        json!({
            "season": season, "name": "Season", "game": { "id": "steam:570", "name": "Dota 2" },
            "region": "Mena", "state": state, "rank": rank, "points": 100,
        })
    }

    #[test]
    fn on_only_with_leagues_and_teams() {
        assert!(!leagues_available(&Value::Null));
        assert!(!leagues_available(&json!({ "leagues": true })));
        assert!(leagues_available(
            &json!({ "leagues": true, "teams": true })
        ));
        assert!(!leagues_available(
            &json!({ "leagues": false, "teams": true })
        ));
    }

    #[test]
    fn active_season_first_then_best_rank() {
        assert!(lead_badge(&[]).is_none());
        let closed_first = badge("old", "Closed", 1);
        let active_third = badge("now", "Active", 3);
        let active_second = badge("now2", "Active", 2);
        assert_eq!(
            lead_badge(&[closed_first.clone(), active_third.clone()]).unwrap()["season"],
            "now"
        );
        assert_eq!(
            lead_badge(&[active_third, closed_first, active_second]).unwrap()["season"],
            "now2"
        );
    }

    #[test]
    fn game_art_source_from_the_id() {
        assert_eq!(
            league_game_art(&json!({ "id": "steam:570", "name": "Dota 2" })),
            json!({ "game": { "name": "Dota 2" }, "game_ref": { "id": "steam:570", "name": "Dota 2", "source": "Steam" } })
        );
        let art =
            league_game_art(&json!({ "id": "igdb:1", "name": "Chess", "cover": "https://c" }));
        assert_eq!(art["game_ref"]["source"], "Igdb");
        assert_eq!(art["game_ref"]["cover"], "https://c");
    }

    #[test]
    fn routes_with_the_filters_set() {
        assert_eq!(
            api::list(Some("steam:570"), None, Some("Active")).path,
            "/leagues?game=steam%3A570&state=Active"
        );
        assert_eq!(api::list(None, None, None).path, "/leagues");
        let list = api::read_list(&json!([{ "_id": "s", "name": "S", "state": "Active" }]));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["prizes"], json!([]));
        assert!(api::read_list(&json!("not a list")).is_empty());
        assert_eq!(
            api::table("s/1", 10, 20).path,
            "/leagues/s%2F1?limit=10&offset=20"
        );
        let table = api::read_table(
            &json!({ "season": { "_id": "s/1", "prizes": null }, "rows": [{ "rank": 1 }], "total": 21 }),
        );
        assert_eq!(table.total, 21.0);
        assert_eq!(table.rows.len(), 1);
        assert_eq!(table.season["prizes"], json!([]));
        assert_eq!(api::read_badges(&json!([badge("s", "Active", 1)])).len(), 1);
        assert_eq!(api::badges("t1").path, "/teams/t1/leagues");
        assert_eq!(api::team("s", "t").path, "/leagues/s/teams/t");
    }
}

//! Port of `components/client/teamTags.ts`.
//!
//! Teams the client has seen (proposal 0008): each team asked for once and kept, the team chats,
//! and the gateway's team events for the pages that show teams. `TeamUpdate` and `TeamDelete`
//! keep them current. The web's reactive store and listeners become [`TeamCache`]: the app owns
//! one per signed-in client, makes the requests it returns and broadcasts the [`TeamEvent`]s
//! [`TeamCache::read_team_event`] and [`TeamCache::team_gone`] return (`onTeamEvent`).
//!
//! The team tag beside names is gone: server tags replaced it (`server_tags.rs`).

use std::collections::HashMap;

use serde_json::Value;

use super::teams::Team;
use super::teams::{TeamRequest, api, team_file_url, team_of};
use super::wire::{ApiRequest, str_of};

/// How long a team asked for is not asked again (ms after the answer)
pub const ASK_AGAIN_AFTER_MS: i64 = 60_000;

/// A gateway event of the feature, for the pages that show teams
#[derive(Clone, Debug, PartialEq)]
pub enum TeamEvent {
    /// `TeamUpdate`: the whole team (`object`) or the changed fields (`partial`)
    Team {
        team: String,
        object: Option<Team>,
        partial: Option<Value>,
    },
    /// `TeamDelete` (or [`TeamCache::team_gone`])
    Delete { team: String },
    /// `TeamMemberUpdate`; `left` when they left or were removed
    Member {
        team: String,
        user: Option<String>,
        role: Option<String>,
        left: bool,
    },
    /// `TeamRequestUpdate`
    Request {
        request: Option<TeamRequest>,
        id: Option<String>,
    },
}

fn id_of(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::String(s) => Some(s.as_str()),
        Value::Object(map) => map.get("_id").and_then(Value::as_str),
        _ => None,
    }
}

/// The web's module state: teams by id, team chats, what was asked
#[derive(Clone, Debug, Default)]
pub struct TeamCache {
    /// team id → the team (`None`: gone or not visible)
    teams: HashMap<String, Option<Team>>,
    /// a team chat's channel id → its team (`None`: the team is gone)
    chats: HashMap<String, Option<String>>,
    /// your own teams were asked for (to know their team chats)
    mine_asked: bool,
    /// team id → asked until (ms; `i64::MAX` while the answer is awaited)
    asking: HashMap<String, i64>,
}

impl TeamCache {
    /// `noteTeam`: keep a team's latest copy (after a page loaded or changed it)
    pub fn note_team(&mut self, team: Team) {
        if team.id.is_empty() {
            return;
        }
        // only members get `chat`
        if let Some(chat) = team.chat().filter(|c| !c.is_empty()) {
            self.chats.insert(chat.to_string(), Some(team.id.clone()));
        }
        self.teams.insert(team.id.clone(), Some(team));
    }

    /// `forgetTeam`: forget a team (disbanded), its chat too
    pub fn forget_team(&mut self, team: &str) {
        self.teams.insert(team.to_string(), None);
        self.asking.remove(team);
        for value in self.chats.values_mut() {
            if value.as_deref() == Some(team) {
                *value = None;
            }
        }
    }

    /// `teamGone`: forget it now; broadcast the returned event to every page, as the gateway's
    /// `TeamDelete` does
    pub fn team_gone(&mut self, team: &str) -> TeamEvent {
        self.forget_team(team);
        TeamEvent::Delete {
            team: team.to_string(),
        }
    }

    /// `teamOfChat`, the reading half: the team whose chat a group is
    pub fn team_of_chat(&self, channel: &str) -> Option<&Team> {
        let id = self.chats.get(channel)?.as_deref()?;
        self.teams.get(id)?.as_ref()
    }

    /// `teamOfChat`, the asking half: your own teams are asked for once per client, so a team
    /// chat is known before its team page is opened. Returns `GET /users/:me/teams` (core:
    /// `teams_of_user`) to make; give the answer to [`TeamCache::mine_answer`].
    pub fn ask_mine_for_chat(
        &mut self,
        channel: &str,
        me: Option<&str>,
        teams_available: bool,
    ) -> Option<ApiRequest> {
        let me = me.filter(|m| !m.is_empty())?;
        if self.chats.contains_key(channel) || self.mine_asked || !teams_available {
            return None;
        }
        self.mine_asked = true;
        Some(api::user_teams(me))
    }

    /// The answer of your own teams (`Err`: ask again next time)
    pub fn mine_answer(&mut self, answer: Result<&Value, ()>) {
        match answer {
            Ok(answer) => {
                for entry in api::read_user_teams(answer) {
                    self.note_team(entry.team);
                }
            }
            Err(()) => self.mine_asked = false,
        }
    }

    /// `groupIconURL`: a team chat shows its team's logo, when the team has one; else the
    /// group's own icon. `media_url`: `features.autumn.url`.
    pub fn group_icon_url(
        &self,
        media_url: Option<&str>,
        channel_id: &str,
        channel_type: &str,
        icon_url: Option<&str>,
    ) -> Option<String> {
        if channel_type != "Group" {
            return icon_url.map(Into::into);
        }
        let team = self.team_of_chat(channel_id);
        team_file_url(media_url, team.and_then(Team::logo), "icons")
            .or_else(|| icon_url.map(Into::into))
    }

    /// `cachedTeam`, the reading half: `None` while not known (loading), `Some(None)` when it
    /// cannot be seen
    pub fn cached_team(&self, team: &str) -> Option<Option<&Team>> {
        self.teams.get(team).map(Option::as_ref)
    }

    /// `cachedTeam`, the asking half: `GET /teams/:id` once (then not again for a minute after
    /// the answer). Give the answer to [`TeamCache::team_answer`].
    pub fn ask_team(&mut self, team: &str, signed_in: bool, now_ms: i64) -> Option<ApiRequest> {
        if self.teams.contains_key(team) || !signed_in {
            return None;
        }
        if self.asking.get(team).is_some_and(|until| *until > now_ms) {
            return None;
        }
        self.asking.insert(team.to_string(), i64::MAX);
        Some(api::get(team))
    }

    /// The answer of `GET /teams/:id` (`Err`: it cannot be seen)
    pub fn team_answer(&mut self, team: &str, answer: Result<&Value, ()>, now_ms: i64) {
        match answer {
            Ok(answer) => self.note_team(team_of(answer)),
            Err(()) => {
                self.teams.insert(team.to_string(), None);
            }
        }
        if self.asking.contains_key(team) {
            self.asking
                .insert(team.to_string(), now_ms + ASK_AGAIN_AFTER_MS);
        }
    }

    /// `readTeamEvent`: one gateway event as a team event, keeping the cache current
    pub fn read_team_event(&mut self, event: &Value) -> Option<TeamEvent> {
        let data = event.get("data").filter(|d| d.is_object());
        match str_of(event.get("type"))? {
            "TeamUpdate" => {
                let whole = [event.get("team"), data, Some(event)]
                    .into_iter()
                    .flatten()
                    .find(|v| {
                        v.is_object()
                            && v.get("_id").is_some()
                            && v.get("tag").is_some()
                            && v.get("captain").is_some()
                    });
                let id = id_of(whole)
                    .or_else(|| id_of(event.get("id")))
                    .or_else(|| id_of(event.get("team")))?
                    .to_string();
                if let Some(whole) = whole {
                    let team = team_of(whole);
                    self.note_team(team.clone());
                    return Some(TeamEvent::Team {
                        team: id,
                        object: Some(team),
                        partial: None,
                    });
                }
                let known = self.teams.get(&id).and_then(Option::as_ref);
                if let (Some(known), Some(Value::Object(data))) = (known, data) {
                    let mut next = match known.to_value() {
                        Value::Object(map) => map,
                        _ => Default::default(),
                    };
                    for (key, value) in data {
                        next.insert(key.clone(), value.clone());
                    }
                    if let Some(Value::Array(clear)) = event.get("clear") {
                        for field in clear.iter().filter_map(Value::as_str) {
                            match field {
                                "Logo" => {
                                    next.remove("logo");
                                }
                                "Banner" => {
                                    next.remove("banner");
                                }
                                "TagColour" => {
                                    next.remove("tag_colour");
                                }
                                "Description" => {
                                    next.insert("description".into(), Value::String(String::new()));
                                }
                                _ => {}
                            }
                        }
                    }
                    self.note_team(team_of(&Value::Object(next)));
                }
                Some(TeamEvent::Team {
                    team: id,
                    object: None,
                    partial: data.cloned(),
                })
            }
            "TeamDelete" => {
                let id = id_of(event.get("id"))
                    .or_else(|| id_of(event.get("team")))?
                    .to_string();
                self.forget_team(&id);
                Some(TeamEvent::Delete { team: id })
            }
            "TeamMemberUpdate" => {
                let raw_id = event.get("id").filter(|v| v.is_object());
                let team = id_of(event.get("team"))
                    .or_else(|| raw_id.and_then(|i| str_of(i.get("team"))))?;
                let user =
                    id_of(event.get("user")).or_else(|| raw_id.and_then(|i| str_of(i.get("user"))));
                let member = event.get("member").filter(|m| super::wire::truthy(m));
                let data_role = data
                    .and_then(|d| d.get("role"))
                    .filter(|r| super::wire::truthy(r));
                let event_role = event.get("role").filter(|r| super::wire::truthy(r));
                // no `member`: they left or were removed
                let left = member.is_none() && data_role.is_none() && event_role.is_none();
                let role = member
                    .and_then(|m| str_of(m.get("role")))
                    .or_else(|| {
                        let role = data.and_then(|d| d.get("role")).filter(|r| !r.is_null());
                        str_of(role.or(event.get("role")))
                    })
                    .map(Into::into);
                Some(TeamEvent::Member {
                    team: team.into(),
                    user: user.map(Into::into),
                    role,
                    left,
                })
            }
            "TeamRequestUpdate" => {
                let raw = [event.get("request"), data, Some(event)]
                    .into_iter()
                    .flatten()
                    .find(|v| {
                        v.is_object()
                            && v.get("kind").is_some()
                            && v.get("status").is_some()
                            && v.get("_id").is_some()
                    });
                let request = raw.map(|r| {
                    api::read_requests(&Value::Array(vec![r.clone()]))
                        .pop()
                        .unwrap_or_default()
                });
                let id = raw
                    .and_then(|r| str_of(r.get("_id")))
                    .or_else(|| id_of(event.get("id")))
                    .map(Into::into);
                Some(TeamEvent::Request { request, id })
            }
            _ => None,
        }
    }

    /// `resetTeamTags`: start from nothing
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn team_chat_shows_its_teams_logo_asking_once() {
        let mut cache = TeamCache::default();
        let media = Some("https://media.test");
        assert_eq!(cache.group_icon_url(media, "C1", "Group", None), None);
        let ask = cache.ask_mine_for_chat("C1", Some("ME"), true).unwrap();
        assert_eq!(ask.path, "/users/ME/teams");
        cache.mine_answer(Ok(&json!({
            "teams": [{ "_id": "T1", "name": "Falcons", "tag": "FAL", "captain": "ME", "chat": "C1", "logo": "L1" }],
            "memberships": [],
        })));
        assert_eq!(
            cache.group_icon_url(media, "C1", "Group", None).as_deref(),
            Some("https://media.test/icons/L1")
        );
        // another group is not a team chat: its own icon, no new request
        assert_eq!(
            cache
                .group_icon_url(media, "G2", "Group", Some("own.png"))
                .as_deref(),
            Some("own.png")
        );
        assert!(cache.ask_mine_for_chat("G2", Some("ME"), true).is_none());
    }

    #[test]
    fn keeps_a_groups_own_icon_while_its_team_has_no_logo() {
        let mut cache = TeamCache::default();
        cache.note_team(team_of(
            &json!({ "_id": "T2", "name": "Owls", "tag": "OWL", "captain": "ME", "chat": "C2" }),
        ));
        assert_eq!(
            cache
                .group_icon_url(None, "C2", "Group", Some("g.png"))
                .as_deref(),
            Some("g.png")
        );
        assert_eq!(cache.group_icon_url(None, "C2", "Group", None), None);
    }

    #[test]
    fn team_gone_forgets_everywhere_and_tells_every_page() {
        let mut cache = TeamCache::default();
        cache.note_team(team_of(
            &json!({ "_id": "T3", "name": "Hawks", "tag": "HWK", "captain": "ME", "chat": "C3" }),
        ));
        assert_eq!(cache.team_of_chat("C3").map(|t| t.id.as_str()), Some("T3"));
        assert_eq!(
            cache.team_gone("T3"),
            TeamEvent::Delete { team: "T3".into() }
        );
        assert_eq!(cache.cached_team("T3"), Some(None));
        assert!(cache.team_of_chat("C3").is_none());
    }

    #[test]
    fn asks_a_team_once() {
        let mut cache = TeamCache::default();
        assert_eq!(cache.cached_team("T"), None);
        assert!(cache.ask_team("T", true, 0).is_some());
        assert!(cache.ask_team("T", true, 1).is_none());
        cache.team_answer("T", Err(()), 10);
        assert_eq!(cache.cached_team("T"), Some(None));
        assert!(cache.ask_team("T", true, 20).is_none());
    }

    #[test]
    fn reads_gateway_events() {
        let mut cache = TeamCache::default();
        let event = cache.read_team_event(&json!({
            "type": "TeamUpdate", "id": "T1",
            "data": { "_id": "T1", "tag": "FAL", "captain": "U", "name": "Falcons", "logo": "L" },
        }));
        assert!(
            matches!(event, Some(TeamEvent::Team { ref team, object: Some(_), .. }) if team == "T1")
        );
        cache.read_team_event(&json!({
            "type": "TeamUpdate", "id": "T1", "data": { "name": "Hawks" }, "clear": ["Logo", "Description"],
        }));
        let team = cache.cached_team("T1").flatten().unwrap();
        assert_eq!(team.name, "Hawks");
        assert!(team.logo().is_none());
        assert_eq!(team.description(), Some(""));
        assert_eq!(
            cache.read_team_event(
                &json!({ "type": "TeamMemberUpdate", "id": { "team": "T1", "user": "U2" } })
            ),
            Some(TeamEvent::Member {
                team: "T1".into(),
                user: Some("U2".into()),
                role: None,
                left: true
            })
        );
        assert_eq!(
            cache.read_team_event(&json!({ "type": "TeamMemberUpdate", "team": "T1", "user": "U2", "member": { "role": "CoCaptain" } })),
            Some(TeamEvent::Member { team: "T1".into(), user: Some("U2".into()), role: Some("CoCaptain".into()), left: false })
        );
        let event = cache.read_team_event(&json!({
            "type": "TeamRequestUpdate", "request": { "_id": "R", "kind": "Invite", "status": "Accepted", "team": "T1" },
        }));
        assert!(
            matches!(event, Some(TeamEvent::Request { id: Some(ref id), request: Some(_) }) if id == "R")
        );
        assert_eq!(
            cache.read_team_event(&json!({ "type": "TeamDelete", "id": "T1" })),
            Some(TeamEvent::Delete { team: "T1".into() })
        );
        assert_eq!(cache.cached_team("T1"), Some(None));
        assert_eq!(cache.read_team_event(&json!({ "type": "Message" })), None);
    }
}

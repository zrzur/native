//! Port of `components/client/serverTags.ts`.
//!
//! Server tags (proposal 0025, like Discord's Server Tags): a short label of up to 4 characters,
//! one badge and one colour, that a server turns on with Wings and any member wears after their
//! name.
//!
//! The web reads `server_tag` from every user the SDK takes in (`users.getOrCreate`,
//! `users.hydrateIfNotHas`) and from gateway events (`installServerTagCapture`). Here that is
//! [`WornServerTags`]: the app calls [`WornServerTags::note_user`] for every user object it
//! ingests and [`WornServerTags::read_event`] for every gateway event.
//!
//! Routes (none in `zrzur-core/src/routes.rs` yet): see [`api`].

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::teams::{TEAM_BADGES, is_js_space};
use super::wire::{ApiRequest, Method, enc, file_url, num, str_of, strings};

/// The copy of a tag a person wears (`User.server_tag`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WornServerTag {
    pub server: String,
    pub tag: String,
    pub badge: String,
    pub colour: String,
}

/// A server's own tag (`Server.tag`)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerTag {
    pub tag: String,
    pub badge: String,
    /// `#rrggbb`
    pub colour: String,
    /// String or number as sent; `Null` when missing
    pub changed_at: Value,
}

/// One tag you can wear (`GET /users/@me/server_tags`), read leniently
#[derive(Clone, Debug, PartialEq)]
pub struct WearableServerTag {
    pub worn: WornServerTag,
    pub server_name: String,
    /// File object or id, as sent
    pub server_icon: Option<Value>,
}

// ---------------------------------------------------------------- badges

/// The base badges: the same ids as the team badges (`v0::TEAM_BADGES`)
pub const SERVER_TAG_BASE_BADGES: &[&str] = TEAM_BADGES;

/// The perk ids (`features.billing.perks`): only the tag itself
pub const PERK_SERVER_TAG: &str = "server_tag";

/// A group of badges for the picker
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadgeGroup {
    pub id: &'static str,
    pub badges: &'static [&'static str],
}

/// The badges beyond the base ones, in groups for the picker (`v0::SERVER_TAG_MORE_BADGES`).
/// Every badge is free once the tag is on.
pub const SERVER_TAG_GROUPS: &[BadgeGroup] = &[
    BadgeGroup {
        id: "animals",
        badges: &[
            "cat",
            "dog",
            "rabbit",
            "hamster",
            "fox",
            "panda",
            "owl",
            "parrot",
            "duck",
            "penguin",
            "frog",
            "turtle",
            "fish",
            "whale",
            "shark",
            "octopus",
            "beetle",
            "spider",
            "butterfly",
            "snail",
            "bee",
            "ant",
        ],
    },
    BadgeGroup {
        id: "food",
        badges: &[
            "rose",
            "tulip",
            "cactus",
            "mushroom",
            "clover",
            "tree",
            "apple",
            "cherry",
            "watermelon",
            "pizza",
            "burger",
            "donut",
            "cake",
            "icecream",
            "coffee",
        ],
    },
    BadgeGroup {
        id: "things",
        badges: &[
            "medal",
            "laurel",
            "ring",
            "coin",
            "key",
            "sparkles",
            "dice",
            "note",
            "headphones",
            "guitar",
            "book",
            "camera",
            "palette",
            "balloon",
            "bulb",
            "hourglass",
            "bell",
            "feather",
        ],
    },
    BadgeGroup {
        id: "sky",
        badges: &["planet", "comet", "rainbow", "cloud", "umbrella"],
    },
];

/// Every badge, base first, then the groups in order
pub fn server_tag_badges_all() -> Vec<&'static str> {
    SERVER_TAG_BASE_BADGES
        .iter()
        .copied()
        .chain(
            SERVER_TAG_GROUPS
                .iter()
                .flat_map(|g| g.badges.iter().copied()),
        )
        .collect()
}

/// A badge the client can draw, else the shield (as the server falls back)
pub fn server_tag_badge_of(value: Option<&str>) -> &'static str {
    let value = value.unwrap_or("");
    server_tag_badges_all()
        .into_iter()
        .find(|b| *b == value)
        .unwrap_or("shield")
}

/// The badges allowed by these active perks (`server_tag_badges`): all of them
pub fn server_tag_badges(_active: &[String]) -> Vec<&'static str> {
    server_tag_badges_all()
}

// ------------------------------------------------------------------ perks

/// One perk and its price (`features.billing.perks`)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerkPrice {
    pub id: String,
    pub wings: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badges: Option<Vec<String>>,
}

/// The prices when the server sends none: the tag is free for now (Maher, 2026-12-12)
pub fn default_perks() -> Vec<PerkPrice> {
    vec![PerkPrice {
        id: PERK_SERVER_TAG.into(),
        wings: 0.0,
        badges: None,
    }]
}

/// The perks this app knows; the old badge packs are left out
const KNOWN_PERKS: &[&str] = &[PERK_SERVER_TAG];

/// The server's Wings
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerkWings {
    pub count: f64,
    pub used: f64,
    pub free: f64,
}

/// A server's perks as `GET /servers/:id/perks` adds them
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerPerkState {
    /// The perks turned on, in order
    pub chosen: Vec<String>,
    /// The ones the Wings pay for now
    pub active: Vec<String>,
    pub catalog: Vec<PerkPrice>,
    pub wings: PerkWings,
}

fn num_or(value: Option<&Value>, fallback: f64) -> f64 {
    num(value).unwrap_or(fallback)
}

/// The perk part of `GET /servers/:id/perks`, whatever is missing
pub fn read_perk_state(answer: &Value) -> ServerPerkState {
    let catalog: Vec<PerkPrice> = match answer.get("catalog") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                let id = str_of(item.get("id"))?;
                KNOWN_PERKS.contains(&id).then(|| PerkPrice {
                    id: id.into(),
                    wings: num_or(item.get("wings"), 0.0),
                    badges: Some(strings(item.get("badges"))),
                })
            })
            .collect(),
        _ => default_perks(),
    };
    let wings = answer.get("wings").filter(|w| w.is_object());
    let supercharge = answer.get("supercharge").filter(|s| s.is_object());
    let count = num_or(
        wings.and_then(|w| w.get("count")),
        num_or(supercharge.and_then(|s| s.get("count")), 0.0),
    );
    let used = num_or(wings.and_then(|w| w.get("used")), 0.0);
    let known = |ids: Vec<String>| -> Vec<String> {
        ids.into_iter()
            .filter(|id| KNOWN_PERKS.contains(&id.as_str()))
            .collect()
    };
    ServerPerkState {
        chosen: known(strings(answer.get("chosen"))),
        active: known(strings(answer.get("active"))),
        catalog: if catalog.is_empty() {
            default_perks()
        } else {
            catalog
        },
        wings: PerkWings {
            count,
            used,
            free: num_or(wings.and_then(|w| w.get("free")), (count - used).max(0.0)),
        },
    }
}

/// The Wings a perk costs
pub fn perk_wings(catalog: &[PerkPrice], id: &str) -> f64 {
    catalog
        .iter()
        .find(|perk| perk.id == id)
        .map(|perk| perk.wings)
        .or_else(|| {
            default_perks()
                .into_iter()
                .find(|perk| perk.id == id)
                .map(|p| p.wings)
        })
        .unwrap_or(0.0)
}

/// Move a perk one place up (-1) or down (+1) in the chosen order (unchanged when it can't)
pub fn move_perk(order: &[String], id: &str, by: i32) -> Vec<String> {
    let Some(at) = order.iter().position(|x| x == id) else {
        return order.to_vec();
    };
    let to = at as i64 + by as i64;
    if to < 0 || to >= order.len() as i64 {
        return order.to_vec();
    }
    let mut next = order.to_vec();
    next.swap(at, to as usize);
    next
}

// -------------------------------------------------------------- tag text

/// The longest tag
pub const SERVER_TAG_MAX: usize = 4;

/// The symbols a tag may use beside letters and digits
pub const SYMBOLS: &str = "!?&+-_.#@$*^~=:";

fn is_tag_char(c: char) -> bool {
    c.is_ascii_uppercase()
        || c.is_ascii_digit()
        || ('\u{0621}'..='\u{064A}').contains(&c)
        || ('\u{0660}'..='\u{0669}').contains(&c)
        || SYMBOLS.contains(c)
}

/// As the server keeps it: trimmed, no spaces, capitals
pub fn normalise_server_tag(value: &str) -> String {
    value
        .chars()
        .filter(|c| !is_js_space(*c))
        .collect::<String>()
        .to_uppercase()
}

/// What is wrong with a tag text
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerTagProblem {
    Length,
    Characters,
}

/// What is wrong with a tag text, or nothing
pub fn server_tag_problem(value: &str) -> Option<ServerTagProblem> {
    let chars: Vec<char> = normalise_server_tag(value).chars().collect();
    if chars.is_empty() || chars.len() > SERVER_TAG_MAX {
        return Some(ServerTagProblem::Length);
    }
    if !chars.iter().all(|c| is_tag_char(*c)) {
        return Some(ServerTagProblem::Characters);
    }
    None
}

/// `#rrggbb`, or nothing
pub fn is_tag_colour(value: Option<&str>) -> bool {
    super::teams::is_hex_colour(value)
}

/// The colours offered after the badge's own one; any `#rrggbb` works
pub const SERVER_TAG_COLOURS: &[&str] = &[
    "#ff6fae", "#ff9a3c", "#ffc531", "#57c28b", "#6aa7c4", "#8a6cff", "#b07cff", "#d68fc9",
    "#ef7a6e", "#c49a6c", "#a8ad7e", "#b89aa8", "#a9a9b3",
];

// ----------------------------------------------------------------- errors

fn type_of(error: &Value) -> Option<&str> {
    str_of(error.get("type"))
}

/// `ServerTagCooldown { retry_after_secs }`: seconds until it may change
pub fn tag_cooldown(error: &Value) -> Option<f64> {
    (type_of(error) == Some("ServerTagCooldown"))
        .then(|| num_or(error.get("retry_after_secs"), 0.0))
}

/// `PerkRequired { perk }`: the perk that must be on first
pub fn perk_required(error: &Value) -> Option<String> {
    (type_of(error) == Some("PerkRequired")).then(|| {
        str_of(error.get("perk"))
            .unwrap_or(PERK_SERVER_TAG)
            .to_string()
    })
}

/// `NotEnoughWings { needed, free }`
pub fn not_enough_wings(error: &Value) -> Option<(f64, f64)> {
    (type_of(error) == Some("NotEnoughWings")).then(|| {
        (
            num_or(error.get("needed"), 0.0),
            num_or(error.get("free"), 0.0),
        )
    })
}

/// `ServerTagInvalid { field, reason }`
pub fn tag_invalid(error: &Value) -> Option<(Option<String>, Option<String>)> {
    (type_of(error) == Some("ServerTagInvalid")).then(|| {
        (
            str_of(error.get("field")).map(Into::into),
            str_of(error.get("reason")).map(Into::into),
        )
    })
}

/// Minutes, rounded up, of a cooldown in seconds
pub fn cooldown_minutes(seconds: f64) -> f64 {
    (seconds / 60.0).ceil().max(1.0)
}

// ------------------------------------------------------------------- api

/// A server file's address (icon: `"icons"`, banner: `"banners"`)
pub fn server_file_url(media_url: Option<&str>, file: Option<&Value>, tag: &str) -> Option<String> {
    file_url(media_url, file, tag)
}

/// A server's tag as stored (`server.tag`), or none
pub fn server_tag_of_server(value: &Value) -> Option<ServerTag> {
    let tag = value.get("tag").filter(|t| t.is_object())?;
    let text = str_of(tag.get("tag"))?;
    Some(ServerTag {
        tag: text.into(),
        badge: str_of(tag.get("badge")).unwrap_or("shield").into(),
        colour: str_of(tag.get("colour")).unwrap_or("").into(),
        changed_at: tag.get("changed_at").cloned().unwrap_or(Value::Null),
    })
}

/// The routes of the feature (proposal 0025, `serverTagApi`)
pub mod api {
    use super::*;

    fn server(id: &str) -> String {
        format!("/servers/{}", enc(id))
    }

    /// `GET /servers/:id`: the server as stored, with its tag and chosen perks
    pub fn server_get(id: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, server(id), None)
    }

    /// `PATCH /servers/:id` `{ tag: { tag, badge, colour } }` (ManageServer, `server_tag` active)
    pub fn set_tag(id: &str, tag: &str, badge: &str, colour: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Patch,
            server(id),
            Some(json!({ "tag": { "tag": tag, "badge": badge, "colour": colour } })),
        )
    }

    /// `PATCH /servers/:id` `{ remove: ["Tag"] }`
    pub fn remove_tag(id: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Patch,
            server(id),
            Some(json!({ "remove": ["Tag"] })),
        )
    }

    /// `GET /servers/:id/perks` (answer: [`read_perk_state`])
    pub fn perks(id: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("{}/perks", server(id)), None)
    }

    /// `PUT /servers/:id/perks/:perk`
    pub fn perk_on(id: &str, perk: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Put,
            format!("{}/perks/{}", server(id), enc(perk)),
            None,
        )
    }

    /// `DELETE /servers/:id/perks/:perk`
    pub fn perk_off(id: &str, perk: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Delete,
            format!("{}/perks/{}", server(id), enc(perk)),
            None,
        )
    }

    /// `PUT /servers/:id/perks` `{ order }`
    pub fn reorder(id: &str, order: &[String]) -> ApiRequest {
        ApiRequest::new(
            Method::Put,
            format!("{}/perks", server(id)),
            Some(json!({ "order": order })),
        )
    }

    /// `GET /servers/:id/profile`: the public card of a server (`ServerProfile`: `_id`, `name`,
    /// `icon`, `banner`, `description`, `member_count`, `online_count`, `link`, `tags`, `access`,
    /// `tag` (read with [`server_tag_of_server`]), `member`)
    pub fn profile(id: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("{}/profile", server(id)), None)
    }

    /// `GET /users/@me/server_tags` (answer: [`read_wearable`])
    pub fn wearable() -> ApiRequest {
        ApiRequest::new(Method::Get, "/users/@me/server_tags", None)
    }

    /// The tags you can wear; not a list → none
    pub fn read_wearable(answer: &Value) -> Vec<WearableServerTag> {
        let Value::Array(items) = answer else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| {
                Some(WearableServerTag {
                    worn: worn_of(item)?,
                    server_name: str_of(item.get("server_name")).unwrap_or("").into(),
                    server_icon: item.get("server_icon").filter(|v| !v.is_null()).cloned(),
                })
            })
            .collect()
    }

    /// `PATCH /users/@me` `{ server_tag }`, or (`None`) `{ remove: ["ServerTag"] }`
    pub fn wear(server_id: Option<&str>) -> ApiRequest {
        let body = match server_id.filter(|s| !s.is_empty()) {
            Some(id) => json!({ "server_tag": id }),
            None => json!({ "remove": ["ServerTag"] }),
        };
        ApiRequest::new(Method::Patch, "/users/@me", Some(body))
    }
}

// --------------------------------------------------------- worn by people

/// A worn tag from the wire, or none
pub fn worn_of(value: &Value) -> Option<WornServerTag> {
    let server = str_of(value.get("server"))?;
    let tag = str_of(value.get("tag"))?;
    Some(WornServerTag {
        server: server.into(),
        tag: tag.into(),
        badge: str_of(value.get("badge")).unwrap_or("shield").into(),
        colour: str_of(value.get("colour")).unwrap_or("").into(),
    })
}

fn id_of(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::String(s) => Some(s.as_str()),
        Value::Object(map) => map.get("_id").and_then(Value::as_str),
        _ => None,
    }
}

/// user id → the tag they wear (`None` inside: none; missing: not known yet)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WornServerTags {
    worn: HashMap<String, Option<WornServerTag>>,
}

impl WornServerTags {
    /// `noteServerTagUser`: take note of the tag a user wears, from any copy of the user
    pub fn note_user(&mut self, id: &str, data: &Value) {
        if id.is_empty() || !data.is_object() {
            return;
        }
        if let Some(tag) = data.get("server_tag") {
            self.worn.insert(id.into(), worn_of(tag));
            return;
        }
        // a whole copy of the user without the field wears none, unless a newer word (an
        // update) already said otherwise
        if str_of(data.get("username")).is_some() && !self.worn.contains_key(id) {
            self.worn.insert(id.into(), None);
        }
    }

    /// `serverTagOf`: `Some(None)` wears none, `None` not known yet
    pub fn server_tag_of(&self, user: &str) -> Option<Option<&WornServerTag>> {
        self.worn.get(user).map(Option::as_ref)
    }

    /// The tag beside a user's name, if any
    pub fn worn_by(&self, user: &str) -> Option<&WornServerTag> {
        self.server_tag_of(user).flatten()
    }

    /// `setServerTagOf`: say which tag a user wears now (after you chose it in settings)
    pub fn set_server_tag_of(&mut self, user: &str, tag: Option<WornServerTag>) {
        self.worn.insert(user.into(), tag);
    }

    /// `forgetServerTag`: take the tag off everyone wearing this server's
    pub fn forget_server_tag(&mut self, server: &str) {
        for value in self.worn.values_mut() {
            if value.as_ref().is_some_and(|tag| tag.server == server) {
                *value = None;
            }
        }
    }

    /// `readServerTagEvent`: one gateway event (`Ready`, `UserUpdate`, `ServerDelete`)
    pub fn read_event(&mut self, event: &Value) {
        let data = event.get("data").filter(|d| d.is_object());
        match str_of(event.get("type")) {
            Some("Ready") => {
                if let Some(Value::Array(users)) = event.get("users") {
                    for user in users {
                        if let Some(id) = str_of(user.get("_id")) {
                            self.note_user(id, user);
                        }
                    }
                }
            }
            Some("UserUpdate") => {
                let Some(id) = id_of(event.get("id")) else {
                    return;
                };
                if let Some(data) = data.filter(|d| d.get("server_tag").is_some()) {
                    self.note_user(id, data);
                }
                if let Some(Value::Array(clear)) = event.get("clear") {
                    if clear.iter().any(|c| c.as_str() == Some("ServerTag")) {
                        self.worn.insert(id.into(), None);
                    }
                }
            }
            Some("ServerDelete") => {
                if let Some(id) = id_of(event.get("id")) {
                    self.forget_server_tag(id);
                }
            }
            _ => {}
        }
    }

    /// `resetServerTags`: start from nothing
    pub fn reset(&mut self) {
        self.worn.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges() {
        assert_eq!(SERVER_TAG_BASE_BADGES, TEAM_BADGES);
        let all = server_tag_badges_all();
        assert_eq!(all.len(), 84);
        assert_eq!(
            all.iter().collect::<std::collections::HashSet<_>>().len(),
            84
        );
        assert_eq!(
            SERVER_TAG_GROUPS.iter().map(|g| g.id).collect::<Vec<_>>(),
            vec!["animals", "food", "things", "sky"]
        );
        let grouped: Vec<&str> = SERVER_TAG_GROUPS
            .iter()
            .flat_map(|g| g.badges.iter().copied())
            .collect();
        assert_eq!(grouped.len(), 60);
        assert!(grouped.iter().all(|b| !TEAM_BADGES.contains(b)));
        assert_eq!(server_tag_badges(&[]), all);
        assert!(server_tag_badges(&["server_tag".into()]).contains(&"fox"));
        assert_eq!(server_tag_badge_of(Some("parrot")), "parrot");
        assert_eq!(server_tag_badge_of(Some("unicorn")), "shield");
        assert_eq!(server_tag_badge_of(None), "shield");
    }

    #[test]
    fn tag_text() {
        assert_eq!(normalise_server_tag(" z rz "), "ZRZ");
        assert_eq!(server_tag_problem("a"), None);
        assert_eq!(server_tag_problem("zrzr"), None);
        assert_eq!(server_tag_problem(""), Some(ServerTagProblem::Length));
        assert_eq!(server_tag_problem("ZRZUR"), Some(ServerTagProblem::Length));
        assert_eq!(server_tag_problem("زرزر"), None);
        assert_eq!(server_tag_problem("٢٠٢٦"), None);
        assert_eq!(server_tag_problem("A&B!"), None);
        assert_eq!(server_tag_problem("#1:~"), None);
        assert_eq!(
            server_tag_problem("A😀"),
            Some(ServerTagProblem::Characters)
        );
        assert_eq!(
            server_tag_problem("A/B"),
            Some(ServerTagProblem::Characters)
        );
    }

    #[test]
    fn perks() {
        let state = read_perk_state(&json!({
            "level": 1,
            "chosen": ["server_tag"],
            "active": ["server_tag"],
            "catalog": [{ "id": "server_tag", "wings": 1, "badges": TEAM_BADGES }],
            "wings": { "count": 4, "used": 1, "free": 3 },
        }));
        assert_eq!(state.chosen, vec!["server_tag"]);
        assert_eq!(state.active, vec!["server_tag"]);
        assert_eq!(
            state.wings,
            PerkWings {
                count: 4.0,
                used: 1.0,
                free: 3.0
            }
        );
        assert_eq!(perk_wings(&state.catalog, "server_tag"), 1.0);

        let state = read_perk_state(&json!({
            "chosen": ["server_tag", "badges_pets"],
            "active": ["server_tag", "badges_pets"],
            "catalog": [{ "id": "server_tag", "wings": 1 }, { "id": "badges_pets", "wings": 3, "badges": ["cat"] }],
        }));
        assert_eq!(state.chosen, vec!["server_tag"]);
        assert_eq!(state.active, vec!["server_tag"]);
        assert_eq!(
            state
                .catalog
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            vec!["server_tag"]
        );

        let state = read_perk_state(&json!({ "level": 0 }));
        assert!(state.chosen.is_empty());
        assert_eq!(state.catalog, default_perks());
        assert_eq!(
            serde_json::to_value(default_perks()).unwrap(),
            json!([{ "id": "server_tag", "wings": 0.0 }])
        );
        assert_eq!(perk_wings(&state.catalog, "server_tag"), 0.0);

        let order: Vec<String> = ["server_tag", "badges_pets", "badges_flex"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            move_perk(&order, "badges_flex", -1),
            vec!["server_tag", "badges_flex", "badges_pets"]
        );
        assert_eq!(move_perk(&order, "server_tag", -1), order);
        assert_eq!(move_perk(&order, "badges_flex", 1), order);
    }

    #[test]
    fn errors() {
        assert_eq!(
            tag_cooldown(&json!({ "type": "ServerTagCooldown", "retry_after_secs": 61 })),
            Some(61.0)
        );
        assert_eq!(cooldown_minutes(61.0), 2.0);
        assert_eq!(cooldown_minutes(5.0), 1.0);
        assert_eq!(
            perk_required(&json!({ "type": "PerkRequired", "perk": "server_tag" })).as_deref(),
            Some("server_tag")
        );
        assert_eq!(
            not_enough_wings(&json!({ "type": "NotEnoughWings", "needed": 3, "free": 1 })),
            Some((3.0, 1.0))
        );
        assert_eq!(
            tag_invalid(
                &json!({ "type": "ServerTagInvalid", "field": "tag", "reason": "reserved" })
            ),
            Some((Some("tag".into()), Some("reserved".into())))
        );
        assert_eq!(tag_cooldown(&json!({ "type": "NotFound" })), None);
    }

    #[test]
    fn routes() {
        let calls = vec![
            api::set_tag("S1", "ZRZ", "bee", "#e0195f"),
            api::remove_tag("S1"),
            api::perk_on("S1", "server_tag"),
            api::perk_off("S1", "server_tag"),
            api::reorder("S1", &["server_tag".into()]),
            api::profile("S1"),
            api::wearable(),
            api::wear(Some("S1")),
            api::wear(None),
        ];
        let expected = vec![
            (
                Method::Patch,
                "/servers/S1",
                Some(json!({ "tag": { "tag": "ZRZ", "badge": "bee", "colour": "#e0195f" } })),
            ),
            (
                Method::Patch,
                "/servers/S1",
                Some(json!({ "remove": ["Tag"] })),
            ),
            (Method::Put, "/servers/S1/perks/server_tag", None),
            (Method::Delete, "/servers/S1/perks/server_tag", None),
            (
                Method::Put,
                "/servers/S1/perks",
                Some(json!({ "order": ["server_tag"] })),
            ),
            (Method::Get, "/servers/S1/profile", None),
            (Method::Get, "/users/@me/server_tags", None),
            (
                Method::Patch,
                "/users/@me",
                Some(json!({ "server_tag": "S1" })),
            ),
            (
                Method::Patch,
                "/users/@me",
                Some(json!({ "remove": ["ServerTag"] })),
            ),
        ];
        for (call, (method, path, body)) in calls.into_iter().zip(expected) {
            assert_eq!(call, ApiRequest::new(method, path, body));
        }
        assert_eq!(
            server_tag_of_server(
                &json!({ "_id": "S1", "tag": { "tag": "ZRZ", "badge": "cat", "colour": "#112233", "changed_at": 5 } })
            ),
            Some(ServerTag {
                tag: "ZRZ".into(),
                badge: "cat".into(),
                colour: "#112233".into(),
                changed_at: json!(5)
            })
        );
        assert_eq!(server_tag_of_server(&json!({ "_id": "S1" })), None);
        assert_eq!(api::read_wearable(&json!({ "x": 1 })), vec![]);
    }

    fn look() -> Value {
        json!({ "server": "S1", "tag": "ZRZ", "badge": "bee", "colour": "#e0195f" })
    }

    #[test]
    fn worn_from_users_and_updates() {
        let mut worn = WornServerTags::default();
        let look_tag = worn_of(&look());
        worn.note_user("U1", &json!({ "_id": "U1", "username": "maher" }));
        assert_eq!(worn.server_tag_of("U1"), Some(None));
        worn.read_event(
            &json!({ "type": "UserUpdate", "id": "U1", "data": { "server_tag": look() } }),
        );
        assert_eq!(worn.worn_by("U1"), look_tag.as_ref());
        // a later whole copy without the field does not undo the update
        worn.note_user("U1", &json!({ "_id": "U1", "username": "maher" }));
        assert_eq!(worn.worn_by("U1"), look_tag.as_ref());
        worn.read_event(
            &json!({ "type": "UserUpdate", "id": "U1", "data": {}, "clear": ["ServerTag"] }),
        );
        assert_eq!(worn.server_tag_of("U1"), Some(None));
    }

    #[test]
    fn worn_from_ready_and_lost_on_server_delete() {
        let mut worn = WornServerTags::default();
        worn.read_event(&json!({ "type": "Ready", "users": [{ "_id": "U2", "username": "sara", "server_tag": look() }] }));
        assert_eq!(worn.worn_by("U2").map(|t| t.tag.as_str()), Some("ZRZ"));
        worn.read_event(&json!({ "type": "ServerDelete", "id": "S1" }));
        assert_eq!(worn.server_tag_of("U2"), Some(None));
    }

    #[test]
    fn captured_from_every_user() {
        let mut worn = WornServerTags::default();
        worn.note_user("U3", &json!({ "_id": "U3", "server_tag": look() }));
        worn.note_user("U4", &json!({ "_id": "U4", "server_tag": null }));
        assert_eq!(worn.worn_by("U3").map(|t| t.server.as_str()), Some("S1"));
        assert_eq!(worn.server_tag_of("U4"), Some(None));
        assert_eq!(worn.server_tag_of("U5"), None);
        worn.reset();
        assert_eq!(worn.server_tag_of("U3"), None);
    }
}

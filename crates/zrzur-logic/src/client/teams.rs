//! Port of `components/client/teams.ts`.
//!
//! Zrzur Teams: the types and routes of proposal 0008 (workspace `docs/proposals/0008-teams.md`).
//! The routes go through `client.api.raw` in the web; here they are [`ApiRequest`] builders and
//! lenient answer readers (the server decides every right and every limit, the client only shows
//! them). Routes already in `zrzur-core/src/routes.rs`: `teams_of_user`, `teams_my_requests`,
//! `teams_accept_invite`, `teams_decline`, `teams_withdraw`, `teams_discover`; the others are
//! built here.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::regions::{PLAY_LANGUAGES, REGION_CHOICES};
use super::wire::{ApiRequest, Method, enc, file_id, file_url, num, obj, str_of, strings, truthy};

/// Whether this Zrzur turns Teams on: the root config's `features.teams` (pass `features`)
pub fn teams_available(features: &Value) -> bool {
    features.get("teams").and_then(Value::as_bool) == Some(true)
}

/// `TeamRole` values, in rank order
pub const TEAM_ROLES: &[&str] = &["Captain", "CoCaptain", "Member"];

/// The regions of tournaments (world regions), so a team matches them
pub const TEAM_REGIONS: &[&str] = REGION_CHOICES;

/// Languages a team can say it speaks (codes; names come from Intl)
pub const TEAM_LANGUAGES: &[&str] = PLAY_LANGUAGES;

// ------------------------------------------------------------------ types

/// `TeamRecord`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamRecord {
    pub tournaments: i64,
    pub wins: i64,
    pub matches_won: i64,
    pub matches_lost: i64,
}

/// `TeamTrophy`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamTrophy {
    pub tournament: String,
    pub server: String,
    pub placed: i64,
    /// ISO string or ms number, as sent
    pub at: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tournament_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
}

/// `TeamRecruiting`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamRecruiting {
    pub open: bool,
    pub games: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub questions: Vec<String>,
}

/// A team with every field a page reads (`teamOf`). The fields not typed here (logo, banner,
/// tag_colour, tag_badge, description, region, level, wings, perks, limits, plus, chat,
/// featured, crest, server, home, member_count, created_at, updated_at) stay in `rest`, as sent;
/// read them with the accessors.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Team {
    #[serde(rename = "_id")]
    pub id: String,
    pub name: String,
    pub tag: String,
    pub games: Vec<String>,
    pub languages: Vec<String>,
    pub captain: String,
    pub recruiting: TeamRecruiting,
    pub record: TeamRecord,
    pub trophies: Vec<TeamTrophy>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Team {
    fn get(&self, key: &str) -> Option<&Value> {
        self.rest.get(key).filter(|v| !v.is_null())
    }
    pub fn logo(&self) -> Option<&Value> {
        self.get("logo")
    }
    pub fn banner(&self) -> Option<&Value> {
        self.get("banner")
    }
    pub fn tag_colour(&self) -> Option<&str> {
        str_of(self.get("tag_colour"))
    }
    pub fn tag_badge(&self) -> Option<&str> {
        str_of(self.get("tag_badge"))
    }
    pub fn description(&self) -> Option<&str> {
        str_of(self.get("description"))
    }
    pub fn region(&self) -> Option<&str> {
        str_of(self.get("region"))
    }
    pub fn member_count(&self) -> Option<f64> {
        num(self.get("member_count"))
    }
    pub fn wings(&self) -> Option<f64> {
        num(self.get("wings"))
    }
    pub fn chat(&self) -> Option<&str> {
        str_of(self.get("chat"))
    }
    pub fn featured(&self) -> bool {
        self.get("featured").is_some_and(truthy)
    }
    pub fn crest(&self) -> Option<&Value> {
        self.get("crest")
    }
    pub fn server(&self) -> Option<&str> {
        str_of(self.get("server"))
    }
    pub fn home(&self) -> Option<&Value> {
        self.get("home")
    }
    /// The whole team as JSON (what [`team_limits`], [`logo_limit`], [`team_look`] read)
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// `TeamMember`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamMember {
    #[serde(rename = "_id")]
    pub id: TeamMemberId,
    /// `Captain`, `CoCaptain` or `Member` (as sent)
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined_at: Option<Value>,
}

/// `{ team, user }`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamMemberId {
    pub team: String,
    pub user: String,
}

/// `TeamRequest` (the raw request with `team` made an id and `team_info` filled)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamRequest {
    pub id: String,
    pub team: String,
    pub user: String,
    /// `Invite` | `Application`
    pub kind: String,
    pub by: String,
    pub message: Option<String>,
    pub answers: Vec<String>,
    /// `Pending` | `Accepted` | `Refused` | `Withdrawn`
    pub status: String,
    pub reason: Option<String>,
    pub created_at: Option<Value>,
    /// When a pending request runs out (14 days)
    pub expires_at: Option<Value>,
    /// The team, when the answer carries it
    pub team_info: Option<Team>,
}

/// A person's team, as their profile lists it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserTeam {
    pub team: Team,
    pub role: String,
}

/// Lengths and counts the server checks (proposal 0008, Data)
pub mod team_limits_consts {
    pub const NAME_MIN: usize = 2;
    pub const NAME_MAX: usize = 32;
    pub const TAG_MIN: usize = 2;
    pub const TAG_MAX: usize = 4;
    pub const DESCRIPTION: usize = 500;
    pub const GAMES: usize = 5;
    pub const GAME: usize = 48;
    pub const NOTE: usize = 200;
    pub const QUESTION: usize = 100;
    pub const QUESTIONS_MAX: usize = 3;
    pub const ANSWER: usize = 300;
    pub const MESSAGE: usize = 300;
    pub const REASON: usize = 200;
    pub const TEAMS_PER_USER: usize = 3;
}

// ------------------------------------------------------------------ levels

/// A Wings level and how many Wings reach it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamLevel {
    pub level: i64,
    pub wings: i64,
}

/// The team levels: one level, 2 Wings, with every team feature (owner, 2026-12-10). The
/// server's `levels` win.
pub const TEAM_LEVELS: &[TeamLevel] = &[TeamLevel { level: 1, wings: 2 }];

/// The Wings that unlock a team level (by default 2 for every feature)
pub fn team_level_wings(level: i64, levels: &[TeamLevel]) -> i64 {
    levels
        .iter()
        .find(|entry| entry.level == level)
        .map(|entry| entry.wings)
        .unwrap_or(TEAM_LEVELS[TEAM_LEVELS.len() - 1].wings)
}

/// What a level unlocks, by name (`TeamFeature`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamFeature {
    Banner,
    TagColour,
    AnimatedLogo,
    Members,
    Cocaptains,
    Featured,
}

/// The level that unlocks each look by default: all of them at the one team level
pub fn team_feature_level(_feature: TeamFeature) -> i64 {
    1
}

/// What a team may do at the moment (`TeamLimits`)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeamLimits {
    pub members: i64,
    pub cocaptains: i64,
    pub questions: i64,
    pub banner: bool,
    pub tag_colour: bool,
    pub animated_logo: bool,
    pub featured: bool,
    /// The largest logo in bytes (`team_logo_size`; 0 = no limit). `None`: the server did not say
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo_size: Option<i64>,
}

/// A limit as the server sent it: the web keeps numbers and booleans as they came
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LimitValue {
    Bool(bool),
    Num(f64),
}

impl LimitValue {
    fn read(value: Option<&Value>) -> Option<Self> {
        match value? {
            Value::Bool(b) => Some(Self::Bool(*b)),
            Value::Number(n) => n.as_f64().map(Self::Num),
            _ => None,
        }
    }
    fn as_bool(self) -> bool {
        match self {
            Self::Bool(b) => b,
            Self::Num(n) => n != 0.0,
        }
    }
    fn as_num(self) -> i64 {
        match self {
            Self::Bool(b) => b as i64,
            Self::Num(n) => n as i64,
        }
    }
}

/// `Partial<TeamLimits>`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartialTeamLimits {
    pub members: Option<LimitValue>,
    pub cocaptains: Option<LimitValue>,
    pub questions: Option<LimitValue>,
    pub banner: Option<LimitValue>,
    pub tag_colour: Option<LimitValue>,
    pub animated_logo: Option<LimitValue>,
    pub featured: Option<LimitValue>,
    pub logo_size: Option<LimitValue>,
}

impl PartialTeamLimits {
    fn feature(&self, feature: TeamFeature) -> Option<LimitValue> {
        match feature {
            TeamFeature::Banner => self.banner,
            TeamFeature::TagColour => self.tag_colour,
            TeamFeature::AnimatedLogo => self.animated_logo,
            TeamFeature::Members => self.members,
            TeamFeature::Cocaptains => self.cocaptains,
            TeamFeature::Featured => self.featured,
        }
    }

    /// Every field set, from whole limits
    pub fn from_full(limits: TeamLimits) -> Self {
        Self {
            members: Some(LimitValue::Num(limits.members as f64)),
            cocaptains: Some(LimitValue::Num(limits.cocaptains as f64)),
            questions: Some(LimitValue::Num(limits.questions as f64)),
            banner: Some(LimitValue::Bool(limits.banner)),
            tag_colour: Some(LimitValue::Bool(limits.tag_colour)),
            animated_logo: Some(LimitValue::Bool(limits.animated_logo)),
            featured: Some(LimitValue::Bool(limits.featured)),
            logo_size: limits.logo_size.map(|n| LimitValue::Num(n as f64)),
        }
    }

    /// Our names as the keys (`team.limits`, as the web spreads it)
    pub fn read_named(raw: &Value) -> Self {
        Self {
            members: LimitValue::read(raw.get("members")),
            cocaptains: LimitValue::read(raw.get("cocaptains")),
            questions: LimitValue::read(raw.get("questions")),
            banner: LimitValue::read(raw.get("banner")),
            tag_colour: LimitValue::read(raw.get("tag_colour")),
            animated_logo: LimitValue::read(raw.get("animated_logo")),
            featured: LimitValue::read(raw.get("featured")),
            logo_size: LimitValue::read(raw.get("logo_size")),
        }
    }

    /// `{ ...base, ...self }`
    pub fn apply_to(&self, base: TeamLimits) -> TeamLimits {
        TeamLimits {
            members: self.members.map_or(base.members, LimitValue::as_num),
            cocaptains: self.cocaptains.map_or(base.cocaptains, LimitValue::as_num),
            questions: self.questions.map_or(base.questions, LimitValue::as_num),
            banner: self.banner.map_or(base.banner, LimitValue::as_bool),
            tag_colour: self.tag_colour.map_or(base.tag_colour, LimitValue::as_bool),
            animated_logo: self
                .animated_logo
                .map_or(base.animated_logo, LimitValue::as_bool),
            featured: self.featured.map_or(base.featured, LimitValue::as_bool),
            logo_size: self.logo_size.map(LimitValue::as_num).or(base.logo_size),
        }
    }
}

/// The limits at a level, by the defaults
pub fn team_level_limits(level: i64) -> TeamLimits {
    let at = |feature| level >= team_feature_level(feature);
    TeamLimits {
        members: if at(TeamFeature::Members) { 50 } else { 10 },
        cocaptains: if at(TeamFeature::Cocaptains) { 5 } else { 1 },
        questions: if at(TeamFeature::Members) { 3 } else { 1 },
        banner: at(TeamFeature::Banner),
        tag_colour: at(TeamFeature::TagColour),
        animated_logo: at(TeamFeature::AnimatedLogo),
        featured: at(TeamFeature::Featured),
        logo_size: None,
    }
}

/// A team with no Wings (`FREE_TEAM_LIMITS`)
pub fn free_team_limits() -> TeamLimits {
    team_level_limits(0)
}

/// A team at the top level (`TOP_TEAM_LIMITS`)
pub fn top_team_limits() -> TeamLimits {
    team_level_limits(TEAM_LEVELS[TEAM_LEVELS.len() - 1].level)
}

/// The keys of the server's limits, as `TeamLimits` names them
pub const LIMIT_KEYS: &[&str] = &[
    "team_members",
    "team_cocaptains",
    "team_questions",
    "team_banner",
    "team_tag_colour",
    "team_animated_logo",
    "team_featured",
    "team_logo_size",
];

/// The server's limits (`{team_banner: true, …}`) by our names. `team_tag` and `team_tag_badge`
/// are no longer read (server tags replaced them, proposal 0025).
pub fn read_team_limits(raw: &Value) -> PartialTeamLimits {
    let mut read = PartialTeamLimits {
        members: LimitValue::read(raw.get("team_members")),
        cocaptains: LimitValue::read(raw.get("team_cocaptains")),
        questions: LimitValue::read(raw.get("team_questions")),
        banner: LimitValue::read(raw.get("team_banner")),
        tag_colour: LimitValue::read(raw.get("team_tag_colour")),
        animated_logo: LimitValue::read(raw.get("team_animated_logo")),
        featured: LimitValue::read(raw.get("team_featured")),
        logo_size: LimitValue::read(raw.get("team_logo_size")),
    };
    // a server that keeps one switch for both looks
    if read.tag_colour.is_none() {
        if let Some(LimitValue::Bool(b)) = read.banner {
            read.tag_colour = Some(LimitValue::Bool(b));
        }
    }
    read
}

/// A team's Wings level, when it is known (`team.level`, else `team.perks.level`)
pub fn team_level_of(team: Option<&Value>) -> Option<f64> {
    let team = team?;
    num(team.get("level")).or_else(|| num(team.get("perks").and_then(|p| p.get("level"))))
}

/// The limits of a team now: what the server sent, else the defaults of its level. An older
/// answer (no level, the captain's Plus) still reads. `team`: the team JSON, `None` for none.
pub fn team_limits(team: Option<&Value>) -> TeamLimits {
    let perks = team
        .and_then(|t| t.get("perks"))
        .filter(|p| !p.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let level = team_level_of(team);
    let legacy_plus = match perks.get("plus") {
        Some(v) if !v.is_null() => truthy(v),
        _ => team.and_then(|t| t.get("plus")).is_some_and(truthy),
    };
    let base = match level {
        Some(level) => team_level_limits(level as i64),
        None if legacy_plus => top_team_limits(),
        // an older answer: the server sends a banner or a colour only while the team may show them
        None => TeamLimits {
            banner: true,
            tag_colour: true,
            ..free_team_limits()
        },
    };
    let nested = match perks.get("limits") {
        Some(limits @ Value::Object(_)) => limits,
        _ => &perks,
    };
    let with_server = read_team_limits(nested).apply_to(base);
    match team.and_then(|t| t.get("limits")) {
        Some(limits @ Value::Object(_)) => {
            PartialTeamLimits::read_named(limits).apply_to(with_server)
        }
        _ => with_server,
    }
}

/// One level as `GET /teams/<t>/perks` lists it
#[derive(Clone, Debug, PartialEq)]
pub struct TeamLevelInfo {
    pub level: i64,
    pub wings: i64,
    pub limits: PartialTeamLimits,
}

/// The level that unlocks a look: from the server's levels when it sent them (the lowest whose
/// limits allow it), else the default
pub fn unlock_level(feature: TeamFeature, levels: Option<&[TeamLevelInfo]>) -> i64 {
    let mut known: Vec<&TeamLevelInfo> = levels
        .unwrap_or(&[])
        .iter()
        .filter(|entry| entry.limits.feature(feature).is_some())
        .collect();
    known.sort_by_key(|entry| entry.level);
    let first = known
        .iter()
        .find(|entry| match entry.limits.feature(feature) {
            Some(LimitValue::Bool(true)) => true,
            Some(LimitValue::Num(n)) => n > 10.0,
            _ => false,
        });
    first.map_or(team_feature_level(feature), |entry| entry.level)
}

/// The free logo size (proposal 0008: "at most 1 MB"), only before a team exists
pub const FREE_LOGO_SIZE: i64 = 1_048_576;

/// The largest logo that may be picked, in bytes; `None` when nothing is known (the server still
/// checks). A team's own `team_logo_size` wins; a team being created (`None`) takes the free size.
pub fn logo_limit(team: Option<&Value>) -> Option<i64> {
    match team_limits(team).logo_size {
        Some(size) => (size > 0).then_some(size),
        None => team.is_none().then_some(FREE_LOGO_SIZE),
    }
}

/// Whether a picked logo is too large for the limit
pub fn logo_too_large(size: u64, max: Option<i64>) -> bool {
    matches!(max, Some(max) if max > 0 && size as i128 > max as i128)
}

/// Decimal and group separators of `Intl.NumberFormat(locale)` for the app's languages
pub(crate) fn separators(locale: Option<&str>) -> (&'static str, &'static str, usize) {
    let lang = locale
        .unwrap_or("en")
        .split(['-', '_'])
        .next()
        .unwrap_or("en");
    match lang {
        "de" => (",", ".", 1),
        "es" => (",", ".", 2),
        "fr" => (",", "\u{202F}", 1),
        "ru" => (",", "\u{00A0}", 1),
        _ => (".", ",", 1),
    }
}

/// Digits with the group separator every three (none below `4 + min_group - 1` digits)
pub(crate) fn group_digits(digits: &str, group: &str, min_group: usize) -> String {
    if digits.len() <= 3 || digits.len() < 4 + (min_group - 1) {
        return digits.to_string();
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push_str(group);
        }
        out.push(c);
    }
    out
}

/// `Intl.NumberFormat(locale, { maximumFractionDigits: 1, numberingSystem: "latn" })`
fn format_number(value: f64, locale: Option<&str>) -> String {
    let (decimal, group, min_group) = separators(locale);
    let rounded = (value * 10.0).round() / 10.0;
    let whole = rounded.trunc() as i64;
    let tenth = ((rounded - whole as f64) * 10.0).round() as i64;
    let digits = whole.abs().to_string();
    let grouped = group_digits(&digits, group, min_group);
    let sign = if whole < 0 { "-" } else { "" };
    if tenth != 0 {
        format!("{sign}{grouped}{decimal}{}", tenth.abs())
    } else {
        format!("{sign}{grouped}")
    }
}

/// A size in megabytes as people read it: 1 MiB is "1 MB", 2,500,000 bytes "2.5 MB"; under a
/// megabyte in KB. Western digits, the reader's separator.
pub fn size_label(bytes: i64, locale: Option<&str>) -> String {
    const MIB: i64 = 1_048_576;
    if bytes >= 1_000_000 {
        let value = if bytes % MIB == 0 {
            (bytes / MIB) as f64
        } else {
            bytes as f64 / 1_000_000.0
        };
        return format!("{} MB", format_number(value, locale));
    }
    let kb = ((bytes as f64 / 1000.0).round()).max(1.0);
    format!("{} KB", format_number(kb, locale))
}

/// A size inside a sentence: left-to-right in its own isolate, so Arabic reads «2.5 MB»
pub fn size_text(bytes: i64, locale: Option<&str>) -> String {
    format!("\u{2066}{}\u{2069}", size_label(bytes, locale))
}

/// `TeamLogoTooLarge {max, level_max?}`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoRefusal {
    pub max: Option<f64>,
    /// Set when a higher team level would allow a larger one (0 = no limit)
    pub higher_max: Option<f64>,
    /// The level that would
    pub level: Option<f64>,
}

/// The server refused the logo (`TeamLogoTooLarge`); `None` for any other error
pub fn logo_refusal(error: &Value) -> Option<LogoRefusal> {
    if str_of(error.get("type")) != Some("TeamLogoTooLarge") {
        return None;
    }
    let higher = match error.get("level_max") {
        Some(v) if !v.is_null() => Some(v),
        _ => error.get("plus_max"),
    };
    Some(LogoRefusal {
        max: num(error.get("max")),
        higher_max: num(higher),
        level: num(error.get("level")),
    })
}

// ------------------------------------------------------------------ tags

fn is_tag_char(c: char) -> bool {
    c.is_ascii_uppercase()
        || c.is_ascii_digit()
        || ('\u{0621}'..='\u{064A}').contains(&c)
        || ('\u{0660}'..='\u{0669}').contains(&c)
}

/// `TAG_PATTERN`: letters A–Z, Arabic letters and digits; 2 to 4 of them
pub fn tag_pattern_matches(tag: &str) -> bool {
    let count = tag.chars().count();
    (2..=4).contains(&count) && tag.chars().all(is_tag_char)
}

/// JavaScript's `\s`
pub(crate) fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

/// A tag as the server keeps it: no spaces, Latin letters in capitals
pub fn normalise_tag(value: &str) -> String {
    value
        .chars()
        .filter(|c| !is_js_space(*c))
        .collect::<String>()
        .to_uppercase()
}

/// What is wrong with a draft, for the fields that say so
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamDraftProblem {
    NameLength,
    TagFormat,
    DescriptionLength,
    GamesCount,
    QuestionLength,
}

/// The problems by field (`{ name?, tag?, description?, games?, questions? }`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TeamDraftProblems {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<TeamDraftProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<TeamDraftProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<TeamDraftProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub games: Option<TeamDraftProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<TeamDraftProblem>,
}

impl TeamDraftProblems {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `teamDraftProblems`
pub fn team_draft_problems(
    name: &str,
    tag: &str,
    description: &str,
    games: &[String],
    questions: &[String],
) -> TeamDraftProblems {
    use team_limits_consts as l;
    let mut problems = TeamDraftProblems::default();
    let name = name.trim_matches(is_js_space).chars().count();
    if !(l::NAME_MIN..=l::NAME_MAX).contains(&name) {
        problems.name = Some(TeamDraftProblem::NameLength);
    }
    if !tag_pattern_matches(&normalise_tag(tag)) {
        problems.tag = Some(TeamDraftProblem::TagFormat);
    }
    if description.chars().count() > l::DESCRIPTION {
        problems.description = Some(TeamDraftProblem::DescriptionLength);
    }
    if games.len() > l::GAMES {
        problems.games = Some(TeamDraftProblem::GamesCount);
    }
    if questions.iter().any(|q| q.chars().count() > l::QUESTION) {
        problems.questions = Some(TeamDraftProblem::QuestionLength);
    }
    problems
}

/// A file id, whether the API sent the id or the whole file
pub fn team_file_id(file: Option<&Value>) -> Option<&str> {
    file_id(file)
}

/// Where a team's logo (`"icons"`) or banner (`"banners"`) can be seen
pub fn team_file_url(media_url: Option<&str>, file: Option<&Value>, tag: &str) -> Option<String> {
    file_url(media_url, file, tag)
}

// ------------------------------------------------------------------ roles

/// Whether a role may invite, accept applications and remove members
pub fn can_recruit(role: Option<&str>) -> bool {
    matches!(role, Some("Captain") | Some("CoCaptain"))
}

/// Whether `actor` may remove `target` (not the captain, not a co-captain unless the captain)
pub fn can_remove(actor: Option<&str>, target: Option<&str>) -> bool {
    let (Some(actor), Some(target)) = (actor, target) else {
        return false;
    };
    if target == "Captain" {
        return false;
    }
    if actor == "Captain" {
        return true;
    }
    actor == "CoCaptain" && target == "Member"
}

/// Days since 1970-01-01 of a civil date
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// `Date.parse` for the ISO 8601 strings the API sends (`2026-12-15T10:00:00.000Z`, with an
/// optional offset, or a date alone); NaN when it does not read
pub fn parse_iso_ms(value: &str) -> f64 {
    let b = value.as_bytes();
    let n = |range: std::ops::Range<usize>| -> Option<i64> {
        value
            .get(range)
            .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))?
            .parse()
            .ok()
    };
    let (Some(y), Some(mo), Some(d)) = (n(0..4), n(5..7), n(8..10)) else {
        return f64::NAN;
    };
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return f64::NAN;
    }
    let days = days_from_civil(y, mo, d);
    if b.len() == 10 {
        return (days * 86_400_000) as f64;
    }
    if !matches!(b.get(10), Some(b'T') | Some(b' ')) {
        return f64::NAN;
    }
    let (Some(h), Some(mi)) = (n(11..13), n(14..16)) else {
        return f64::NAN;
    };
    let mut i = 16;
    let mut s = 0;
    let mut ms = 0.0;
    if b.get(16) == Some(&b':') {
        let Some(sec) = n(17..19) else {
            return f64::NAN;
        };
        s = sec;
        i = 19;
        if b.get(19) == Some(&b'.') {
            let start = 20;
            let mut end = start;
            while end < b.len() && b[end].is_ascii_digit() {
                end += 1;
            }
            let frac = &value[start..end];
            ms = format!("0.{frac}").parse::<f64>().unwrap_or(0.0) * 1000.0;
            ms = ms.trunc();
            i = end;
        }
    }
    let offset_min = match &value[i..] {
        "Z" | "z" => 0,
        "" => 0, // local time in JS; the API always sends Z
        rest if rest.len() == 6 && (rest.starts_with('+') || rest.starts_with('-')) => {
            let (Some(oh), Some(om)) = (
                rest[1..3].parse::<i64>().ok(),
                rest[4..6].parse::<i64>().ok(),
            ) else {
                return f64::NAN;
            };
            let sign = if rest.starts_with('-') { -1 } else { 1 };
            sign * (oh * 60 + om)
        }
        _ => return f64::NAN,
    };
    let secs = days * 86_400 + h * 3600 + mi * 60 + s - offset_min * 60;
    secs as f64 * 1000.0 + ms
}

/// A time the API sends as ms or an ISO string, as ms (`undefined` → +∞, as `sortMembers` does)
pub fn time_ms(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Null) => f64::INFINITY,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => parse_iso_ms(s),
        Some(_) => f64::NAN,
    }
}

/// Roles first (captain, co-captains, members), then who joined first
pub fn sort_members<T: Clone>(
    members: &[T],
    role: impl Fn(&T) -> &str,
    joined_at: impl Fn(&T) -> Option<&Value>,
) -> Vec<T> {
    let rank = |r: &str| {
        TEAM_ROLES
            .iter()
            .position(|x| *x == r)
            .map_or(-1, |p| p as i64)
    };
    let mut sorted = members.to_vec();
    sorted.sort_by(|a, b| {
        let by_role = rank(role(a)) - rank(role(b));
        if by_role != 0 {
            return by_role.cmp(&0);
        }
        let (x, y) = (time_ms(joined_at(a)), time_ms(joined_at(b)));
        // `a - b` is NaN for ∞ - ∞ and unparsable dates: equal, as the web's sort reads it
        let diff = x - y;
        if diff.is_nan() || diff == 0.0 {
            std::cmp::Ordering::Equal
        } else if diff < 0.0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    sorted
}

// ------------------------------------------------------------------ badges and crests

/// The badge icons a tag may carry: the server's fixed list (`v0::TEAM_BADGES`), in its order
pub const TEAM_BADGES: &[&str] = &[
    "sword",
    "shield",
    "crown",
    "flame",
    "star",
    "bolt",
    "skull",
    "dragon",
    "wolf",
    "falcon",
    "lion",
    "bird",
    "trophy",
    "target",
    "rocket",
    "gem",
    "heart",
    "moon",
    "sun",
    "leaf",
    "wave",
    "mountain",
    "ghost",
    "controller",
];

/// A badge the client can draw, else the default one
pub fn team_badge_of(value: Option<&str>) -> &'static str {
    let value = value.unwrap_or("");
    TEAM_BADGES
        .iter()
        .find(|b| **b == value)
        .copied()
        .unwrap_or("shield")
}

/// Shapes of a ready-made crest (`v0::TEAM_CREST_SHAPES`)
pub const TEAM_CREST_SHAPES: &[&str] = &[
    "shield", "round", "hexagon", "diamond", "badge", "pennant", "blade", "royal", "winged",
    "roundel", "star", "chevron",
    "arch", "dome", "banner", "heater", "fang", "horned", "crystal", "octagon",
];

/// Colours of a ready-made crest (`v0::TEAM_CREST_COLOURS`)
pub const TEAM_CREST_COLOURS: &[&str] = &[
    "raspberry",
    "crimson",
    "ember",
    "gold",
    "lime",
    "emerald",
    "teal",
    "sky",
    "cobalt",
    "violet",
    "rose",
    "slate",
    "night",
    "aurum",
    "silver",
    "bronze",
    "obsidian",
];

pub const TEAM_CREST_ARENA: &[&str] = &[
    "gamepad",
    "headset",
    "crossed-swords",
    "bow",
    "royal-crown",
    "cup",
    "lightning",
    "fire",
    "bullseye",
    "sword-shield",
    "rocket-ship",
    "dice",
];
pub const TEAM_CREST_SKY: &[&str] = &[
    "starling",
    "feather",
    "wings",
    "crescent",
    "comet",
    "north-star",
    "storm",
];
pub const TEAM_CREST_LEVANT: &[&str] = &[
    "jasmine", "khatam", "lantern", "khanjar", "saker", "horse", "olive", "palm",
];
pub const TEAM_CREST_BEASTS: &[&str] = &[
    "wolf-head",
    "lion-head",
    "eagle-head",
    "dragon-head",
    "viper-head",
    "bear-head",
];

pub const TEAM_CREST_SYRIA: &[&str] = &[
    "syria-map", "syria-dawn", "broken-chains", "tadmur-arch", "hama-noria", "word-suriya",
    "word-halab", "word-homs", "word-hama", "word-latakia", "word-tartus", "word-idlib",
    "word-daraa", "word-suwayda", "word-quneitra", "word-deir-ezzor", "word-raqqa",
    "word-hasaka", "word-qamishli", "word-manbij", "word-al-bab", "word-salamiyah",
    "word-maarra", "word-jableh", "word-tadmur",
];
pub const TEAM_CREST_DAMASCUS: &[&str] = &[
    "umayyad-mosque", "qasioun", "word-dimashq", "word-rif-dimashq", "word-sham", "word-midan",
    "word-qaboun", "word-barzeh", "word-zabadani", "word-madaya", "word-qalamoun",
    "word-yabroud", "word-nabek", "word-tall", "word-qatana",
];
pub const TEAM_CREST_GHOUTA: &[&str] = &[
    "ghouta-tree", "ghouta-fist", "ghouta-rescuer", "douma-grapes", "word-ghouta",
    "word-ghouta-east", "word-douma", "word-harasta", "word-arbin", "word-zamalka", "word-saqba",
    "word-kafr-batna", "word-hamouriyah", "word-jisreen", "word-mleha", "word-ein-tarma",
    "word-misraba", "word-mudayra", "word-beit-sawa", "word-hazzeh", "word-aftris", "word-jobar",
    "word-jaramana", "word-zabdin", "word-adra", "word-rihan", "word-shifuniyah", "word-maydaa",
    "word-tal-swan", "word-hawsh-nasri", "word-hawsh-dawahira", "word-hawsh-fara",
    "word-hufayr-tahta", "word-wafidin", "word-dahiyat-harasta", "word-shabaa",
    "word-deir-asafir", "word-hutaytat-turkman", "word-hawsh-sultan", "word-sahba", "word-marj",
    "word-marj-sultan", "word-nashabiyah", "word-otaybah", "word-ahmadiyah", "word-bahariyah",
    "word-bilaliyah", "word-beit-nayim", "word-bzeineh", "word-deir-salman",
    "word-harasta-qantara", "word-jarba", "word-khamisiyah", "word-mansoura", "word-nawla",
    "word-abadah", "word-autaya", "word-qasimiyah", "word-qisa", "word-salihiyah",
    "word-wadyan-rabi", "word-zamaniyah", "word-harran-awamid", "word-judaydat-khas",
    "word-kafrayn", "word-ghizlaniyah", "word-hayjanah", "word-qarahta", "word-sakka",
    "word-ghasulah", "word-dalbeh", "word-bitariyah", "word-deir-hajar", "word-tal-maskan",
    "word-babbila", "word-yalda", "word-beit-sahem", "word-aqraba", "word-hujayrah",
    "word-sbeneh", "word-buwaydah", "word-najha", "word-sayyidah-zaynab", "word-dhiyabiyah",
    "word-darayya", "word-moadamiyeh", "word-sahnaya", "word-ashrafiyat-sahnaya", "word-kisweh",
    "word-mezzeh", "word-kafr-souseh", "word-khan-dannun", "word-zakiyah", "word-harjalah",
    "word-deir-khabiyah", "word-deir-ali", "word-damin", "word-mubarakah", "word-qarmashiyah",
    "word-bayyad", "word-malikiyah", "word-husayniyah", "word-bahdaliyah", "word-hawsh-sahya",
    "word-khirbet-ward", "word-muallaqah", "word-judaydat-artouz", "word-taybah",
    "word-ein-bayda", "word-shaqhab", "word-muqaylibah", "word-adliyah", "word-maranah",
];
pub const TEAM_CREST_COUNTRY_NAMES: &[&str] = &[
    "name-sa", "name-ae", "name-qa", "name-kw", "name-bh", "name-om", "name-ye", "name-iq",
    "name-sy", "name-lb", "name-jo", "name-ps", "name-eg", "name-sd", "name-ly", "name-tn",
    "name-dz", "name-ma", "name-mr", "name-so", "name-dj", "name-km", "name-ad", "name-af",
    "name-ag", "name-al", "name-am", "name-ao", "name-ar", "name-at", "name-au", "name-az",
    "name-ba", "name-bb", "name-bd", "name-be", "name-bf", "name-bg", "name-bi", "name-bj",
    "name-bn", "name-bo", "name-br", "name-bs", "name-bt", "name-bw", "name-by", "name-bz",
    "name-ca", "name-cd", "name-cf", "name-cg", "name-ch", "name-ci", "name-cl", "name-cm",
    "name-cn", "name-co", "name-cr", "name-cu", "name-cv", "name-cy", "name-cz", "name-de",
    "name-dk", "name-dm", "name-do", "name-ec", "name-ee", "name-er", "name-es", "name-et",
    "name-fi", "name-fj", "name-fm", "name-fr", "name-ga", "name-gb", "name-gd", "name-ge",
    "name-gh", "name-gm", "name-gn", "name-gq", "name-gr", "name-gt", "name-gw", "name-gy",
    "name-hn", "name-hr", "name-ht", "name-hu", "name-id", "name-ie", "name-in", "name-ir",
    "name-is", "name-it", "name-jm", "name-jp", "name-ke", "name-kg", "name-kh", "name-ki",
    "name-kn", "name-kp", "name-kr", "name-kz", "name-la", "name-lc", "name-li", "name-lk",
    "name-lr", "name-ls", "name-lt", "name-lu", "name-lv", "name-mc", "name-md", "name-me",
    "name-mg", "name-mh", "name-mk", "name-ml", "name-mm", "name-mn", "name-mt", "name-mu",
    "name-mv", "name-mw", "name-mx", "name-my", "name-mz", "name-na", "name-ne", "name-ng",
    "name-ni", "name-nl", "name-no", "name-np", "name-nr", "name-nz", "name-pa", "name-pe",
    "name-pg", "name-ph", "name-pk", "name-pl", "name-pt", "name-pw", "name-py", "name-ro",
    "name-rs", "name-ru", "name-rw", "name-sb", "name-sc", "name-se", "name-sg", "name-si",
    "name-sk", "name-sl", "name-sm", "name-sn", "name-sr", "name-ss", "name-st", "name-sv",
    "name-sz", "name-td", "name-tg", "name-th", "name-tj", "name-tl", "name-tm", "name-to",
    "name-tr", "name-tt", "name-tv", "name-tz", "name-ua", "name-ug", "name-us", "name-uy",
    "name-uz", "name-va", "name-vc", "name-ve", "name-vn", "name-vu", "name-ws", "name-za",
    "name-zm", "name-zw",
];
pub const TEAM_CREST_ARABIAN: &[&str] = &[
    "zenobia", "allat-lion", "ayyubid", "saladin-eagle", "mamluk", "raider", "war-horse",
    "shaheen", "twin-sabres", "aleppo-citadel", "sham-gazelle", "desert-ram", "corsair",
    "crescent-star",
];
pub const TEAM_CREST_WARRIORS: &[&str] = &[
    "immortal", "savaran", "assyrian", "lamassu", "war-elephant", "golden-pharaoh",
    "jackal-guard", "leonidas", "centurion", "gladiator", "ronin", "viking-jarl", "shadow-ninja",
];
pub const TEAM_CREST_WILD: &[&str] = &[
    "dire-wolf", "tiger-lord", "leopard", "panther", "falcon-lord", "king-cobra", "silverback",
    "syrian-bear", "night-owl", "wild-boar", "sand-fox", "scorpion-king",
];
pub const TEAM_CREST_LEGENDS: &[&str] = &[
    "tinnin", "anqa", "black-wyvern", "ifrit", "ghoul", "horned-skull", "sultan-crown",
];
pub const TEAM_CREST_FLAGS: &[&str] = &[
    "flag-sa", "flag-ae", "flag-qa", "flag-kw", "flag-bh", "flag-om", "flag-ye", "flag-iq",
    "flag-sy", "flag-lb", "flag-jo", "flag-ps", "flag-eg", "flag-sd", "flag-ly", "flag-tn",
    "flag-dz", "flag-ma", "flag-mr", "flag-so", "flag-dj", "flag-km", "flag-ad", "flag-af",
    "flag-ag", "flag-al", "flag-am", "flag-ao", "flag-ar", "flag-at", "flag-au", "flag-az",
    "flag-ba", "flag-bb", "flag-bd", "flag-be", "flag-bf", "flag-bg", "flag-bi", "flag-bj",
    "flag-bn", "flag-bo", "flag-br", "flag-bs", "flag-bt", "flag-bw", "flag-by", "flag-bz",
    "flag-ca", "flag-cd", "flag-cf", "flag-cg", "flag-ch", "flag-ci", "flag-cl", "flag-cm",
    "flag-cn", "flag-co", "flag-cr", "flag-cu", "flag-cv", "flag-cy", "flag-cz", "flag-de",
    "flag-dk", "flag-dm", "flag-do", "flag-ec", "flag-ee", "flag-er", "flag-es", "flag-et",
    "flag-fi", "flag-fj", "flag-fm", "flag-fr", "flag-ga", "flag-gb", "flag-gd", "flag-ge",
    "flag-gh", "flag-gm", "flag-gn", "flag-gq", "flag-gr", "flag-gt", "flag-gw", "flag-gy",
    "flag-hn", "flag-hr", "flag-ht", "flag-hu", "flag-id", "flag-ie", "flag-in", "flag-ir",
    "flag-is", "flag-it", "flag-jm", "flag-jp", "flag-ke", "flag-kg", "flag-kh", "flag-ki",
    "flag-kn", "flag-kp", "flag-kr", "flag-kz", "flag-la", "flag-lc", "flag-li", "flag-lk",
    "flag-lr", "flag-ls", "flag-lt", "flag-lu", "flag-lv", "flag-mc", "flag-md", "flag-me",
    "flag-mg", "flag-mh", "flag-mk", "flag-ml", "flag-mm", "flag-mn", "flag-mt", "flag-mu",
    "flag-mv", "flag-mw", "flag-mx", "flag-my", "flag-mz", "flag-na", "flag-ne", "flag-ng",
    "flag-ni", "flag-nl", "flag-no", "flag-np", "flag-nr", "flag-nz", "flag-pa", "flag-pe",
    "flag-pg", "flag-ph", "flag-pk", "flag-pl", "flag-pt", "flag-pw", "flag-py", "flag-ro",
    "flag-rs", "flag-ru", "flag-rw", "flag-sb", "flag-sc", "flag-se", "flag-sg", "flag-si",
    "flag-sk", "flag-sl", "flag-sm", "flag-sn", "flag-sr", "flag-ss", "flag-st", "flag-sv",
    "flag-sz", "flag-td", "flag-tg", "flag-th", "flag-tj", "flag-tl", "flag-tm", "flag-to",
    "flag-tr", "flag-tt", "flag-tv", "flag-tz", "flag-ua", "flag-ug", "flag-us", "flag-uy",
    "flag-uz", "flag-va", "flag-vc", "flag-ve", "flag-vn", "flag-vu", "flag-ws", "flag-za",
    "flag-zm", "flag-zw",
];

/// The writings a name on a crest (`name-de`, `word-douma`) can have besides
/// Arabic, as `name-de.fr`; `own` is the country's own language
/// (`v0::TEAM_CREST_WRITINGS`)
pub const TEAM_CREST_WRITINGS: &[&str] = &["en", "de", "fr", "es", "ru", "own"];

/// The symbol without its writing: `name-de.fr` is `name-de`. Only names have one.
pub fn team_crest_base(symbol: &str) -> &str {
    match symbol.split_once('.') {
        Some((base, writing))
            if (base.starts_with("name-") || base.starts_with("word-")) && TEAM_CREST_WRITINGS.contains(&writing) =>
        {
            base
        }
        _ => symbol,
    }
}

/// Drawn emblems of a crest, by collection (`v0::TEAM_CREST_FIGURES`)
pub fn team_crest_figures() -> impl Iterator<Item = &'static str> {
    TEAM_CREST_ARENA
        .iter()
        .chain(TEAM_CREST_SKY)
        .chain(TEAM_CREST_LEVANT)
        .chain(TEAM_CREST_BEASTS)
        .chain(TEAM_CREST_SYRIA)
        .chain(TEAM_CREST_DAMASCUS)
        .chain(TEAM_CREST_GHOUTA)
        .chain(TEAM_CREST_COUNTRY_NAMES)
        .chain(TEAM_CREST_ARABIAN)
        .chain(TEAM_CREST_WARRIORS)
        .chain(TEAM_CREST_WILD)
        .chain(TEAM_CREST_LEGENDS)
        .chain(TEAM_CREST_FLAGS)
        .copied()
}

/// A crest the client can draw
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrestLook {
    pub shape: &'static str,
    /// The figure, or a badge
    pub symbol: &'static str,
    /// Set when the symbol is a drawn figure
    pub figure: Option<&'static str>,
    pub colour: &'static str,
    pub accent: Option<&'static str>,
}

/// `crestOf`: unknown parts fall back to the first ones. `crest`: `{shape, symbol, colour, accent?}`
pub fn crest_of(crest: Option<&Value>) -> Option<CrestLook> {
    let crest = crest.filter(|c| truthy(c))?;
    let pick = |list: &'static [&'static str], value: Option<&str>| -> &'static str {
        value
            .and_then(|v| list.iter().find(|x| **x == v).copied())
            .unwrap_or(list[0])
    };
    let symbol = str_of(crest.get("symbol"));
    // a name keeps its writing in the saved symbol; the figure is the name
    let figure = symbol.and_then(|s| team_crest_figures().find(|f| *f == team_crest_base(s)));
    let accent = str_of(crest.get("accent"))
        .filter(|a| !a.is_empty())
        .and_then(|a| TEAM_CREST_COLOURS.iter().find(|x| **x == a).copied());
    Some(CrestLook {
        shape: pick(TEAM_CREST_SHAPES, str_of(crest.get("shape"))),
        symbol: figure.unwrap_or_else(|| team_badge_of(symbol)),
        figure,
        colour: pick(TEAM_CREST_COLOURS, str_of(crest.get("colour"))),
        accent,
    })
}

/// Calm tones for a team without a colour of its own, picked by its id. All carry white text.
pub const TEAM_TONES: &[&str] = &[
    "#c2185b", "#6d4fd8", "#1f6fd1", "#0f8a7e", "#c25a12", "#a23aa8", "#2f7d3d", "#b4342d",
];

fn hash(value: &str) -> u32 {
    value
        .chars()
        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32))
}

/// `#rrggbb`, or nothing
pub fn is_hex_colour(value: Option<&str>) -> bool {
    matches!(value, Some(v) if v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A team's colour: its tag colour while its level allows one, else its own tone from
/// `TEAM_TONES` (by `_id || name || ""`)
pub fn team_colour(
    id: Option<&str>,
    name: Option<&str>,
    tag_colour: Option<&str>,
    colour_allowed: bool,
) -> String {
    if colour_allowed && is_hex_colour(tag_colour) {
        return tag_colour.unwrap_or_default().to_string();
    }
    let key = id
        .filter(|s| !s.is_empty())
        .or(name.filter(|s| !s.is_empty()))
        .unwrap_or("");
    TEAM_TONES[(hash(key) as usize) % TEAM_TONES.len()].to_string()
}

// `common/lib/initials.ts` (kept private here; the `common` port owns the public one)
fn is_arabic_letter(c: char) -> bool {
    ('\u{0620}'..='\u{064A}').contains(&c)
        || ('\u{066E}'..='\u{06D3}').contains(&c)
        || ('\u{06FA}'..='\u{06FF}').contains(&c)
}

fn is_mark(c: char) -> bool {
    let c = c as u32;
    (0x0300..=0x036F).contains(&c)
        || (0x0610..=0x061A).contains(&c)
        || (0x064B..=0x065F).contains(&c)
        || c == 0x0670
        || (0x06D6..=0x06ED).contains(&c)
        || c == 0x0640
        || (0x200B..=0x200F).contains(&c)
        || (0x202A..=0x202E).contains(&c)
        || (0x2060..=0x2069).contains(&c)
}

fn first_letter(word: &str) -> Option<char> {
    let letters: Vec<char> = word.chars().filter(|c| !is_mark(*c)).collect();
    if letters.len() > 3 && letters[0] == 'ا' && letters[1] == 'ل' && is_arabic_letter(letters[2])
    {
        return Some(letters[2]);
    }
    letters.first().copied()
}

fn initials_text(input: &str, max: usize) -> String {
    let letters: Vec<char> = input
        .split(is_js_space)
        .filter_map(first_letter)
        .take(max)
        .collect();
    let joiner = if letters.iter().any(|c| is_arabic_letter(*c)) {
        "\u{200C}"
    } else {
        ""
    };
    letters
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(joiner)
}

/// One or two letters for a team without a logo, by the app's initials rule
pub fn team_monogram(name: &str) -> String {
    let letters = initials_text(name.trim_matches(is_js_space), 2).to_uppercase();
    if letters.is_empty() {
        "?".into()
    } else {
        letters
    }
}

/// How a team without a logo looks, the same on every screen
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamLook {
    pub colour: String,
    pub letters: String,
}

/// `teamLook(team, colourAllowed = teamLimits(team).tag_colour)`; `team` is the team JSON
pub fn team_look(team: &Value, colour_allowed: Option<bool>) -> TeamLook {
    let allowed = colour_allowed.unwrap_or_else(|| team_limits(Some(team)).tag_colour);
    TeamLook {
        colour: team_colour(
            str_of(team.get("_id")),
            str_of(team.get("name")),
            str_of(team.get("tag_colour")),
            allowed,
        ),
        letters: team_monogram(str_of(team.get("name")).unwrap_or("")),
    }
}

// ------------------------------------------------------------------ perks

/// A team's Wings (`GET /teams/<t>/perks`)
#[derive(Clone, Debug, PartialEq)]
pub struct TeamPerks {
    pub level: i64,
    pub wings: i64,
    pub limits: PartialTeamLimits,
    pub levels: Vec<TeamLevelInfo>,
    /// Wings you gave it, when the answer says
    pub mine: Option<f64>,
    /// The level of its home server's Wings, when it has one
    pub server_level: Option<f64>,
}

fn first_num(values: &[Option<&Value>]) -> Option<f64> {
    values.iter().find_map(|v| num(*v))
}

fn or_else<'a>(a: Option<&'a Value>, b: impl FnOnce() -> Option<&'a Value>) -> Option<&'a Value> {
    match a {
        Some(v) if !v.is_null() => Some(v),
        _ => b(),
    }
}

/// Read the perks answer leniently (names as the server's perks)
pub fn read_team_perks(answer: &Value) -> TeamPerks {
    let empty = json!({});
    let raw = if answer.is_null() { &empty } else { answer };
    let supercharge = or_else(raw.get("supercharge"), || None).unwrap_or(&empty);
    let mut levels: Vec<TeamLevelInfo> = match raw.get("levels") {
        Some(Value::Array(items)) => items
            .iter()
            .filter(|entry| !entry.is_null())
            .map(|entry| TeamLevelInfo {
                level: first_num(&[entry.get("level")]).unwrap_or(0.0) as i64,
                wings: first_num(&[
                    entry.get("wings"),
                    entry.get("supercharges"),
                    entry.get("count"),
                ])
                .unwrap_or(0.0) as i64,
                limits: read_team_limits(
                    or_else(entry.get("limits"), || {
                        or_else(entry.get("perks"), || Some(entry))
                    })
                    .unwrap_or(entry),
                ),
            })
            .filter(|entry| entry.level > 0)
            .collect(),
        _ => Vec::new(),
    };
    levels.sort_by_key(|entry| entry.level);
    TeamPerks {
        level: first_num(&[raw.get("level"), supercharge.get("level")]).unwrap_or(0.0) as i64,
        wings: first_num(&[
            raw.get("wings"),
            raw.get("count"),
            raw.get("supercharges"),
            supercharge.get("count"),
        ])
        .unwrap_or(0.0) as i64,
        limits: read_team_limits(or_else(raw.get("limits"), || Some(raw)).unwrap_or(raw)),
        levels: if levels.is_empty() {
            TEAM_LEVELS
                .iter()
                .map(|entry| TeamLevelInfo {
                    level: entry.level,
                    wings: entry.wings,
                    limits: PartialTeamLimits::from_full(team_level_limits(entry.level)),
                })
                .collect()
        } else {
            levels
        },
        mine: first_num(&[raw.get("mine"), raw.get("my_wings")]),
        server_level: num(raw.get("server_level")).filter(|n| *n != 0.0),
    }
}

/// Whether a team's level comes from its home server (the server's level reaches the team's)
pub fn level_from_home(perks: Option<&TeamPerks>) -> bool {
    perks.is_some_and(|p| p.level != 0 && p.server_level.unwrap_or(0.0) >= p.level as f64)
}

/// The next level and the Wings it needs (`None` at the top)
pub fn next_team_level(perks: &TeamPerks) -> Option<&TeamLevelInfo> {
    perks.levels.iter().find(|entry| entry.wings > perks.wings)
}

// ------------------------------------------------------------------ answers

/// A list, whether the server sends it bare or inside an object under one of `keys`
pub fn list_of<'a>(answer: &'a Value, keys: &[&str]) -> &'a [Value] {
    if let Value::Array(items) = answer {
        return items;
    }
    for key in keys {
        if let Some(Value::Array(items)) = answer.get(*key) {
            return items;
        }
    }
    &[]
}

fn trophy_of(value: &Value) -> TeamTrophy {
    TeamTrophy {
        tournament: str_of(value.get("tournament")).unwrap_or("").into(),
        server: str_of(value.get("server")).unwrap_or("").into(),
        placed: num(value.get("placed")).unwrap_or(0.0) as i64,
        at: value.get("at").cloned().unwrap_or(Value::Null),
        tournament_name: str_of(value.get("tournament_name")).map(Into::into),
        server_name: str_of(value.get("server_name")).map(Into::into),
    }
}

/// Every field a team should have, so a page never reads a missing one (`teamOf`)
pub fn team_of(answer: &Value) -> Team {
    let inner = answer
        .get("team")
        .filter(|t| t.is_object() && t.get("_id").is_some());
    let team = inner.unwrap_or(answer);
    let mut rest = obj(Some(team));
    for key in [
        "_id",
        "name",
        "tag",
        "games",
        "languages",
        "captain",
        "recruiting",
        "record",
        "trophies",
    ] {
        rest.remove(key);
    }
    let recruiting = obj(team.get("recruiting"));
    let record = obj(team.get("record"));
    let rec = |key: &str| num(record.get(key)).unwrap_or(0.0) as i64;
    Team {
        id: str_of(team.get("_id")).unwrap_or("").into(),
        name: str_of(team.get("name")).unwrap_or("").into(),
        tag: str_of(team.get("tag")).unwrap_or("").into(),
        games: strings(team.get("games")),
        languages: strings(team.get("languages")),
        captain: str_of(team.get("captain")).unwrap_or("").into(),
        recruiting: TeamRecruiting {
            open: recruiting.get("open").is_some_and(truthy),
            games: strings(recruiting.get("games")),
            note: str_of(recruiting.get("note")).map(Into::into),
            questions: strings(recruiting.get("questions")),
        },
        record: TeamRecord {
            tournaments: rec("tournaments"),
            wins: rec("wins"),
            matches_won: rec("matches_won"),
            matches_lost: rec("matches_lost"),
        },
        trophies: match team.get("trophies") {
            Some(Value::Array(items)) => items.iter().map(trophy_of).collect(),
            _ => Vec::new(),
        },
        rest,
    }
}

/// A member row, whether the id is `{team, user}` or the fields are flat
pub fn member_of(answer: &Value, team: &str) -> TeamMember {
    let id = answer.get("_id");
    let id_obj = id.filter(|v| v.is_object());
    let user = id_obj
        .and_then(|i| str_of(i.get("user")))
        .filter(|u| !u.is_empty())
        .or_else(|| str_of(answer.get("user")))
        .or_else(|| str_of(id))
        .unwrap_or("");
    let team_id = id_obj
        .and_then(|i| str_of(i.get("team")))
        .filter(|t| !t.is_empty())
        .or_else(|| str_of(answer.get("team")).filter(|t| !t.is_empty()))
        .unwrap_or(team);
    TeamMember {
        id: TeamMemberId {
            team: team_id.into(),
            user: user.into(),
        },
        role: str_of(answer.get("role")).unwrap_or("Member").into(),
        joined_at: answer.get("joined_at").filter(|v| !v.is_null()).cloned(),
    }
}

/// `?k=v&…` of the values that are set (`query` in the web)
pub fn query(params: &[(&str, Option<&str>)]) -> String {
    let parts: Vec<String> = params
        .iter()
        .filter_map(|(k, v)| {
            v.filter(|v| !v.is_empty())
                .map(|v| format!("{}={}", enc(k), enc(v)))
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

/// Users an answer carries along (`keepUsers`): the app keeps them like any user
pub fn users_in_answer(answer: &Value) -> Vec<&Value> {
    list_of(answer, &["users"])
        .iter()
        .filter(|u| str_of(u.get("_id")).is_some())
        .collect()
}

/// What the app says when you answered a request here (TeamInviteNotices): the page hears
/// `{ id, status }` without waiting for the gateway
pub const TEAM_REQUEST_ANSWERED: &str = "zrzur:team-request-answered";

fn request_of(raw: &Value, teams: &[Team]) -> TeamRequest {
    let team_raw = raw.get("team");
    let team_obj = team_raw.filter(|t| t.is_object()).map(team_of);
    let team_id = match &team_obj {
        Some(t) => t.id.clone(),
        None => str_of(team_raw).unwrap_or("").into(),
    };
    let team_info = match raw.get("team_info").filter(|t| !t.is_null()) {
        Some(info) => Some(team_of(info)),
        None => team_obj.or_else(|| teams.iter().find(|t| t.id == team_id).cloned()),
    };
    TeamRequest {
        id: str_of(raw.get("_id")).unwrap_or("").into(),
        team: team_id,
        user: str_of(raw.get("user")).unwrap_or("").into(),
        kind: str_of(raw.get("kind")).unwrap_or("").into(),
        by: str_of(raw.get("by")).unwrap_or("").into(),
        message: str_of(raw.get("message")).map(Into::into),
        answers: strings(raw.get("answers")),
        status: str_of(raw.get("status")).unwrap_or("").into(),
        reason: str_of(raw.get("reason")).map(Into::into),
        created_at: raw.get("created_at").filter(|v| !v.is_null()).cloned(),
        expires_at: raw.get("expires_at").filter(|v| !v.is_null()).cloned(),
        team_info,
    }
}

/// Every route of the feature (`teamApi`): request builders and answer readers
pub mod api {
    use super::*;

    fn one(team: &str) -> String {
        format!("/teams/{}", enc(team))
    }

    /// `create`, first call: `POST /teams` with the name, tag, logo and what it plays (the body
    /// without `recruiting`, `banner`, `tag_colour`, `tag_badge`, `remove`)
    pub fn create_first(body: &Value) -> ApiRequest {
        let mut first = obj(Some(body));
        for key in ["recruiting", "banner", "tag_colour", "tag_badge", "remove"] {
            first.remove(key);
        }
        ApiRequest::new(Method::Post, "/teams", Some(Value::Object(first)))
    }

    /// `create`, second call when needed: `PATCH /teams/:id` with the rest (the paid looks and
    /// recruiting). `team_id` from [`team_of`] of the first answer.
    pub fn create_rest(team_id: &str, body: &Value) -> Option<ApiRequest> {
        let mut rest = Map::new();
        for key in ["recruiting", "banner", "tag_colour", "tag_badge"] {
            if let Some(value) = body.get(key).filter(|v| truthy(v)) {
                rest.insert(key.into(), value.clone());
            }
        }
        (!rest.is_empty())
            .then(|| ApiRequest::new(Method::Patch, one(team_id), Some(Value::Object(rest))))
    }

    /// `GET /teams/:id` (answer: [`team_of`], [`users_in_answer`])
    pub fn get(team: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, one(team), None)
    }

    /// `PATCH /teams/:id` (answer: [`team_of`])
    pub fn edit(team: &str, body: Value) -> ApiRequest {
        ApiRequest::new(Method::Patch, one(team), Some(body))
    }

    /// `GET /servers/:id/teams`: the teams whose home is a server (answer: [`read_teams`])
    pub fn of_server(server: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("/servers/{}/teams", enc(server)), None)
    }

    /// `[...]` or `{ teams: [...] }` → teams
    pub fn read_teams(answer: &Value) -> Vec<Team> {
        list_of(answer, &["teams"]).iter().map(team_of).collect()
    }

    /// `DELETE /teams/:id` `{ name }`: captain only; the team's name confirms it
    pub fn disband(team: &str, name: &str) -> ApiRequest {
        ApiRequest::new(Method::Delete, one(team), Some(json!({ "name": name })))
    }

    /// `GET /teams/:id/perks` (answer: [`read_team_perks`])
    pub fn perks(team: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("{}/perks", one(team)), None)
    }

    /// `GET /teams/:id/members` (answer: [`read_members`], [`users_in_answer`])
    pub fn members(team: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("{}/members", one(team)), None)
    }

    pub fn read_members(answer: &Value, team: &str) -> Vec<TeamMember> {
        list_of(answer, &["members"])
            .iter()
            .map(|row| member_of(row, team))
            .collect()
    }

    /// `PATCH /teams/:id/members/:user` `{ role }`
    pub fn set_role(team: &str, user: &str, role: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Patch,
            format!("{}/members/{}", one(team), enc(user)),
            Some(json!({ "role": role })),
        )
    }

    /// `DELETE /teams/:id/members/:user`: remove a member, or (your own id) leave
    pub fn remove(team: &str, user: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Delete,
            format!("{}/members/{}", one(team), enc(user)),
            None,
        )
    }

    /// `POST /teams/:id/captain` `{ user }`
    pub fn hand_over(team: &str, user: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Post,
            format!("{}/captain", one(team)),
            Some(json!({ "user": user })),
        )
    }

    /// `POST /teams/:id/invites` `{ user, message? }`
    pub fn invite(team: &str, user: &str, message: Option<&str>) -> ApiRequest {
        let mut body = json!({ "user": user });
        if let Some(message) = message.filter(|m| !m.is_empty()) {
            body["message"] = json!(message);
        }
        ApiRequest::new(Method::Post, format!("{}/invites", one(team)), Some(body))
    }

    /// `POST /teams/:id/apply` `{ message?, answers? }`
    pub fn apply(team: &str, body: Value) -> ApiRequest {
        ApiRequest::new(Method::Post, format!("{}/apply", one(team)), Some(body))
    }

    /// `GET /teams/:id/requests?status=` (answer: [`read_requests`], [`users_in_answer`])
    pub fn requests(team: &str, status: Option<&str>) -> ApiRequest {
        ApiRequest::new(
            Method::Get,
            format!("{}/requests{}", one(team), query(&[("status", status)])),
            None,
        )
    }

    /// The requests of `GET /teams/:id/requests` (as sent; `team` an id)
    pub fn read_requests(answer: &Value) -> Vec<TeamRequest> {
        list_of(answer, &["requests"])
            .iter()
            .map(|r| request_of(r, &[]))
            .collect()
    }

    /// `POST /teams/:id/requests/:request/accept`
    pub fn accept_request(team: &str, request: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Post,
            format!("{}/requests/{}/accept", one(team), enc(request)),
            None,
        )
    }

    /// `POST /teams/:id/requests/:request/refuse` `{ reason? }`
    pub fn refuse_request(team: &str, request: &str, reason: Option<&str>) -> ApiRequest {
        let body = match reason.filter(|r| !r.is_empty()) {
            Some(reason) => json!({ "reason": reason }),
            None => json!({}),
        };
        ApiRequest::new(
            Method::Post,
            format!("{}/requests/{}/refuse", one(team), enc(request)),
            Some(body),
        )
    }

    /// `GET /users/@me/team-requests` (core: `teams_my_requests`; answer: [`read_my_requests`])
    pub fn my_requests() -> ApiRequest {
        ApiRequest::new(Method::Get, "/users/@me/team-requests", None)
    }

    /// Invites to you and your own applications, each with its team when the answer has it
    pub fn read_my_requests(answer: &Value) -> Vec<TeamRequest> {
        let teams: Vec<Team> = list_of(answer, &["teams"]).iter().map(team_of).collect();
        list_of(answer, &["requests"])
            .iter()
            .map(|r| request_of(r, &teams))
            .collect()
    }

    /// `POST /team-requests/:id/accept` (core: `teams_accept_invite`); then tell the page
    /// `TEAM_REQUEST_ANSWERED { id, status: "Accepted" }`
    pub fn accept_invite(request: &str) -> (ApiRequest, &'static str) {
        (
            ApiRequest::new(
                Method::Post,
                format!("/team-requests/{}/accept", enc(request)),
                None,
            ),
            "Accepted",
        )
    }

    /// `POST /team-requests/:id/decline` (core: `teams_decline`); status `Refused`
    pub fn decline(request: &str) -> (ApiRequest, &'static str) {
        (
            ApiRequest::new(
                Method::Post,
                format!("/team-requests/{}/decline", enc(request)),
                None,
            ),
            "Refused",
        )
    }

    /// `DELETE /team-requests/:id` (core: `teams_withdraw`); status `Withdrawn`
    pub fn withdraw(request: &str) -> (ApiRequest, &'static str) {
        (
            ApiRequest::new(
                Method::Delete,
                format!("/team-requests/{}", enc(request)),
                None,
            ),
            "Withdrawn",
        )
    }

    /// `GET /users/:id/teams` (core: `teams_of_user`; answer: [`read_user_teams`])
    pub fn user_teams(user: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("/users/{}/teams", enc(user)), None)
    }

    /// A person's teams with their role in each
    pub fn read_user_teams(answer: &Value) -> Vec<UserTeam> {
        let roles: Vec<(String, String)> = list_of(answer, &["members", "memberships"])
            .iter()
            .map(|row| {
                let member = member_of(row, "");
                (member.id.team, member.role)
            })
            .collect();
        list_of(answer, &["teams"])
            .iter()
            .map(|row| {
                let team = team_of(row);
                let role = str_of(row.get("role"))
                    .map(str::to_string)
                    .or_else(|| {
                        roles
                            .iter()
                            .rev()
                            .find(|(t, _)| *t == team.id)
                            .map(|(_, r)| r.clone())
                    })
                    .unwrap_or_else(|| "Member".into());
                UserTeam { team, role }
            })
            .collect()
    }

    /// `GET /discover/teams?game=&region=&language=&after=` (core: `teams_discover`)
    pub fn discover(
        game: Option<&str>,
        region: Option<&str>,
        language: Option<&str>,
        after: Option<&str>,
    ) -> ApiRequest {
        ApiRequest::new(
            Method::Get,
            format!(
                "/discover/teams{}",
                query(&[
                    ("game", game),
                    ("region", region),
                    ("language", language),
                    ("after", after)
                ])
            ),
            None,
        )
    }

    /// `{ teams, next }`
    pub fn read_discover(answer: &Value) -> (Vec<Team>, Option<String>) {
        (
            read_teams(answer),
            str_of(answer.get("next")).map(Into::into),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(v: Value) -> TeamLimits {
        team_limits(Some(&v))
    }

    #[test]
    fn limits_follow_the_level() {
        assert_eq!(limits(json!({ "level": 0 })), free_team_limits());
        assert_eq!(limits(json!({ "level": 1 })), top_team_limits());
        assert_eq!(limits(json!({ "level": 3 })), top_team_limits());
        assert_eq!(free_team_limits().members, 10);
        assert_eq!(top_team_limits().members, 50);
        let one = limits(json!({ "level": 1 }));
        assert!(one.banner && one.tag_colour && one.animated_logo && one.featured);
        assert_eq!((one.members, one.cocaptains, one.questions), (50, 5, 3));
        assert_eq!(
            TEAM_LEVELS.iter().map(|e| e.wings).collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(team_level_wings(1, TEAM_LEVELS), 2);
        assert_eq!(team_level_wings(3, TEAM_LEVELS), 2);
    }

    #[test]
    fn limits_read_the_servers_perks() {
        assert!(limits(json!({ "perks": { "level": 0, "team_banner": true } })).banner);
        assert!(
            !limits(json!({ "perks": { "level": 3, "limits": { "team_banner": false } } })).banner
        );
        assert!(team_limits(None).banner);
        assert_eq!(limits(json!({ "plus": true })), top_team_limits());
        assert_eq!(
            limits(json!({ "plus": false, "limits": { "members": 12 } })).members,
            12
        );
    }

    #[test]
    fn unlock_levels() {
        assert_eq!(unlock_level(TeamFeature::TagColour, None), 1);
        assert_eq!(unlock_level(TeamFeature::Banner, None), 1);
        assert_eq!(unlock_level(TeamFeature::Featured, None), 1);
        let levels = vec![
            TeamLevelInfo {
                level: 2,
                wings: 0,
                limits: PartialTeamLimits {
                    banner: Some(LimitValue::Bool(true)),
                    ..Default::default()
                },
            },
            TeamLevelInfo {
                level: 1,
                wings: 0,
                limits: PartialTeamLimits {
                    banner: Some(LimitValue::Bool(true)),
                    ..Default::default()
                },
            },
        ];
        assert_eq!(unlock_level(TeamFeature::Banner, Some(&levels)), 1);
    }

    #[test]
    fn tags() {
        for tag in ["ZRZ", "AB", "A1B2", "زرز", "ف1"] {
            assert!(tag_pattern_matches(tag), "{tag}");
        }
        for tag in ["A", "ABCDE", "ab", "A B", "Z-R"] {
            assert!(!tag_pattern_matches(tag), "{tag}");
        }
        assert_eq!(normalise_tag(" zr z "), "ZRZ");
    }

    #[test]
    fn drafts() {
        let games = vec!["FC".to_string()];
        assert!(team_draft_problems("Falcons", "FLC", "", &games, &[]).is_empty());
        let six: Vec<String> = (1..=6).map(|i| i.to_string()).collect();
        let problems = team_draft_problems("F", "F", &"x".repeat(501), &six, &["q".repeat(101)]);
        assert_eq!(
            serde_json::to_value(problems).unwrap(),
            json!({
                "name": "name_length",
                "tag": "tag_format",
                "description": "description_length",
                "games": "games_count",
                "questions": "question_length",
            })
        );
    }

    #[test]
    fn roles() {
        assert!(can_recruit(Some("Captain")));
        assert!(can_recruit(Some("CoCaptain")));
        assert!(!can_recruit(Some("Member")));
        assert!(can_remove(Some("CoCaptain"), Some("Member")));
        assert!(!can_remove(Some("CoCaptain"), Some("CoCaptain")));
        assert!(!can_remove(Some("CoCaptain"), Some("Captain")));
        assert!(can_remove(Some("Captain"), Some("CoCaptain")));
        assert!(!can_remove(Some("Member"), Some("Member")));
        let rows = vec![
            json!({ "id": "m2", "role": "Member", "joined_at": 5 }),
            json!({ "id": "c", "role": "CoCaptain", "joined_at": 9 }),
            json!({ "id": "m1", "role": "Member", "joined_at": 2 }),
            json!({ "id": "cap", "role": "Captain", "joined_at": 7 }),
        ];
        let sorted = sort_members(
            &rows,
            |r| r["role"].as_str().unwrap(),
            |r| r.get("joined_at"),
        );
        let ids: Vec<&str> = sorted.iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["cap", "c", "m1", "m2"]);
        assert_eq!(parse_iso_ms("1970-01-02T00:00:01.500Z"), 86_401_500.0);
    }

    #[test]
    fn answers() {
        let team = team_of(&json!({ "team": { "_id": "T", "name": "N", "tag": "TG" } }));
        assert_eq!(team.id, "T");
        assert!(team.games.is_empty());
        assert_eq!(
            serde_json::to_value(&team.recruiting).unwrap(),
            json!({ "open": false, "games": [], "questions": [] })
        );
        assert_eq!(team.record.wins, 0);
        assert!(team.trophies.is_empty());
        let member = member_of(
            &json!({ "_id": { "team": "T", "user": "U" }, "role": "CoCaptain" }),
            "X",
        );
        assert_eq!(
            member,
            TeamMember {
                id: TeamMemberId {
                    team: "T".into(),
                    user: "U".into()
                },
                role: "CoCaptain".into(),
                joined_at: None
            }
        );
        assert_eq!(
            member_of(&json!({ "user": "U", "role": "Member" }), "T").id,
            TeamMemberId {
                team: "T".into(),
                user: "U".into()
            }
        );
    }

    #[test]
    fn logo_size() {
        assert_eq!(
            limits(json!({ "perks": { "team_logo_size": 2_500_000 } })).logo_size,
            Some(2_500_000)
        );
        assert_eq!(
            logo_limit(Some(&json!({ "perks": { "team_logo_size": 1_048_576 } }))),
            Some(1_048_576)
        );
        assert_eq!(
            logo_limit(Some(
                &json!({ "perks": { "level": 3, "team_logo_size": 0 } })
            )),
            None
        );
        assert_eq!(FREE_LOGO_SIZE, 1_048_576);
        assert_eq!(logo_limit(None), Some(FREE_LOGO_SIZE));
        assert_eq!(logo_limit(Some(&json!({ "plus": false }))), None);
        assert!(logo_too_large(1_048_577, Some(1_048_576)));
        assert!(!logo_too_large(1_048_576, Some(1_048_576)));
        assert!(!logo_too_large(9_000_000_000, None));
        assert_eq!(size_label(1_048_576, Some("en")), "1 MB");
        assert_eq!(size_label(2_500_000, Some("en")), "2.5 MB");
        assert_eq!(size_label(2_500_000, Some("de")), "2,5 MB");
        assert_eq!(size_label(2_000_000, Some("ar")), "2 MB");
        assert_eq!(size_label(512_000, Some("en")), "512 KB");
        assert_eq!(
            logo_refusal(
                &json!({ "type": "TeamLogoTooLarge", "max": 1_048_576, "plus_max": 2_500_000 })
            ),
            Some(LogoRefusal {
                max: Some(1_048_576.0),
                higher_max: Some(2_500_000.0),
                level: None
            })
        );
        assert_eq!(
            logo_refusal(
                &json!({ "type": "TeamLogoTooLarge", "max": 5, "level_max": 9, "level": 2 })
            ),
            Some(LogoRefusal {
                max: Some(5.0),
                higher_max: Some(9.0),
                level: Some(2.0)
            })
        );
        assert_eq!(
            logo_refusal(&json!({ "type": "TeamLogoTooLarge", "max": 5 })),
            Some(LogoRefusal {
                max: Some(5.0),
                higher_max: None,
                level: None
            })
        );
        assert_eq!(logo_refusal(&json!({ "type": "PlusRequired" })), None);
    }

    #[test]
    fn team_wings() {
        let perks = read_team_perks(&json!({
            "level": 1, "wings": 3,
            "limits": { "team_animated_logo": true, "team_banner": false },
            "levels": [
                { "level": 2, "wings": 7, "limits": { "team_banner": true } },
                { "level": 1, "wings": 2, "limits": { "team_tag": true } },
            ],
        }));
        assert_eq!(perks.level, 1);
        assert_eq!(perks.wings, 3);
        assert_eq!(perks.limits.animated_logo, Some(LimitValue::Bool(true)));
        assert_eq!(perks.limits.banner, Some(LimitValue::Bool(false)));
        assert_eq!(
            perks.levels.iter().map(|e| e.level).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(next_team_level(&perks).map(|e| e.level), Some(2));

        let perks = read_team_perks(&json!({ "supercharge": { "count": 14, "level": 3 } }));
        assert_eq!(perks.wings, 14);
        assert_eq!(
            perks.levels.iter().map(|e| e.wings).collect::<Vec<_>>(),
            vec![2]
        );
        assert!(next_team_level(&perks).is_none());
        let one = read_team_perks(&json!({ "level": 0, "wings": 1 }));
        let next = next_team_level(&one).unwrap();
        assert_eq!((next.level, next.wings), (1, 2));
        assert!(!level_from_home(Some(&one)));
        let home = read_team_perks(&json!({ "level": 1, "server_level": 2 }));
        assert!(level_from_home(Some(&home)));
    }

    #[test]
    fn looks() {
        assert_eq!(
            team_colour(Some("T"), None, Some("#112233"), true),
            "#112233"
        );
        assert_ne!(
            team_colour(Some("T"), None, Some("#112233"), false),
            "#112233"
        );
        assert_eq!(
            team_colour(Some("T"), None, None, true),
            team_colour(Some("T"), None, None, true)
        );
        assert_eq!(team_monogram("night owls"), "NO");
        assert_eq!(team_monogram("Zrzur"), "Z");
        assert_eq!(team_monogram("صقور الشمال R4"), "ص\u{200C}ش");
        assert_eq!(team_monogram("  "), "?");

        let page =
            json!({ "_id": "T", "name": "صقور الشمال R4", "tag_colour": "#C0392B", "level": 2 });
        assert_eq!(team_look(&page, None), team_look(&page, Some(true)));
        assert_eq!(team_look(&page, None).colour, "#C0392B");
        let mut low = page.clone();
        low["level"] = json!(0);
        assert_eq!(
            team_look(&low, None).colour,
            team_colour(Some("T"), None, None, false)
        );
        assert_eq!(
            team_look(
                &json!({ "_id": "T", "name": "x", "tag_colour": "#112233" }),
                None
            )
            .colour,
            "#112233"
        );

        assert_eq!(team_badge_of(Some("crown")), "crown");
        assert_eq!(team_badge_of(Some("nope")), "shield");
        assert_eq!(team_badge_of(None), "shield");
    }

    #[test]
    fn crests() {
        let crest = crest_of(Some(
            &json!({ "shape": "nope", "symbol": "saker", "colour": "teal", "accent": "x" }),
        ))
        .unwrap();
        assert_eq!(crest.shape, "shield");
        assert_eq!(crest.figure, Some("saker"));
        assert_eq!(crest.colour, "teal");
        assert_eq!(crest.accent, None);
        let crest = crest_of(Some(
            &json!({ "shape": "round", "symbol": "wolf", "colour": "teal" }),
        ))
        .unwrap();
        assert_eq!((crest.symbol, crest.figure), ("wolf", None));
        assert!(crest_of(None).is_none());
    }

    #[test]
    fn routes() {
        let body = json!({ "name": "N", "tag": "TG", "banner": "B", "recruiting": { "open": true }, "remove": ["Logo"] });
        assert_eq!(
            api::create_first(&body).body,
            Some(json!({ "name": "N", "tag": "TG" }))
        );
        let rest = api::create_rest("T", &body).unwrap();
        assert_eq!(rest.path, "/teams/T");
        assert_eq!(
            rest.body,
            Some(json!({ "banner": "B", "recruiting": { "open": true } }))
        );
        assert!(api::create_rest("T", &json!({ "name": "N" })).is_none());
        assert_eq!(
            api::requests("T", Some("Pending")).path,
            "/teams/T/requests?status=Pending"
        );
        assert_eq!(api::requests("T", None).path, "/teams/T/requests");
        assert_eq!(api::refuse_request("T", "R", None).body, Some(json!({})));
        assert_eq!(
            api::invite("T", "U", Some("hi")).body,
            Some(json!({ "user": "U", "message": "hi" }))
        );
        assert_eq!(
            api::discover(Some("FC 26"), None, Some("ar"), None).path,
            "/discover/teams?game=FC%2026&language=ar"
        );
        let mine = api::read_my_requests(&json!({
            "requests": [
                { "_id": "R1", "team": "T1", "status": "Pending" },
                { "_id": "R2", "team": { "_id": "T2", "name": "two" } },
            ],
            "teams": [{ "_id": "T1", "name": "one" }],
        }));
        assert_eq!(mine[0].team_info.as_ref().unwrap().name, "one");
        assert_eq!(mine[1].team, "T2");
        assert_eq!(mine[1].team_info.as_ref().unwrap().name, "two");
        let teams = api::read_user_teams(&json!({
            "teams": [{ "_id": "T1" }, { "_id": "T2", "role": "Captain" }],
            "members": [{ "_id": { "team": "T1", "user": "U" }, "role": "CoCaptain" }],
        }));
        assert_eq!(teams[0].role, "CoCaptain");
        assert_eq!(teams[1].role, "Captain");
    }
}

//! Profile badges (`profiles/badges/*`: catalog, `BadgeGlyph`, `BadgeMark`,
//! `useBadgeText`). The art is the web's version 2 (`badgeArt.ts`), copied
//! into `assets/badges/` as 48 px SVGs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyElement, Image, ImageFormat, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, img, px};
use zrzur_core::models as v0;
use zrzur_i18n::t;

/// (id, bit, priority, retired). `BADGES` of `catalog.ts`.
const BADGES: &[(&str, u32, u32, bool)] = &[
    ("founder", 16, 5, false),
    ("staff", 262144, 10, false),
    ("developer", 1, 20, false),
    ("platform_moderator", 32, 25, false),
    ("partner", 524288, 30, false),
    ("super_creator", 8192, 40, false),
    ("content_creator", 268435456, 44, false),
    ("creator", 4096, 45, false),
    ("verified_server_owner", 16777216, 46, true),
    ("verified_bot_developer", 33554432, 47, false),
    ("elite_bug_hunter", 32768, 50, false),
    ("community_helper", 134217728, 52, false),
    ("bug_hunter", 16384, 55, false),
    ("big_community", 8388608, 57, false),
    ("community_builder", 4194304, 58, false),
    ("beta_tester", 65536, 60, false),
    ("beta_veteran", 131072, 65, false),
    ("plus", 2048, 70, false),
    ("early_supporter", 4, 75, false),
    ("early_adopter", 256, 80, false),
    ("translator", 2, 90, true),
    ("responsible_disclosure", 8, 91, true),
    ("supporter", 64, 92, true),
    ("reserved_1", 512, 94, true),
    ("reserved_2", 1024, 95, true),
];

const ONE_YEAR: u32 = 1048576;
const THREE_YEARS: u32 = 2097152;
const MAX_YEARS: i64 = 10;

macro_rules! art {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_str!(concat!("../../../assets/badges/", $id, ".svg")))),*]
    };
}

const ART: &[(&str, &str)] = art!(
    "beta_tester", "beta_veteran", "big_community", "bot_verified", "bug_hunter", "community_builder",
    "community_helper", "content_creator", "creator", "developer", "early_adopter", "early_supporter",
    "elite_bug_hunter", "founder", "one_year", "partner", "platform_moderator", "plus", "reserved_1",
    "reserved_2", "responsible_disclosure", "server_official", "server_owner", "server_verified", "staff",
    "super_creator", "supporter", "three_years", "translator", "verified_bot_developer",
    "verified_server_owner", "years_10", "years_2", "years_4", "years_5", "years_6", "years_7", "years_8",
    "years_9",
);

/// Full calendar years since `created_ms` (UTC; `fullYears`).
fn full_years(created_ms: i64, now_ms: i64) -> i64 {
    use chrono::{Datelike, TimeZone, Timelike, Utc};
    if now_ms <= created_ms {
        return 0;
    }
    let (Some(made), Some(now)) = (Utc.timestamp_millis_opt(created_ms).single(), Utc.timestamp_millis_opt(now_ms).single()) else {
        return 0;
    };
    let mut years = (now.year() - made.year()) as i64;
    let leap = |y: i32| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mut day = made.day();
    if made.month() == 2 && day == 29 && !leap(now.year()) {
        day = 28;
    }
    let before = now.month() < made.month()
        || (now.month() == made.month() && (now.day() < day || (now.day() == day && now.num_seconds_from_midnight() < made.num_seconds_from_midnight())));
    if before {
        years -= 1;
    }
    years.max(0)
}

/// `anniversaryYears` then `anniversaryBadge`.
fn anniversary(bits: u32, created_ms: Option<i64>) -> Option<String> {
    if bits & ONE_YEAR == 0 {
        return None;
    }
    let three = bits & THREE_YEARS != 0;
    let counted = created_ms.map(|c| full_years(c, chrono::Utc::now().timestamp_millis())).unwrap_or(0);
    let (low, high) = if three { (3, MAX_YEARS) } else { (1, 2) };
    let years = counted.max(low).min(high);
    Some(match years {
        1 => "one_year".into(),
        3 => "three_years".into(),
        n => format!("years_{n}"),
    })
}

/// `profileBadgeIds`: a person's badges, most important first; bots none.
pub fn badge_ids(user: &v0::User) -> Vec<String> {
    if user.bot.is_some() {
        return vec![];
    }
    let created = Some(crate::ui::time::ulid_ms(&user.id)).filter(|ms| *ms > 0);
    let mut list: Vec<(u32, String)> =
        BADGES.iter().filter(|(_, bit, ..)| user.badges & bit != 0).map(|(id, _, prio, _)| (*prio, (*id).to_owned())).collect();
    if let Some(id) = anniversary(user.badges, created) {
        list.push((if id == "one_year" { 83 } else { 82 }, id));
    }
    list.sort_by_key(|(p, _)| *p);
    list.into_iter().map(|(_, id)| id).collect()
}

/// `useBadgeText`: the badge's name and one line about it.
pub fn text(id: &str) -> (String, String) {
    let (n, d) = match id {
        "founder" => ("Zrzur Founder", "Founded Zrzur."),
        "staff" => ("Zrzur Staff", "A member of the official Zrzur team. Server moderators don't get this badge."),
        "developer" => ("Zrzur Developer", "Builds Zrzur itself."),
        "platform_moderator" => ("Platform Moderator", "Keeps Zrzur safe for everyone."),
        "partner" => ("Zrzur Partner", "An established community with long-term activity, quality and responsible moderation."),
        "super_creator" => ("Super Creator", "An outstanding Zrzur Designs creator, chosen by the team."),
        "creator" => ("Creator", "Designs and publishes profile designs in Zrzur Designs."),
        "content_creator" => (
            "Content Creator",
            "Awarded to established creators of original, high-quality content who meet Zrzur's verification and quality standards.",
        ),
        "elite_bug_hunter" => ("Elite Bug Hunter", "Exceptional bug and security contributions, recognised by the team."),
        "bug_hunter" => ("Bug Hunter", "Found a real bug that the Zrzur team verified."),
        "beta_tester" => ("Beta Tester", "Tries Zrzur features before everyone else."),
        "beta_veteran" => ("Beta Veteran", "Completed a Zrzur beta cycle with real contributions."),
        "plus" => ("Zrzur Feather", "Supports Zrzur with an active Feather subscription."),
        "early_supporter" => ("Early Supporter", "Supported Zrzur in its early days."),
        "early_adopter" => ("Early Adopter", "Joined Zrzur in its first days."),
        "one_year" => ("One Year on Zrzur", "Has been on Zrzur for a year."),
        "years_2" => ("Two Years on Zrzur", "Has been on Zrzur for two years."),
        "three_years" => ("Three Years on Zrzur", "Has been on Zrzur for three years."),
        "years_4" => ("Four Years on Zrzur", "Has been on Zrzur for four years."),
        "years_5" => ("Five Years on Zrzur", "Has been on Zrzur for five years."),
        "years_6" => ("Six Years on Zrzur", "Has been on Zrzur for six years."),
        "years_7" => ("Seven Years on Zrzur", "Has been on Zrzur for seven years."),
        "years_8" => ("Eight Years on Zrzur", "Has been on Zrzur for eight years."),
        "years_9" => ("Nine Years on Zrzur", "Has been on Zrzur for nine years."),
        "years_10" => ("Ten Years on Zrzur", "Has been on Zrzur for ten years."),
        "community_builder" => ("Community Builder", "Owns a server that reached 100 genuine human members."),
        "big_community" => ("Big Community", "Owns a server that reached 1,000 genuine human members."),
        "verified_server_owner" => ("Verified Server Owner", "Owns a server the Zrzur team verified."),
        "verified_bot_developer" => ("Verified Bot Developer", "Owns or develops a bot that passed Zrzur's verification review."),
        "community_helper" => ("Community Helper", "Helped people with support."),
        "translator" => ("Translator", "Helped translate Zrzur."),
        "responsible_disclosure" => ("Responsible Disclosure", "Reported a security issue responsibly."),
        "supporter" => ("Supporter", "Supported Zrzur."),
        "reserved_1" | "reserved_2" => ("Special badge", "A one-off badge."),
        "server_owner" => ("Server owner", "Owns this server."),
        "server_official" => ("Official Zrzur server", "Run by the Zrzur team."),
        "server_verified" => ("Verified server", "The Zrzur team confirmed who runs this server."),
        "bot_verified" => ("Verified bot", "The Zrzur team reviewed this bot."),
        other => return (other.to_owned(), String::new()),
    };
    (t(n).into_owned(), t(d).into_owned())
}

thread_local! {
    static PICTURES: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// The badge's picture (`BadgeGlyph`), cached.
pub fn picture(id: &str) -> Option<Arc<Image>> {
    let svg = ART.iter().find(|(n, _)| *n == id)?.1;
    Some(PICTURES.with(|p| {
        p.borrow_mut().entry(id.to_owned()).or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, svg.as_bytes().to_vec()))).clone()
    }))
}

/// `BadgeMark` in "press" mode: the picture, with its name and line as a
/// tooltip. Unknown ids draw nothing.
pub fn mark(id: &str, size: f32, key: &str) -> Option<AnyElement> {
    let pic = picture(id)?;
    let (name, line) = text(id);
    let tip: SharedString = if line.is_empty() { name.into() } else { format!("{name}\n{line}").into() };
    Some(
        div()
            .id(SharedString::from(format!("badge-{key}-{id}")))
            .size(px(size))
            .flex_shrink_0()
            .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .child(img(pic).size(px(size)))
            .into_any_element(),
    )
}

//! (lane pages) `tournaments/labels.tsx` (`useTournamentLabels`,
//! `entryToneOf`) and `regionNames.tsx`: every word a tournament page shows
//! for a status, a format, a part of the bracket or a time.

use chrono::{Datelike, Local};
use serde_json::Value;
use zrzur_i18n::{t, t_args, t_ctx};

use super::data::{self, Part, RoundName, at, s};

fn tf(key: &str, args: &[zrzur_i18n::Arg<'_>]) -> String {
    crate::ui::tf(key, args)
}

/// `entryToneOf`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Success,
    Warning,
    Danger,
    Quiet,
    Champion,
}

pub fn entry_tone_of(status: &str) -> Tone {
    match status {
        "Registered" | "CheckedIn" => Tone::Success,
        "Pending" | "Waitlisted" => Tone::Warning,
        "Disqualified" => Tone::Danger,
        _ => Tone::Quiet,
    }
}

pub fn format(value: &str) -> String {
    match value {
        "SingleElimination" => t("Single elimination").into_owned(),
        "DoubleElimination" => t("Double elimination").into_owned(),
        "RoundRobin" => t("League (round robin)").into_owned(),
        "GroupsKnockout" => t("Groups, then knockout").into_owned(),
        other => other.to_owned(),
    }
}

/// `useRegionName`
pub fn region(value: &str) -> String {
    let key = match value {
        "All" => "All regions",
        "Europe" => "Europe",
        "NorthAmerica" => "North America",
        "SouthAmerica" => "South America",
        "Mena" => "Middle East & North Africa",
        "Africa" => "Africa",
        "Asia" => "Asia",
        "Oceania" => "Oceania",
        "Gulf" => "Gulf",
        "Levant" => "Levant",
        "Egypt" => "Egypt",
        "Maghreb" => "Maghreb",
        other => return other.to_owned(),
    };
    t_ctx("world region", key).into_owned()
}

pub fn status(value: &str) -> String {
    match value {
        "Draft" => t_ctx("tournament status", "Draft").into_owned(),
        "Registration" => t("Registration open").into_owned(),
        "CheckIn" => t("Check-in").into_owned(),
        "Running" => t_ctx("tournament status", "Live").into_owned(),
        "Finished" => t_ctx("tournament status", "Finished").into_owned(),
        "Cancelled" => t_ctx("tournament status", "Cancelled").into_owned(),
        other => other.to_owned(),
    }
}

pub fn participant_status(value: &str) -> String {
    let key = match value {
        "Pending" => "Waiting for approval",
        "Registered" => "Registered",
        "Waitlisted" => "On the waitlist",
        "CheckedIn" => "Checked in",
        "Eliminated" => "Eliminated",
        "Disqualified" => "Disqualified",
        "Withdrawn" => "Withdrawn",
        other => return other.to_owned(),
    };
    t_ctx("tournament entry", key).into_owned()
}

pub fn match_status(value: &str) -> String {
    let key = match value {
        "Pending" => "Waiting",
        "Ready" => "Ready",
        "Running" => "Playing",
        "Disputed" => "Disputed",
        "Done" => "Done",
        other => return other.to_owned(),
    };
    t_ctx("tournament match", key).into_owned()
}

pub fn decided(value: &str) -> String {
    match value {
        "Agreed" => t("Both sides agreed").into_owned(),
        "Referee" => t("Set by a referee").into_owned(),
        "NoShow" => t("No-show").into_owned(),
        "Bye" => t_ctx("tournament match", "Bye").into_owned(),
        "Disqualified" => t_ctx("tournament match", "Disqualification").into_owned(),
        other => other.to_owned(),
    }
}

pub fn part(p: Part) -> String {
    use data::Kind::*;
    match p.kind {
        Winners => t("Winners' bracket").into_owned(),
        Losers => t("Losers' bracket").into_owned(),
        GrandFinal => t("Grand final").into_owned(),
        League => t("League").into_owned(),
        Group => {
            let letter = char::from(b'A' + (p.index.rem_euclid(26)) as u8).to_string();
            t_args("Group {letter}", &[("letter", letter.into())])
        }
    }
}

pub fn round(r: RoundName) -> String {
    match r {
        RoundName::Final => t_ctx("tournament round", "Final").into_owned(),
        RoundName::Semi => t("Semi-finals").into_owned(),
        RoundName::Quarter => t("Quarter-finals").into_owned(),
        RoundName::Round(number) => t_args("Round {number}", &[("number", number.into())]),
    }
}

pub fn veto_action(value: &str) -> String {
    match value {
        "Ban" => t_ctx("map veto", "Banned").into_owned(),
        "Pick" => t_ctx("map veto", "Picked").into_owned(),
        "Decider" => t_ctx("map veto", "Decider").into_owned(),
        other => other.to_owned(),
    }
}

fn locale_fmt(ms: i64, pattern: &str) -> String {
    super::super::events::fmt(ms, pattern)
}

/// `when`: "Fri 20 Nov, 18:00" (with the year on request).
pub fn when(ms: Option<i64>, with_year: bool) -> String {
    let Some(ms) = ms else { return String::new() };
    let zh = zrzur_i18n::locale().code() == "zh-Hans";
    let pattern = match (zh, with_year) {
        (true, false) => "%-m月%-d日%a %H:%M",
        (true, true) => "%Y年%-m月%-d日%a %H:%M",
        (false, false) => "%a %-d %b, %H:%M",
        (false, true) => "%a %-d %b %Y, %H:%M",
    };
    // the time keeps together on one line
    locale_fmt(ms, pattern)
        .replace(", ", ",\u{a0}")
        .replace("، ", "،\u{a0}")
}

/// `day`: "Fri 20 Nov" (with the year when it is not this year).
pub fn day(ms: Option<i64>) -> String {
    let Some(ms) = ms else { return String::new() };
    let other_year = super::super::events::local(ms).year() != Local::now().year();
    let zh = zrzur_i18n::locale().code() == "zh-Hans";
    let pattern = match (zh, other_year) {
        (true, false) => "%-m月%-d日%a",
        (true, true) => "%Y年%-m月%-d日%a",
        (false, false) => "%a %-d %b",
        (false, true) => "%a %-d %b %Y",
    };
    locale_fmt(ms, pattern)
}

/// `time`: "18:00".
pub fn time(ms: Option<i64>) -> String {
    ms.map(|ms| locale_fmt(ms, "%H:%M")).unwrap_or_default()
}

/// `range`: registration from … to ….
pub fn range(from: Option<i64>, to: Option<i64>) -> String {
    match (from, to) {
        (Some(_), Some(_)) => format!("{} – {}", when(from, false), when(to, false)),
        _ => {
            let a = when(from, false);
            if a.is_empty() { when(to, false) } else { a }
        }
    }
}

/// `countdown`: "2 days 04:10" or "04:10:22".
pub fn countdown(ms: i64) -> String {
    let (days, ..) = data::countdown(ms);
    let clock = data::clock(ms);
    if days <= 0 {
        return clock;
    }
    t_args(
        "{days, plural, one {# day} other {# days}} {time}",
        &[("days", days.into()), ("time", clock.into())],
    )
}

/// `zone`: "Your time (CET)".
pub fn zone() -> String {
    let name = Local::now().format("%Z").to_string();
    let name = if name.is_empty() || name.starts_with('+') || name.starts_with('-') {
        Local::now().format("UTC%:z").to_string()
    } else {
        name
    };
    t_args("Your time ({name})", &[("name", name.into())])
}

pub fn number(v: i64) -> String {
    zrzur_i18n::current().format_number(v)
}

/// `entryStatus`: the words and tone of an entry's state.
pub fn entry_status(entry: &Value, tournament: &Value, own: bool) -> (String, Tone) {
    let status = s(entry, "status").unwrap_or_default();
    let team_size = data::n(tournament, "team_size");
    if let Some(c) = s(tournament, "champion")
        && c == data::id(entry)
    {
        return (t("Champion").into_owned(), Tone::Champion);
    }
    if status == "Pending" {
        let incomplete = team_size > 1 && (data::strs(entry, "members").len() as i64) < team_size;
        let approval = tournament
            .get("eligibility")
            .is_some_and(|e| data::b(e, "approval_required"));
        if incomplete && !approval {
            return (
                t_ctx("tournament entry", "Team not complete").into_owned(),
                Tone::Warning,
            );
        }
    }
    let t_status = data::status(tournament);
    if t_status == "Running" && matches!(status, "Registered" | "CheckedIn") {
        return (
            t_ctx("tournament entry", "Still in").into_owned(),
            Tone::Success,
        );
    }
    if t_status == "Finished" && matches!(status, "Registered" | "CheckedIn") {
        return (
            t_ctx("tournament entry", "Finished").into_owned(),
            Tone::Quiet,
        );
    }
    if own && status == "CheckedIn" {
        let label = if team_size > 1 {
            t_ctx("your team's tournament entry", "Checked in")
        } else {
            t_ctx("your tournament entry", "Checked in")
        };
        return (label.into_owned(), entry_tone_of(status));
    }
    (participant_status(status), entry_tone_of(status))
}

/// When a tournament starts, as the list card shows it.
pub fn starts(tournament: &Value) -> String {
    when(at(tournament, "starts_at"), false)
}

//! (lane pagesx) `src/interface/tournaments/TournamentSystemMessage.tsx`:
//! the words of a tournament system message (registration open, started, a
//! result, the champion, "your match is ready", check-in, called off, a new
//! start, waitlist moves, a referee needed, a reported result), the
//! tournament's name as its link. The models carry the fields, so nothing
//! is read again from the API (`readTournamentSystem`).

use std::ops::Range;

use gpui::{FontWeight, HighlightStyle};
use zrzur_core::models as v0;
use zrzur_i18n::RichNode;

use crate::theme::Palette;
use crate::ui::{arg, tf};

type Marks = Vec<(Range<usize>, HighlightStyle)>;

fn ms(ts: &impl serde::Serialize) -> Option<i64> {
    let v = serde_json::to_value(ts).ok()?;
    match v {
        serde_json::Value::String(s) => chrono::DateTime::parse_from_rfc3339(&s)
            .ok()
            .map(|d| d.timestamp_millis()),
        serde_json::Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

fn when(ts: &impl serde::Serialize) -> String {
    super::tournaments::labels::when(ms(ts), false)
}

/// The tournament this message is about, and the match if it names one
/// (where its links go).
pub fn target(m: &v0::SystemMessage) -> Option<(String, Option<String>)> {
    use v0::SystemMessage as S;
    Some(match m {
        S::TournamentMatchResult { id, match_id, .. }
        | S::TournamentMatchReady { id, match_id, .. }
        | S::TournamentMatchDisputed { id, match_id, .. }
        | S::TournamentResultReported { id, match_id, .. } => (id.clone(), Some(match_id.clone())),
        S::TournamentRegistrationOpen { id, .. }
        | S::TournamentStarted { id, .. }
        | S::TournamentChampion { id, .. }
        | S::TournamentCheckinOpen { id, .. }
        | S::TournamentCheckinReminder { id, .. }
        | S::TournamentCheckinMissed { id, .. }
        | S::TournamentCancelled { id, .. }
        | S::TournamentRescheduled { id, .. }
        | S::TournamentPromoted { id, .. }
        | S::TournamentWaitlisted { id, .. } => (id.clone(), None),
        _ => return None,
    })
}

/// The words with the marks: `<N>` parts strong (an anchor in the link
/// colour), the tournament's name in the link colour.
pub fn words(m: &v0::SystemMessage, p: &Palette) -> Option<(String, Marks)> {
    use v0::SystemMessage as S;
    let (message, name, anchors): (String, &str, &[usize]) = match m {
        S::TournamentRegistrationOpen { name, .. } => (
            tf(
                "Registration is open for {0}. Sign up now!",
                &[arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentStarted { name, .. } => (
            tf(
                "{0} has started. Good luck to everyone!",
                &[arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentMatchResult {
            name,
            winner_name,
            loser_name,
            score_winner,
            score_loser,
            ..
        } => (
            tf(
                "<0>{0}</0> beat <1>{1}</1> <2><3>{2}–{3}</3></2> in {4}.",
                &[
                    arg(winner_name.clone()),
                    arg(loser_name.clone()),
                    (*score_winner as u64).into(),
                    (*score_loser as u64).into(),
                    arg(name.clone()),
                ],
            ),
            name,
            &[2],
        ),
        S::TournamentChampion {
            name,
            champion_name,
            ..
        } => (
            tf(
                "<0>{0}</0> won {1}. Congratulations!",
                &[arg(champion_name.clone()), arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentMatchReady { name, .. } => (
            tf(
                "Your match in {0} is ready. <0>Open the match</0> and mark yourselves ready.",
                &[arg(name.clone())],
            ),
            name,
            &[0],
        ),
        S::TournamentCheckinOpen {
            name, closes_at, ..
        } => (
            tf(
                "Check-in for {0} is open until <0>{1}</0>. Check in on the tournament page to keep your place.",
                &[arg(name.clone()), arg(when(closes_at))],
            ),
            name,
            &[],
        ),
        S::TournamentCheckinReminder {
            name, closes_at, ..
        } => (
            tf(
                "Check-in for {0} closes soon (<0>{1}</0>). If you have not checked in yet, do it now or you lose your place.",
                &[arg(name.clone()), arg(when(closes_at))],
            ),
            name,
            &[],
        ),
        S::TournamentCheckinMissed { name, .. } => (
            tf(
                "{0} has started. Entries that did not check in lost their place.",
                &[arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentCancelled { name, reason, .. } => (
            tf(
                match reason.as_deref() {
                    Some("not_enough_participants") => {
                        "{0} was called off: not enough entries checked in."
                    }
                    Some("tournaments_turned_off") => {
                        "{0} was called off: tournaments were turned off in this server."
                    }
                    _ => "{0} was called off.",
                },
                &[arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentRescheduled {
            name,
            starts_at,
            checkin_minutes,
            ..
        } => (
            if *checkin_minutes > 0 {
                tf(
                    "{0} has a new start: <0>{1}</0>. Check-in opens {2} minutes before.",
                    &[
                        arg(name.clone()),
                        arg(when(starts_at)),
                        (*checkin_minutes as u64).into(),
                    ],
                )
            } else {
                tf(
                    "{0} has a new start: <0>{1}</0>.",
                    &[arg(name.clone()), arg(when(starts_at))],
                )
            },
            name,
            &[],
        ),
        S::TournamentPromoted { name, .. } => (
            tf(
                "Good news: you moved up from the waitlist and have a place in {0}.",
                &[arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentWaitlisted { name, .. } => (
            tf(
                "The places in {0} were reduced: you are on the waitlist again.",
                &[arg(name.clone())],
            ),
            name,
            &[],
        ),
        S::TournamentMatchDisputed { name, reason, .. } => (
            tf(
                match reason.as_str() {
                    "reports_differ" => {
                        "The two sides reported different results in a <0>match</0> in {0}. A referee is needed."
                    }
                    "no_result" => "A <0>match</0> in {0} has no result yet. A referee is needed.",
                    "both_absent" => {
                        "Neither side showed up for a <0>match</0> in {0}. A referee is needed."
                    }
                    _ => "A <0>match</0> in {0} needs a referee.",
                },
                &[arg(name.clone())],
            ),
            name,
            &[0],
        ),
        S::TournamentResultReported {
            name,
            score_a,
            score_b,
            ..
        } => (
            tf(
                "A result was reported in {0}: <0><1>{1}–{2}</1></0>. Open the match and report the same score to confirm it.",
                &[
                    arg(name.clone()),
                    (*score_a as u64).into(),
                    (*score_b as u64).into(),
                ],
            ),
            name,
            &[0],
        ),
        _ => return None,
    };
    let strong = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let link = HighlightStyle {
        color: Some(p.link),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let mut text = String::new();
    let mut marks: Marks = Vec::new();
    fn walk(
        nodes: &[RichNode],
        anchors: &[usize],
        strong: HighlightStyle,
        link: HighlightStyle,
        text: &mut String,
        marks: &mut Marks,
    ) {
        for n in nodes {
            match n {
                RichNode::Text(s) => text.push_str(s),
                RichNode::Element {
                    index, children, ..
                } => {
                    let start = text.len();
                    walk(children, anchors, strong, link, text, marks);
                    marks.push((
                        start..text.len(),
                        if anchors.contains(index) {
                            link
                        } else {
                            strong
                        },
                    ));
                }
            }
        }
    }
    walk(
        &zrzur_i18n::parse_rich(&message),
        anchors,
        strong,
        link,
        &mut text,
        &mut marks,
    );
    // the tournament's name, the link of every message (its last place in
    // the words: names of people come first)
    if !name.is_empty()
        && let Some(at) = text.rfind(name)
    {
        marks.retain(|(r, _)| r.end <= at || r.start >= at + name.len());
        marks.push((at..at + name.len(), link));
    }
    marks.sort_by_key(|(r, _)| (r.start, r.end));
    // nested parts with the same span (`<2><3>…</3></2>`): one mark, the link
    marks.dedup_by(|b, a| {
        if a.0 == b.0 {
            if b.1.color.is_some() {
                a.1 = b.1;
            }
            true
        } else {
            false
        }
    });
    Some((text, marks))
}

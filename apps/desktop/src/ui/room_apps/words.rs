//! The fixed words of an activity (its kind, its tags, a shop) in the
//! person's language. The server only knows the words; one this app does not
//! know is left out.

use zrzur_i18n::{t, t_args, t_ctx};

/// In the order the shelf shows them
pub const KINDS: [&str; 13] = [
    "drawing", "word", "puzzle", "quiz", "cards", "board", "action", "strategy", "sport", "music",
    "watching", "social", "other",
];
/// What there is beside the kinds
pub const MORE_TAGS: [&str; 12] = [
    "casual", "party", "teams", "versus", "co_op", "solo", "quick", "long", "creative", "learning",
    "story", "relaxing",
];
pub const MAX_TAGS: usize = 4;

/// Over a row of the shelf, and in the developer's list
pub fn kind(word: &str) -> Option<String> {
    let c = |s: &'static str| t_ctx("activity", s);
    Some(
        match word {
            "drawing" => c("Drawing"),
            "word" => c("Word games"),
            "puzzle" => c("Puzzles"),
            "quiz" => c("Quizzes"),
            "cards" => c("Card games"),
            "board" => c("Board games"),
            "action" => c("Action"),
            "strategy" => c("Strategy"),
            "sport" => c("Sport"),
            "music" => c("Music"),
            "watching" => c("Watching"),
            "social" => c("Social"),
            "other" => c("Something else"),
            _ => return None,
        }
        .into_owned(),
    )
}

pub fn tag(word: &str) -> Option<String> {
    let c = |s: &'static str| t_ctx("activity", s);
    Some(
        match word {
            "other" => return None,
            "casual" => c("Casual"),
            "party" => c("Party"),
            "teams" => c("Teams"),
            "versus" => c("Against each other"),
            "co_op" => c("With each other"),
            "solo" => c("Alone"),
            "quick" => c("Quick"),
            "long" => c("Long"),
            "creative" => c("Creative"),
            "learning" => c("Learning"),
            "story" => c("Story"),
            "relaxing" => c("Relaxing"),
            _ => return kind(word),
        }
        .into_owned(),
    )
}

pub fn tags(words: &[String]) -> Vec<String> {
    words.iter().filter_map(|w| tag(w)).take(MAX_TAGS).collect()
}

/// The button of an ad for something elsewhere: it says where it goes
pub fn view_on(shop: &str, host: &str) -> String {
    let place = match shop {
        "steam" => "Steam",
        "epic" => "Epic Games",
        "gog" => "GOG",
        "itch" => "itch.io",
        "playstation" => "PlayStation",
        "xbox" => "Xbox",
        "nintendo" => "Nintendo",
        "app_store" => "App Store",
        "google_play" => "Google Play",
        _ => host,
    };
    t_args("View on {0}", &[("0", place.to_owned().into())])
}

/// "2–12", beside the sign for people
pub fn people(min: Option<i32>, max: i32) -> String {
    let max = max.max(1);
    match min.unwrap_or(1).clamp(1, max) {
        n if n == max => max.to_string(),
        n => format!("{n}–{max}"),
    }
}

/// The page may say this in many words; the shelf only ever shows these
pub fn paid_by(advertiser: &str, payer: Option<&str>) -> String {
    match payer.filter(|p| !p.trim().is_empty() && *p != advertiser) {
        Some(p) => t_args(
            "Paid by {0}, for {1}",
            &[
                ("0", p.to_owned().into()),
                ("1", advertiser.to_owned().into()),
            ],
        ),
        None => t_args("Paid by {0}", &[("0", advertiser.to_owned().into())]),
    }
}

pub fn why_shown() -> String {
    t("Everyone sees the same ads, in turn. We do not choose them by your messages, servers, games or age; ads for people over 16 or 18 are only left out for younger people. We count how often an ad is seen and pressed, never by whom.").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_has_its_text_and_an_unknown_one_is_left_out() {
        for k in KINDS {
            assert!(kind(k).is_some(), "{k}");
            assert_eq!(tag(k).is_some(), k != "other", "{k}");
        }
        assert!(
            MORE_TAGS
                .iter()
                .all(|k| tag(k).is_some() && kind(k).is_none())
        );
        assert_eq!(
            (kind("space"), tag("space"), tag("other")),
            (None, None, None)
        );
        let l: Vec<String> = ["space", "party", "quick", "word", "solo", "long"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(tags(&l).len(), 4);
    }

    #[test]
    fn where_an_ad_goes_and_who_paid() {
        assert_eq!(view_on("steam", "x.example"), "View on Steam");
        assert_eq!(
            [
                view_on("website", "x.example"),
                view_on("mars", "x.example")
            ],
            ["View on x.example", "View on x.example"]
        );
        assert_eq!(paid_by("Nest Ltd", None), "Paid by Nest Ltd");
        assert_eq!(
            [
                paid_by("Nest Ltd", Some("Nest Ltd")),
                paid_by("Nest Ltd", Some(" "))
            ],
            ["Paid by Nest Ltd", "Paid by Nest Ltd"]
        );
        assert_eq!(
            paid_by("Nest Ltd", Some("Media Ltd")),
            "Paid by Media Ltd, for Nest Ltd"
        );
        assert_eq!(
            [
                people(Some(1), 12),
                people(None, 8),
                people(Some(2), 2),
                people(Some(9), 4)
            ],
            ["1–12", "1–8", "2", "4"]
        );
    }
}

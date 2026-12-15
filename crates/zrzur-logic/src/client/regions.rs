//! Port of `components/client/regions.ts`.
//!
//! Regions for teams and tournaments, the same list for both (the server's `TournamentRegion`).
//! World regions, with the Middle East and North Africa as one of them. The four finer Arab
//! regions came first: what was saved with them still reads and shows, and the server counts
//! them inside `Mena` when filtering.

/// What can be chosen, "All" first (`WorldRegion` values)
pub const REGION_CHOICES: &[&str] = &[
    "All",
    "Europe",
    "NorthAmerica",
    "SouthAmerica",
    "Mena",
    "Africa",
    "Asia",
    "Oceania",
];

/// Saved before the world regions; shown, no longer offered (`OlderRegion`)
pub const OLDER_REGIONS: &[&str] = &["Gulf", "Levant", "Egypt", "Maghreb"];

/// The choices for a form: the world regions, and the one already saved if it is an older one
/// (so the field still shows it)
pub fn region_choices(current: Option<&str>) -> Vec<String> {
    let mut list: Vec<String> = REGION_CHOICES.iter().map(|r| r.to_string()).collect();
    if let Some(current) = current.filter(|c| !c.is_empty()) {
        if !REGION_CHOICES.contains(&current) {
            list.push(current.to_string());
        }
    }
    list
}

/// Languages people can say they play in (codes; names come from Intl): the most spoken
/// languages of players around the world
pub const PLAY_LANGUAGES: &[&str] = &[
    "ar", "en", "es", "pt", "fr", "de", "it", "nl", "pl", "ru", "uk", "tr", "fa", "ur", "hi", "id",
    "vi", "th", "zh", "ja", "ko",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_an_older_saved_region() {
        assert_eq!(region_choices(None).len(), 8);
        assert_eq!(region_choices(Some("Mena")).len(), 8);
        assert_eq!(
            region_choices(Some("Levant")).last().map(String::as_str),
            Some("Levant")
        );
        assert_eq!(region_choices(Some("")).len(), 8);
    }
}

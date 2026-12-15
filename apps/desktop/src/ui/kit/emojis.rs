//! `components/ui/countryFlags.ts` and `emojis.ts`: which flags are
//! offered (the product country list; other flag symbols are not), and the
//! emoji table lookups (search by shorthand, shorthand to emoji) over
//! `ui::emoji_data::EMOJI`, which is generated from the same
//! `emojiMapping.json`.

use crate::ui::emoji_data::EMOJI;

const COUNTRIES: &str = "AD AE AF AG AL AM AO AR AT AU AZ BA BB BD BE BF BG BH BI BJ BN BO BR BS BT BW BY BZ CA CD CF CG CH CI CL CM CN CO CR CU CV CY CZ DE DJ DK DM DO DZ EC EE EG ER ES ET FI FJ FM FR GA GB GD GE GH GM GN GQ GR GT GW GY HN HR HT HU ID IE IN IQ IR IS IT JM JO JP KE KG KH KI KM KN KP KR KW KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MG MH MK ML MM MN MR MT MU MV MW MX MY MZ NA NE NG NI NL NO NP NR NZ OM PA PE PG PH PK PL PS PT PW PY QA RO RS RU RW SA SB SC SD SE SG SI SK SL SM SN SO SR SS ST SV SY SZ TD TG TH TJ TL TM TN TO TR TT TV TZ UA UG US UY UZ VA VC VE VN VU WS YE ZA ZM ZW";

/// `countryFlagCode`: the country code of a flag emoji that is offered.
pub fn country_flag_code(text: &str) -> Option<String> {
    let points: Vec<u32> = text.chars().map(|c| c as u32).collect();
    if points.len() != 2 || points.iter().any(|p| !(0x1f1e6..=0x1f1ff).contains(p)) {
        return None;
    }
    let code: String = points
        .iter()
        .map(|p| char::from_u32(p - 0x1f1e6 + 65).unwrap_or('?'))
        .collect();
    COUNTRIES.split(' ').any(|c| c == code).then_some(code)
}

/// `isOfferedEmoji`: every emoji except flags that are not offered.
pub fn is_offered_emoji(text: &str) -> bool {
    let points: Vec<u32> = text.chars().map(|c| c as u32).collect();
    let flag = points.iter().any(|p| (0x1f1e6..=0x1f1ff).contains(p))
        || points
            .first()
            .is_some_and(|p| [0x1f3c1, 0x1f3f3, 0x1f3f4, 0x1f38c, 0x1f6a9].contains(p));
    !flag || country_flag_code(text).is_some()
}

/// An emoji and its shorthands.
#[derive(Clone, Copy, Debug)]
pub struct EmojiDefinition {
    pub emoji: &'static str,
    pub shorthands: &'static str,
    pub category: u8,
}

fn offered() -> impl Iterator<Item = EmojiDefinition> {
    EMOJI
        .iter()
        .filter(|(e, ..)| is_offered_emoji(e))
        .map(|(emoji, shorthands, category)| EmojiDefinition {
            emoji,
            shorthands,
            category: *category,
        })
}

/// `searchEmoji`: emoji whose shorthands contain the query.
pub fn search_emoji(query: &str) -> Vec<EmojiDefinition> {
    let needle = query.trim().to_lowercase();
    let mut seen = std::collections::HashSet::new();
    offered()
        .filter(|d| seen.insert(d.emoji) && d.shorthands.to_lowercase().contains(&needle))
        .collect()
}

/// `getEmojiByShorthand`
pub fn get_emoji_by_shorthand(sh: &str) -> Option<EmojiDefinition> {
    offered()
        .filter(|d| d.shorthands.split(' ').any(|s| s == sh))
        .last()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(country_flag_code("🇦🇹").as_deref(), Some("AT"));
        assert_eq!(country_flag_code("🇮🇱"), None);
        assert!(!is_offered_emoji("🇮🇱"));
        assert!(!is_offered_emoji("🏳️"));
        assert!(is_offered_emoji("😀"));
    }
}

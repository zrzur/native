//! Port of `components/common/usernameRule.ts`: what a username may be, as
//! the server checks it (backend `User::validate_username`,
//! `crates/core/database/src/models/users/model.rs`): Latin letters, digits,
//! `_` and `.` (`USERNAME_CODEPOINT_REGEX`), 2..=32 characters, no two dots
//! in a row, and not a name kept for Zrzur. The display name is where any
//! script goes (owner, 2026-12-09: usernames in English letters only).
//! Bots keep the server's wider rule and are not checked here.

/// `USERNAME_PATTERN` (the input's `pattern` attribute)
pub const USERNAME_PATTERN: &str = "[A-Za-z0-9_.]+";

/// The most characters a username may have
pub const USERNAME_MAX: usize = 32;

/// `UsernameProblem`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsernameProblem {
    Short,
    Long,
    /// anything but Latin letters, digits, `_` and `.` (Arabic, spaces, `-`)
    Characters,
    Dots,
    /// a name the server keeps: admin, revolt, stoat, anything passing for
    /// Zrzur, invite links
    Reserved,
}

/// Backend `BLOCKED_USERNAMES`
const BLOCKED: &[&str] = &["admin", "revolt", "stoat", "zrzur"];

/// Backend `RESERVED_WORDS` (the Latin spellings: an allowed username has
/// no Arabic letters)
const RESERVED_WORDS: &[&str] = &["zrzur", "zarzour", "zarzur", "zarzoor", "zrzoor"];

/// Backend `BLOCKED_USERNAME_PATTERNS` the allowed characters can spell
const BLOCKED_PATTERNS: &[&str] = &[
    "discord.gg",
    "rvlt.gg",
    "guilded.gg",
    "stt.gg",
    "revolt.chat",
    "stoat.chat",
];

/// Backend `passes_for_official` for a name already in Latin letters:
/// lowercase, letters and digits only, leetspeak folded, with and without
/// doubled letters.
fn passes_for_zrzur(name: &str) -> bool {
    let squashed: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_lowercase() {
            '2' => 'z',
            'v' => 'u',
            '0' => 'o',
            c => c,
        })
        .collect();
    let mut single: Vec<char> = squashed.chars().collect();
    single.dedup();
    let single: String = single.into_iter().collect();
    RESERVED_WORDS
        .iter()
        .any(|w| squashed.contains(w) || single.contains(w))
}

/// The first thing wrong with a person's username (already trimmed), or
/// `Ok` when the server will take it (unless someone has it already).
pub fn username_ok(value: &str) -> Result<(), UsernameProblem> {
    if value.is_empty()
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return Err(UsernameProblem::Characters);
    }
    if value.contains("..") {
        return Err(UsernameProblem::Dots);
    }
    // ASCII only from here, so bytes are characters
    if value.len() < 2 {
        return Err(UsernameProblem::Short);
    }
    if value.len() > USERNAME_MAX {
        return Err(UsernameProblem::Long);
    }
    let lower = value.to_ascii_lowercase();
    if BLOCKED.contains(&lower.as_str())
        || passes_for_zrzur(value)
        || BLOCKED_PATTERNS.iter().any(|p| lower.contains(p))
    {
        return Err(UsernameProblem::Reserved);
    }
    Ok(())
}

/// `usernameProblem`: [`username_ok`] as an `Option`
pub fn username_problem(value: &str) -> Option<UsernameProblem> {
    username_ok(value).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_latin() {
        for name in [
            "layla",
            "Omar_99",
            "nour.alhuda",
            "x2",
            "_a",
            ".dot",
            "a.b.c",
        ] {
            assert_eq!(username_ok(name), Ok(()), "{name}");
        }
        assert_eq!(username_ok(&"a".repeat(32)), Ok(()));
    }

    #[test]
    fn refuses_arabic_and_mixed() {
        for name in [
            "ليلى",
            "أحمد",
            "Reemريم",
            "ahmed١",
            "Ꭺdmin",
            "ömer",
            "ｌａｙｌａ",
        ] {
            assert_eq!(
                username_ok(name),
                Err(UsernameProblem::Characters),
                "{name}"
            );
        }
    }

    #[test]
    fn refuses_spaces_and_signs() {
        for name in ["a b", " ab", "khaled-1", "a@b", "a#1234", "tab\tx"] {
            assert_eq!(
                username_ok(name),
                Err(UsernameProblem::Characters),
                "{name}"
            );
        }
    }

    #[test]
    fn dots_and_length() {
        assert_eq!(username_ok("nour..x"), Err(UsernameProblem::Dots));
        assert_eq!(username_ok(".."), Err(UsernameProblem::Dots));
        assert_eq!(username_ok("a"), Err(UsernameProblem::Short));
        assert_eq!(username_ok(""), Err(UsernameProblem::Characters));
        assert_eq!(username_ok(&"a".repeat(33)), Err(UsernameProblem::Long));
    }

    #[test]
    fn refuses_reserved_names() {
        for name in [
            "admin",
            "ADMIN",
            "revolt",
            "Stoat",
            "zrzur",
            "zrzur_team",
            "the.zrzur",
            "ZRZUR",
            "zzrrzzuurr",
            "2rzur",
            "zrzvr",
            "zarzour",
            "zarzoor_fan",
            "discord.gg",
            "my.stoat.chat",
        ] {
            assert_eq!(username_ok(name), Err(UsernameProblem::Reserved), "{name}");
        }
        // only the exact word is kept for these
        for name in ["admin2", "revolting", "stoats"] {
            assert_eq!(username_ok(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn problem_is_the_error() {
        assert_eq!(username_problem("layla"), None);
        assert_eq!(username_problem("ليلى"), Some(UsernameProblem::Characters));
    }
}

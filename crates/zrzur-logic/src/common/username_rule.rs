//! Port of `components/common/usernameRule.ts`: what a username may be, as
//! the server checks it (backend `USERNAME_CODEPOINT_REGEX`, 2..=32): Latin
//! letters, digits, `_` and `.`, no two dots in a row. The display name is
//! where any script goes (owner, 2026-12-09: no Arabic usernames).

/// `USERNAME_PATTERN` (the input's `pattern` attribute)
pub const USERNAME_PATTERN: &str = "[A-Za-z0-9_.]+";

/// `UsernameProblem`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsernameProblem {
    Short,
    Characters,
    Dots,
}

/// `usernameProblem`: the first thing wrong with a username (trimmed), if anything
pub fn username_problem(value: &str) -> Option<UsernameProblem> {
    if value.is_empty()
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return Some(UsernameProblem::Characters);
    }
    if value.contains("..") {
        return Some(UsernameProblem::Dots);
    }
    if value.len() < 2 {
        return Some(UsernameProblem::Short);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_latin() {
        for name in ["layla", "Omar_99", "nour.alhuda", "x2"] {
            assert_eq!(username_problem(name), None, "{name}");
        }
    }

    #[test]
    fn refuses_other_scripts() {
        for name in ["ليلى", "Reemريم", "a b", "khaled-1", "Ꭺdmin"] {
            assert_eq!(
                username_problem(name),
                Some(UsernameProblem::Characters),
                "{name}"
            );
        }
    }

    #[test]
    fn dots_and_short() {
        assert_eq!(username_problem("nour..x"), Some(UsernameProblem::Dots));
        assert_eq!(username_problem("a"), Some(UsernameProblem::Short));
        assert_eq!(username_problem(""), Some(UsernameProblem::Characters));
    }
}

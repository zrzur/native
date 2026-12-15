//! Port of `components/common/lib/userTag.ts`: the `#1234` tag of accounts
//! from before unique usernames.

/// The tag of an account that owns its username: the apps show the name alone.
pub const UNIQUE_TAG: &str = "0000";

/// `hasOldTag`: whether the account still has a number tag from before
/// unique usernames (`discriminator` set, not empty and not `0000`)
pub fn has_old_tag(discriminator: Option<&str>) -> bool {
    matches!(discriminator, Some(d) if !d.is_empty() && d != UNIQUE_TAG)
}

/// `userTag`: `#1234` for an account with an old tag, nothing otherwise.
/// `hidden` keeps the digits off screen (streamer mode).
pub fn user_tag(discriminator: Option<&str>, hidden: bool) -> String {
    match discriminator {
        Some(d) if has_old_tag(Some(d)) => format!("#{}", if hidden { "••••" } else { d }),
        _ => String::new(),
    }
}

/// `userHandle`: what someone types to find the account: `name`, or
/// `name#1234` for an account with an old tag
pub fn user_handle(username: Option<&str>, discriminator: Option<&str>, hidden: bool) -> String {
    format!(
        "{}{}",
        username.unwrap_or(""),
        user_tag(discriminator, hidden)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_of_a_username() {
        let d = Some(UNIQUE_TAG);
        assert!(!has_old_tag(d));
        assert_eq!(user_tag(d, false), "");
        assert_eq!(user_handle(Some("layla"), d, false), "layla");
    }

    #[test]
    fn old_tag() {
        let d = Some("1151");
        assert!(has_old_tag(d));
        assert_eq!(user_tag(d, false), "#1151");
        assert_eq!(user_handle(Some("omar"), d, false), "omar#1151");
    }

    #[test]
    fn streamer_mode() {
        assert_eq!(user_handle(Some("omar"), Some("1151"), true), "omar#••••");
        assert_eq!(user_handle(Some("layla"), Some(UNIQUE_TAG), true), "layla");
    }

    #[test]
    fn missing_user() {
        assert!(!has_old_tag(None));
        assert_eq!(user_tag(None, false), "");
        assert_eq!(user_handle(None, None, false), "");
        assert_eq!(user_handle(Some("x"), None, false), "x");
    }
}

//! Port of `components/client/activityIntroRule.ts`.

use serde::{Deserialize, Serialize};

/// The privacy answer's fields this rule reads
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntroPrivacy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_activity: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_intro_seen: Option<bool>,
}

/// Whether the one-time activity question should open for this answer from
/// the server: never answered and not sharing. "Not now" counts as an answer.
pub fn should_ask_about_activity(privacy: Option<&IntroPrivacy>) -> bool {
    privacy.is_some_and(|p| p.activity_intro_seen != Some(true) && p.share_activity != Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_never_answered_not_sharing() {
        assert!(should_ask_about_activity(Some(&IntroPrivacy {
            share_activity: Some(false),
            ..Default::default()
        })));
        assert!(should_ask_about_activity(Some(&IntroPrivacy::default())));
    }

    #[test]
    fn never_again_after_answer() {
        assert!(!should_ask_about_activity(Some(&IntroPrivacy {
            share_activity: Some(false),
            activity_intro_seen: Some(true)
        })));
    }

    #[test]
    fn not_when_sharing_or_before_answer() {
        assert!(!should_ask_about_activity(Some(&IntroPrivacy {
            share_activity: Some(true),
            ..Default::default()
        })));
        assert!(!should_ask_about_activity(None));
    }
}

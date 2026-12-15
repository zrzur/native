//! Port of `components/client/shield.ts`.
//!
//! Zrzur Shield: protections for the person receiving a message, not rules
//! for the sender. Nothing here warns, limits or reports anyone; it only
//! decides what the signed-in person sees.
//!
//! - Message requests: a direct message someone who isn't a friend started
//!   waits in "Message requests" until it is accepted.
//! - Media from people who aren't friends, in direct messages and groups, is
//!   blurred or hidden. On by default under 18 (blur or hide, never shown as
//!   is); off by default for adults, who may turn it on.

use serde::{Deserialize, Serialize};

use super::age::{AccountAge, AgeBand};

/// Device key of the media choice (web localStorage)
pub const KEY: &str = "zrzur:shield-media";

/// Whether the signed-in person is under 18 (or below the minimum age)
pub fn is_under_18(age: Option<&AccountAge>) -> bool {
    age.is_some_and(|a| matches!(a.band, AgeBand::Teen | AgeBand::UnderMinimum))
}

/// Whether a conversation waits in Message requests for the signed-in
/// person. Once they are friends it is an ordinary conversation.
pub fn is_pending_request(
    kind: &str,
    is_message_request: bool,
    recipient_relationship: Option<&str>,
) -> bool {
    kind == "DirectMessage" && is_message_request && recipient_relationship != Some("Friend")
}

/// What Zrzur Shield does with media from people who aren't friends
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaShieldMode {
    Off,
    Blur,
    Block,
}

impl MediaShieldMode {
    /// The stored value, or `None` for anything else
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "off" => Self::Off,
            "blur" => Self::Blur,
            "block" => Self::Block,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Blur => "blur",
            Self::Block => "block",
        }
    }
}

/// The media choice in force: under 18 it is blur unless hiding was chosen
/// (it can't be turned off); adults have it off until they choose.
/// `saved`: the device's stored choice.
pub fn media_shield_mode(saved: Option<MediaShieldMode>, minor: bool) -> MediaShieldMode {
    if minor {
        return if saved == Some(MediaShieldMode::Block) {
            MediaShieldMode::Block
        } else {
            MediaShieldMode::Blur
        };
    }
    saved.unwrap_or(MediaShieldMode::Off)
}

/// How media is shown: covered only in direct messages and groups, and never
/// for your own media or a friend's. `None` = shown as is; else
/// `Blur`/`Block`.
pub fn media_shield(
    mode: MediaShieldMode,
    channel_type: Option<&str>,
    from_self: bool,
    from_friend: bool,
) -> Option<MediaShieldMode> {
    if mode == MediaShieldMode::Off {
        return None;
    }
    if !matches!(channel_type, Some("DirectMessage") | Some("Group")) {
        return None;
    }
    if from_self || from_friend {
        return None;
    }
    Some(mode)
}

/// `mediaShieldFor(message)`: the media of a message, for this person
pub fn media_shield_for(
    saved: Option<MediaShieldMode>,
    age: Option<&AccountAge>,
    channel_type: Option<&str>,
    author_is_self: bool,
    author_relationship: Option<&str>,
) -> Option<MediaShieldMode> {
    media_shield(
        media_shield_mode(saved, is_under_18(age)),
        channel_type,
        author_is_self,
        author_relationship == Some("Friend"),
    )
}

#[cfg(test)]
mod tests {
    use super::super::age::MatureAccess;
    use super::MediaShieldMode as M;
    use super::*;

    fn teen() -> AccountAge {
        AccountAge {
            birth_month: Some("2010-01".into()),
            band: AgeBand::Teen,
            mature_access: MatureAccess::Minor,
            can_raise: true,
        }
    }

    fn adult() -> AccountAge {
        AccountAge {
            birth_month: Some("1990-03".into()),
            band: AgeBand::AdultDeclared,
            mature_access: MatureAccess::Allowed,
            can_raise: true,
        }
    }

    #[test]
    fn who_is_under_18() {
        assert!(is_under_18(Some(&teen())));
        assert!(is_under_18(Some(&AccountAge {
            band: AgeBand::UnderMinimum,
            ..teen()
        })));
        assert!(!is_under_18(Some(&adult())));
        assert!(!is_under_18(Some(&AccountAge {
            band: AgeBand::Unknown,
            ..adult()
        })));
        assert!(!is_under_18(None));
    }

    #[test]
    fn media_choice_defaults() {
        assert_eq!(media_shield_mode(None, true), M::Blur);
        assert_eq!(media_shield_mode(None, false), M::Off);
    }

    #[test]
    fn cannot_turn_off_under_18() {
        assert_eq!(media_shield_mode(Some(M::Off), true), M::Blur);
        assert_eq!(media_shield_mode(Some(M::Block), true), M::Block);
    }

    #[test]
    fn adults_turn_it_on() {
        assert_eq!(media_shield_mode(Some(M::Blur), false), M::Blur);
        assert_eq!(media_shield_mode(Some(M::Off), false), M::Off);
    }

    #[test]
    fn follows_age() {
        assert_eq!(
            media_shield_mode(Some(M::Off), is_under_18(Some(&teen()))),
            M::Blur
        );
        assert_eq!(
            media_shield_mode(Some(M::Off), is_under_18(Some(&adult()))),
            M::Off
        );
    }

    #[test]
    fn covers_strangers_in_dms_and_groups() {
        assert_eq!(
            media_shield(M::Blur, Some("DirectMessage"), false, false),
            Some(M::Blur)
        );
        assert_eq!(
            media_shield(M::Block, Some("Group"), false, false),
            Some(M::Block)
        );
    }

    #[test]
    fn never_friend_or_own() {
        assert_eq!(
            media_shield(M::Blur, Some("DirectMessage"), false, true),
            None
        );
        assert_eq!(media_shield(M::Blur, Some("Group"), true, false), None);
    }

    #[test]
    fn leaves_servers_and_off_alone() {
        assert_eq!(
            media_shield(M::Blur, Some("TextChannel"), false, false),
            None
        );
        assert_eq!(
            media_shield(M::Off, Some("DirectMessage"), false, false),
            None
        );
    }

    #[test]
    fn message_media_for_minor() {
        let t = teen();
        let s = Some(M::Off);
        assert_eq!(
            media_shield_for(s, Some(&t), Some("DirectMessage"), false, Some("None")),
            Some(M::Blur)
        );
        assert_eq!(
            media_shield_for(s, Some(&t), Some("DirectMessage"), false, Some("Friend")),
            None
        );
        assert_eq!(
            media_shield_for(s, Some(&t), Some("DirectMessage"), true, Some("None")),
            None
        );
        assert_eq!(
            media_shield_for(s, Some(&t), Some("TextChannel"), false, Some("None")),
            None
        );
    }

    #[test]
    fn message_media_for_adult_off() {
        assert_eq!(
            media_shield_for(
                Some(M::Off),
                Some(&adult()),
                Some("DirectMessage"),
                false,
                Some("None")
            ),
            None
        );
    }

    #[test]
    fn requests() {
        assert!(is_pending_request("DirectMessage", true, Some("None")));
        assert!(!is_pending_request("DirectMessage", false, Some("None")));
        assert!(!is_pending_request("DirectMessage", true, Some("Friend")));
    }
}

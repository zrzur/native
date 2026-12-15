//! `components/state/stores/notificationLevels.ts`: pure notification rules
//! shared by the store, the menus and their tests.

use serde::{Deserialize, Serialize};

/// `NotificationState`: what a member is notified about in a server or channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationState {
    All,
    Mention,
    None,
}

impl NotificationState {
    /// The web's string value ("all", "mention", "none").
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Mention => "mention",
            Self::None => "none",
        }
    }

    /// Reads a web string value (`NotificationStates.includes(entry)`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "mention" => Some(Self::Mention),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// `ServerNotificationLevel`: a server's default level, as the API sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerNotificationLevel {
    All,
    Mentions,
}

impl ServerNotificationLevel {
    /// Reads the API value ("All" / "Mentions").
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "All" => Some(Self::All),
            "Mentions" => Some(Self::Mentions),
            _ => None,
        }
    }
}

/// Message flag bits as the server sends them (bit positions 2 and 3).
pub const MENTIONS_EVERYONE: u32 = 1 << 2;
pub const MENTIONS_ONLINE: u32 = 1 << 3;

/// `effectiveServerState`: the member's own choice, else the server's
/// default, else mentions only.
pub fn effective_server_state(
    own: Option<NotificationState>,
    server_default: Option<ServerNotificationLevel>,
) -> NotificationState {
    if let Some(own) = own {
        return own;
    }
    if server_default == Some(ServerNotificationLevel::All) {
        NotificationState::All
    } else {
        NotificationState::Mention
    }
}

/// `effectiveSuppress`: a channel's own choice, else the server's, else off.
pub fn effective_suppress(channel: Option<bool>, server: Option<bool>) -> bool {
    channel.or(server).unwrap_or(false)
}

/// Input of [`mentions_for_notification`].
#[derive(Clone, Debug, Default)]
pub struct MentionInput<'a> {
    /// This account's user id
    pub self_id: Option<&'a str>,
    /// Users the message mentions by name
    pub mention_ids: Option<&'a [String]>,
    /// Message flags field
    pub flags: u32,
    /// Whether it mentions a role the reader has
    pub mentions_my_role: bool,
    /// @everyone and @here are suppressed here
    pub suppress_everyone: bool,
    /// Role mentions are suppressed here
    pub suppress_roles: bool,
}

/// `mentionsForNotification`: whether a message mentions the reader for
/// notifications, after the reader's suppress options. A mention by name
/// always counts.
pub fn mentions_for_notification(input: &MentionInput<'_>) -> bool {
    if let (Some(me), Some(ids)) = (input.self_id, input.mention_ids) {
        if !me.is_empty() && ids.iter().any(|id| id == me) {
            return true;
        }
    }
    if !input.suppress_everyone && (input.flags & (MENTIONS_EVERYONE | MENTIONS_ONLINE)) != 0 {
        return true;
    }
    !input.suppress_roles && input.mentions_my_role
}

/// `effectiveChannelState`: its own choice, else (threads and forum posts)
/// its parent channel's, else the server's, else the default for its type.
/// The web's type default is `undefined` for text channels, hence `Option`.
pub fn effective_channel_state(
    own: Option<NotificationState>,
    parent: Option<NotificationState>,
    server: Option<NotificationState>,
    type_default: Option<NotificationState>,
) -> Option<NotificationState> {
    own.or(parent).or(server).or(type_default)
}

/// `muteActive`: whether a mute is on now (no end, or an end still to come).
/// `until` of `Some(0)` counts as no end, as `!mute.until` does on the web.
pub fn mute_active(mute: Option<&super::notification_options::MuteState>, now_ms: i64) -> bool {
    match mute {
        None => false,
        Some(m) => match m.until {
            None | Some(0) => true,
            Some(until) => until > now_ms,
        },
    }
}

/// `effectiveChannelMute`: muted by its server, by its parent channel
/// (threads and forum posts), or on its own.
pub fn effective_channel_mute(server: bool, parent: bool, own: bool) -> bool {
    server || parent || own
}

#[cfg(test)]
mod tests {
    use super::super::notification_options::MuteState;
    use super::NotificationState::{All, Mention, None as Off};
    use super::*;

    // ---- notificationLevels.test.ts ----

    #[test]
    fn server_state_uses_own_choice_first() {
        assert_eq!(
            effective_server_state(Some(Off), Some(ServerNotificationLevel::All)),
            Off
        );
        assert_eq!(
            effective_server_state(Some(All), Some(ServerNotificationLevel::Mentions)),
            All
        );
    }

    #[test]
    fn server_state_falls_back_to_server_default() {
        assert_eq!(
            effective_server_state(None, Some(ServerNotificationLevel::All)),
            All
        );
        assert_eq!(
            effective_server_state(None, Some(ServerNotificationLevel::Mentions)),
            Mention
        );
    }

    #[test]
    fn server_state_is_mentions_only_when_neither_is_set() {
        assert_eq!(effective_server_state(None, None), Mention);
    }

    #[test]
    fn suppress_channel_choice_wins() {
        assert!(!effective_suppress(Some(false), Some(true)));
        assert!(effective_suppress(Some(true), Some(false)));
    }

    #[test]
    fn suppress_inherits_server_then_off() {
        assert!(effective_suppress(None, Some(true)));
        assert!(!effective_suppress(None, None));
    }

    fn base() -> MentionInput<'static> {
        MentionInput {
            self_id: Some("me"),
            mention_ids: Some(&[]),
            ..Default::default()
        }
    }

    #[test]
    fn direct_mention_always_counts() {
        let ids = vec!["me".to_owned()];
        let input = MentionInput {
            mention_ids: Some(&ids),
            suppress_everyone: true,
            suppress_roles: true,
            ..base()
        };
        assert!(mentions_for_notification(&input));
    }

    #[test]
    fn everyone_and_here_count_unless_suppressed() {
        assert!(mentions_for_notification(&MentionInput {
            flags: MENTIONS_EVERYONE,
            ..base()
        }));
        assert!(mentions_for_notification(&MentionInput {
            flags: MENTIONS_ONLINE,
            ..base()
        }));
        assert!(!mentions_for_notification(&MentionInput {
            flags: MENTIONS_EVERYONE | MENTIONS_ONLINE,
            suppress_everyone: true,
            ..base()
        }));
    }

    #[test]
    fn role_mentions_count_unless_suppressed() {
        assert!(mentions_for_notification(&MentionInput {
            mentions_my_role: true,
            ..base()
        }));
        assert!(!mentions_for_notification(&MentionInput {
            mentions_my_role: true,
            suppress_roles: true,
            ..base()
        }));
    }

    #[test]
    fn suppressing_one_kind_keeps_the_other() {
        assert!(mentions_for_notification(&MentionInput {
            flags: MENTIONS_EVERYONE,
            mentions_my_role: true,
            suppress_everyone: true,
            ..base()
        }));
    }

    #[test]
    fn someone_elses_mention_does_not_count() {
        let ids = vec!["other".to_owned()];
        assert!(!mentions_for_notification(&MentionInput {
            mention_ids: Some(&ids),
            ..base()
        }));
    }

    #[test]
    fn channel_state_uses_own_level_first() {
        assert_eq!(
            effective_channel_state(Some(All), Some(Off), Some(Mention), Some(All)),
            Some(All)
        );
    }

    #[test]
    fn channel_state_follows_parent() {
        assert_eq!(
            effective_channel_state(None, Some(Off), Some(All), Some(All)),
            Some(Off)
        );
    }

    #[test]
    fn channel_state_then_server_then_type_default() {
        assert_eq!(
            effective_channel_state(None, None, Some(Mention), Some(All)),
            Some(Mention)
        );
        assert_eq!(
            effective_channel_state(None, None, None, Some(All)),
            Some(All)
        );
    }

    #[test]
    fn channel_mute_rules() {
        assert!(effective_channel_mute(false, true, false));
        assert!(effective_channel_mute(true, false, false));
        assert!(effective_channel_mute(false, false, true));
        assert!(!effective_channel_mute(false, false, false));
    }

    #[test]
    fn mute_active_rules() {
        assert!(mute_active(Some(&MuteState { until: None }), 1000));
        assert!(mute_active(Some(&MuteState { until: Some(2000) }), 1000));
        assert!(!mute_active(Some(&MuteState { until: Some(500) }), 1000));
        assert!(!mute_active(None, 1000));
    }

    // ---- extra ----

    #[test]
    fn no_self_id_is_no_direct_mention() {
        let ids = vec!["me".to_owned()];
        assert!(!mentions_for_notification(&MentionInput {
            self_id: None,
            mention_ids: Some(&ids),
            ..base()
        }));
        assert!(mute_active(Some(&MuteState { until: Some(0) }), 1000));
    }
}

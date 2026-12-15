//! Port of `components/app/interface/channels/conversationName.ts`: the name
//! people see for a conversation.

/// `Named`: the parts of a channel a name is read from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named<'a> {
    /// the channel type, e.g. "DirectMessage", "Group", "TextChannel"
    pub kind: &'a str,
    pub name: Option<&'a str>,
    pub display_name: Option<&'a str>,
    pub recipient_display_name: Option<&'a str>,
    pub recipient_username: Option<&'a str>,
}

/// `conversationName`: a direct message goes by the other person's display
/// name, then their username, then the channel's display name; every other
/// channel by its display name, then its name.
pub fn conversation_name(channel: Option<&Named<'_>>) -> Option<String> {
    let channel = channel?;
    let name = if channel.kind == "DirectMessage" {
        channel
            .recipient_display_name
            .or(channel.recipient_username)
            .or(channel.display_name)
    } else {
        channel.display_name.or(channel.name)
    };
    name.map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dm_by_display_name() {
        let c = Named {
            kind: "DirectMessage",
            display_name: Some("omar71ac8d"),
            recipient_display_name: Some("عمر"),
            recipient_username: Some("omar71ac8d"),
            ..Default::default()
        };
        assert_eq!(conversation_name(Some(&c)).as_deref(), Some("عمر"));
    }

    #[test]
    fn falls_back_to_username_then_channel_name() {
        let c = Named {
            kind: "DirectMessage",
            recipient_username: Some("omar71ac8d"),
            ..Default::default()
        };
        assert_eq!(conversation_name(Some(&c)).as_deref(), Some("omar71ac8d"));
        let c = Named {
            kind: "DirectMessage",
            display_name: Some("omar71ac8d"),
            ..Default::default()
        };
        assert_eq!(conversation_name(Some(&c)).as_deref(), Some("omar71ac8d"));
    }

    #[test]
    fn groups_and_server_channels_keep_their_name() {
        let c = Named {
            kind: "Group",
            display_name: Some("Friday"),
            ..Default::default()
        };
        assert_eq!(conversation_name(Some(&c)).as_deref(), Some("Friday"));
        let c = Named {
            kind: "TextChannel",
            display_name: Some("chat"),
            recipient_display_name: Some("nobody"),
            ..Default::default()
        };
        assert_eq!(conversation_name(Some(&c)).as_deref(), Some("chat"));
        let c = Named {
            kind: "VoiceChannel",
            name: Some("Lounge"),
            ..Default::default()
        };
        assert_eq!(conversation_name(Some(&c)).as_deref(), Some("Lounge"));
    }

    #[test]
    fn no_channel_no_name() {
        assert_eq!(conversation_name(None), None);
    }
}

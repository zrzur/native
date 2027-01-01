//! Whether a new message notifies, and what it says (lane core, step 6;
//! moved out of the desktop's `logic/notifications.rs`, without GPUI).
//!
//! `NotificationsController.ts` + the `onMessage` rules of
//! `NotificationsWorker.tsx` on the core's store: the web's checks in the
//! web's order (own message or open conversation, blocked, ignored, mute,
//! message request, the channel's level from the `notifications` store,
//! Busy/Focus, Saved Messages), the web's title and body, and whether the
//! message sound plays. The app passes what only it knows (is a window
//! focused, the person's stores) and shows the result in its language.

use zrzur_logic::client::notifications_controller::{
    self as nc, ChannelKind, MessageBodyFacts, MessageFacts, NotificationPolicy, NotifyLevel,
    NotifyText, Presence, SystemMessage, Who,
};
use zrzur_logic::state::notification_levels::{NotificationState, ServerNotificationLevel};
use zrzur_logic::state::notification_options::{ChannelRef, NotificationOptions, ServerRef};

use crate::Store;
use crate::models as v0;

/// What the app knows that the store does not.
pub struct NotifyContext<'a> {
    /// Notifications switched on (Settings → Notifications).
    pub enabled: bool,
    /// The conversation open on screen.
    pub open_channel: Option<&'a str>,
    /// A window of the app has focus.
    pub focused: bool,
    /// The app is visible (not minimised).
    pub visible: bool,
    /// The person's `notifications` store.
    pub options: &'a NotificationOptions,
    /// Streamer mode hides previews.
    pub streamer: bool,
    /// Now, in ms since the epoch (mutes end).
    pub now_ms: i64,
}

/// A notification to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub title: String,
    /// The body as text or a msgid (the app translates it).
    pub body: Option<NotifyText>,
    /// The message sound plays.
    pub sound: bool,
}

fn kind_of(channel: &v0::Channel) -> (ChannelKind, &'static str, Option<&str>) {
    match channel {
        v0::Channel::SavedMessages { .. } => (ChannelKind::SavedMessages, "SavedMessages", None),
        v0::Channel::DirectMessage { .. } => (ChannelKind::DirectMessage, "DirectMessage", None),
        v0::Channel::Group { .. } => (ChannelKind::Group, "Group", None),
        v0::Channel::TextChannel { server, .. } => (
            ChannelKind::TextChannel,
            "TextChannel",
            Some(server.as_str()),
        ),
        #[allow(unreachable_patterns)]
        _ => (ChannelKind::TextChannel, "TextChannel", None),
    }
}

fn presence(store: &Store) -> Presence {
    match store
        .me()
        .and_then(|u| u.status.as_ref())
        .and_then(|s| s.presence.as_ref())
    {
        Some(v0::Presence::Idle) => Presence::Idle,
        Some(v0::Presence::Focus) => Presence::Focus,
        Some(v0::Presence::Busy) => Presence::Busy,
        Some(v0::Presence::Invisible) => Presence::Invisible,
        _ => Presence::Online,
    }
}

fn mentions_my_role(store: &Store, server: Option<&str>, message: &v0::Message) -> bool {
    let (Some(roles), Some(server), Some(me)) =
        (&message.role_mentions, server, store.me.as_deref())
    else {
        return false;
    };
    store
        .members
        .get(&(server.to_owned(), me.to_owned()))
        .is_some_and(|m| m.roles.iter().any(|r| roles.contains(r)))
}

fn who(store: &Store, id: &str, server: Option<&str>) -> Who {
    Who {
        username: Some(store.display_name(id, server)),
        avatar_url: None,
    }
}

fn system(store: &Store, s: &v0::SystemMessage, server: Option<&str>) -> SystemMessage {
    use v0::SystemMessage as S;
    let w = |id: &str| who(store, id, server);
    match s {
        S::Text { content } => SystemMessage::Text {
            content: content.clone(),
        },
        S::UserAdded { id, by } => SystemMessage::UserAdded {
            user: w(id),
            by: w(by),
        },
        S::UserRemove { id, by } => SystemMessage::UserRemove {
            user: w(id),
            by: w(by),
        },
        S::UserJoined { id } => SystemMessage::UserJoined { user: w(id) },
        S::UserLeft { id } => SystemMessage::UserLeft { user: w(id) },
        S::UserKicked { id } => SystemMessage::UserKicked { user: w(id) },
        S::UserBanned { id } => SystemMessage::UserBanned { user: w(id) },
        S::ChannelRenamed { by, .. } => SystemMessage::ChannelRenamed { by: w(by) },
        S::ChannelDescriptionChanged { by } => {
            SystemMessage::ChannelDescriptionChanged { by: w(by) }
        }
        S::ChannelIconChanged { by } => SystemMessage::ChannelIconChanged { by: w(by) },
        S::ChannelOwnershipChanged { from, to } => SystemMessage::ChannelOwnershipChanged {
            from: w(from),
            to: w(to),
        },
        S::MessagePinned { by, .. } => SystemMessage::MessagePinned { by: w(by) },
        S::MessageUnpinned { by, .. } => SystemMessage::MessageUnpinned { by: w(by) },
        #[allow(unreachable_patterns)]
        _ => SystemMessage::Other,
    }
}

/// The notification for `message`, or `None` when it stays quiet.
/// (lane functest) stoat.js `Client.markdownToText` (the web's
/// `message.contentPlain`): `<@id>` -> `@username`, `<#id>` -> `#channel`,
/// `:id:` -> `:emoji name:`, spoilers -> `<spoiler>`. The notification body
/// showed the raw `<@01M...>` before.
pub fn markdown_to_text(store: &Store, source: &str) -> String {
    fn is_id(s: &str) -> bool {
        s.len() == 26 && s.bytes().all(|b| b.is_ascii_alphanumeric())
    }
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while !rest.is_empty() {
        // `<@id>` / `<#id>`
        if let Some(tail) = rest.strip_prefix("<@").or_else(|| rest.strip_prefix("<#"))
            && tail.len() >= 27
            && tail.is_char_boundary(26)
            && is_id(&tail[..26])
            && tail[26..].starts_with('>')
        {
            let id = &tail[..26];
            let shown = if rest.starts_with("<@") {
                store.users.get(id).map(|u| format!("@{}", u.username))
            } else {
                match store.channels.get(id) {
                    Some(
                        v0::Channel::TextChannel { name, .. } | v0::Channel::Group { name, .. },
                    ) => Some(format!("#{name}")),
                    _ => None,
                }
            };
            match shown {
                Some(t) => out.push_str(&t),
                None => out.push_str(&rest[..29]),
            }
            rest = &rest[29..];
            continue;
        }
        // `:id:` (custom emoji)
        if let Some(tail) = rest.strip_prefix(':')
            && tail.len() >= 27
            && tail.is_char_boundary(26)
            && is_id(&tail[..26])
            && tail[26..].starts_with(':')
        {
            let id = &tail[..26];
            match store.emojis.get(id) {
                Some(e) => out.push_str(&format!(":{}:", e.name)),
                None => out.push_str(&rest[..28]),
            }
            rest = &rest[28..];
            continue;
        }
        // `||spoiler||` (RE_SPOILER is greedy: up to the last `||` on the line)
        if let Some(tail) = rest.strip_prefix("||") {
            let line_end = tail.find('\n').unwrap_or(tail.len());
            if let Some(close) = tail[..line_end].rfind("||").filter(|&c| c > 0) {
                out.push_str("<spoiler>");
                rest = &tail[close + 2..];
                continue;
            }
        }
        let ch = rest.chars().next().unwrap_or_default();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

pub fn decide(store: &Store, message: &v0::Message, cx: &NotifyContext<'_>) -> Option<Decision> {
    if !cx.enabled {
        return None;
    }
    let me = store.me.as_deref();
    let channel = store.channels.get(&message.channel);
    let (kind, channel_type, server_id) = match channel {
        Some(c) => kind_of(c),
        None => (ChannelKind::TextChannel, "TextChannel", None),
    };
    let ch_ref = ChannelRef {
        id: &message.channel,
        channel_type,
        server_id,
        parent_id: None,
    };
    let server = server_id.and_then(|s| store.servers.get(s));
    let server_ref = server.map(|s| ServerRef {
        id: &s.id,
        default_notifications: s
            .default_notifications
            .as_ref()
            .and_then(|l| ServerNotificationLevel::parse(serde_json::to_value(l).ok()?.as_str()?)),
    });
    let level = match cx.options.compute_for_channel(&ch_ref, server_ref.as_ref()) {
        Some(NotificationState::All) => NotifyLevel::All,
        Some(NotificationState::Mention) => NotifyLevel::Mention,
        _ => NotifyLevel::None,
    };
    let mentioned = cx.options.mentions_for_notification(
        Some(&ch_ref),
        me,
        message.mentions.as_deref(),
        message.flags,
        mentions_my_role(store, server_id, message),
    );
    let author = store.users.get(&message.author);
    let facts = MessageFacts {
        self_id: me,
        author_id: Some(&message.author),
        channel_id: &message.channel,
        viewing_channel_id: cx.open_channel,
        focused: cx.focused,
        visible: cx.visible,
        author_blocked: author
            .is_some_and(|u| matches!(u.relationship, v0::RelationshipStatus::Blocked)),
        author_ignored: false,
        channel: channel.map(|_| kind),
        channel_muted: cx.options.is_muted_channel(&ch_ref, cx.now_ms),
        pending_request: false,
        mentioned,
        level,
        presence: presence(store),
    };
    nc::should_notify(&facts).ok()?;

    // `Message.username`: masquerade, then the webhook, then the person
    let username = match (&message.masquerade, &message.webhook) {
        (
            Some(v0::Masquerade {
                name: Some(name), ..
            }),
            _,
        ) if !name.trim().is_empty() => name.clone(),
        (_, Some(w)) if !w.name.trim().is_empty() => w.name.clone(),
        _ => store.display_name(&message.author, server_id),
    };
    let (channel_name, server_name) = match channel {
        Some(v0::Channel::TextChannel { name, .. }) => {
            (Some(name.as_str()), server.map(|s| s.name.as_str()))
        }
        Some(v0::Channel::Group { name, .. }) => (Some(name.as_str()), None),
        _ => (None, None),
    };
    let title = nc::notification_title(
        kind,
        Some(&username),
        Some(&message.author),
        channel_name,
        server_name,
    );
    let sys = message.system.as_ref().map(|s| system(store, s, server_id));
    let plain = message
        .content
        .as_deref()
        .map(|c| markdown_to_text(store, c));
    let (body, icon) = nc::notification_body(&MessageBodyFacts {
        e2ee: false,
        content: message.content.as_deref(),
        content_plain: plain.as_deref(),
        avatar_url: None,
        system: sys.as_ref(),
        attachments: message.attachments.as_ref().map_or(0, Vec::len),
    });
    let shown = nc::build_notification(
        title,
        body,
        icon,
        None,
        &message.channel,
        kind,
        &NotificationPolicy::default(),
        cx.streamer,
    )?;
    Some(Decision {
        title: shown.title,
        body: shown.body,
        sound: shown.sound,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::EventV1;

    // (lane functest) contentPlain for the notification body
    #[test]
    fn plain_text_names_mentions() {
        let mut s = store();
        let id = "01M9V6C3Y6WQB2V42TMF3S1PFV";
        let u: v0::User = serde_json::from_value(serde_json::json!({
            "_id": id, "username": "omar", "discriminator": "0004", "relationship": "None", "online": true
        }))
        .unwrap();
        s.users.insert(id.into(), u);
        assert_eq!(markdown_to_text(&s, &format!("<@{id}> hi")), "@omar hi");
        assert_eq!(
            markdown_to_text(&s, "<@01AAAAAAAAAAAAAAAAAAAAAAAA> x"),
            "<@01AAAAAAAAAAAAAAAAAAAAAAAA> x"
        );
        assert_eq!(markdown_to_text(&s, "a ||secret|| b"), "a <spoiler> b");
        assert_eq!(markdown_to_text(&s, "مرحبا <@"), "مرحبا <@");
    }

    fn store() -> Store {
        let mut s = Store::new();
        let ready: EventV1 = serde_json::from_value(serde_json::json!({
            "type": "Ready",
            "users": [
                { "_id": "ME", "username": "me", "discriminator": "0001", "relationship": "User", "online": true },
                { "_id": "FR", "username": "friend", "discriminator": "0002", "relationship": "Friend", "online": true },
                { "_id": "BL", "username": "blocked", "discriminator": "0003", "relationship": "Blocked", "online": true }
            ],
            "servers": [],
            "channels": [
                { "channel_type": "DirectMessage", "_id": "DM", "active": true, "recipients": ["ME", "FR"] },
                { "channel_type": "DirectMessage", "_id": "DMB", "active": true, "recipients": ["ME", "BL"] }
            ],
            "members": [],
            "emojis": []
        }))
        .expect("ready");
        s.apply(ready);
        s
    }

    fn message(channel: &str, author: &str, content: &str) -> v0::Message {
        serde_json::from_value(serde_json::json!({
            "_id": "01HZZZZZZZZZZZZZZZZZZZZZZZ", "channel": channel, "author": author, "content": content
        }))
        .expect("message")
    }

    fn cx<'a>(
        options: &'a NotificationOptions,
        open: Option<&'a str>,
        focused: bool,
    ) -> NotifyContext<'a> {
        NotifyContext {
            enabled: true,
            open_channel: open,
            focused,
            visible: true,
            options,
            streamer: false,
            now_ms: 0,
        }
    }

    #[test]
    fn a_dm_notifies_with_sound() {
        let s = store();
        let o = NotificationOptions::default();
        let d = decide(&s, &message("DM", "FR", "hello"), &cx(&o, None, false)).expect("shown");
        assert!(d.title.contains("friend"));
        assert_eq!(d.body, Some(NotifyText::Plain("hello".into())));
        assert!(d.sound);
    }

    #[test]
    fn quiet_cases() {
        let s = store();
        let o = NotificationOptions::default();
        // switched off
        let mut off = cx(&o, None, false);
        off.enabled = false;
        assert!(decide(&s, &message("DM", "FR", "hi"), &off).is_none());
        // my own message
        assert!(decide(&s, &message("DM", "ME", "hi"), &cx(&o, None, false)).is_none());
        // the open conversation in a focused window
        assert!(decide(&s, &message("DM", "FR", "hi"), &cx(&o, Some("DM"), true)).is_none());
        // a blocked author
        assert!(decide(&s, &message("DMB", "BL", "hi"), &cx(&o, None, false)).is_none());
    }

    #[test]
    fn open_but_unfocused_still_notifies() {
        let s = store();
        let o = NotificationOptions::default();
        assert!(decide(&s, &message("DM", "FR", "hi"), &cx(&o, Some("DM"), false)).is_some());
    }
}

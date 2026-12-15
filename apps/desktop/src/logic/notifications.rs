//! `NotificationsController.ts` + the `onMessage` rules of
//! `NotificationsWorker.tsx` on the native store: the web's checks in the
//! web's order (own message or open conversation, blocked, ignored, mute,
//! message request, the channel's level from the `notifications` store,
//! Busy/Focus, Saved Messages), the web's title and body, and the message
//! sound. Replaces the rules of `notify::for_message`.

use zrzur_core::Store;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};
use zrzur_logic::client::notifications_controller::{
    self as nc, ChannelKind, MessageBodyFacts, MessageFacts, NotificationPolicy, NotifyLevel, NotifyText, Presence,
    SystemMessage, Who,
};
use zrzur_logic::state::notification_levels::{NotificationState, ServerNotificationLevel};
use zrzur_logic::state::notification_options::{ChannelRef, ServerRef};
use zrzur_logic::state::sounds::SoundKey;

fn kind_of(channel: &v0::Channel) -> (ChannelKind, &'static str, Option<&str>) {
    match channel {
        v0::Channel::SavedMessages { .. } => (ChannelKind::SavedMessages, "SavedMessages", None),
        v0::Channel::DirectMessage { .. } => (ChannelKind::DirectMessage, "DirectMessage", None),
        v0::Channel::Group { .. } => (ChannelKind::Group, "Group", None),
        v0::Channel::TextChannel { server, .. } => (ChannelKind::TextChannel, "TextChannel", Some(server.as_str())),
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
    let (Some(roles), Some(server), Some(me)) = (&message.role_mentions, server, store.me.as_deref()) else {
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
        S::UserAdded { id, by } => SystemMessage::UserAdded { user: w(id), by: w(by) },
        S::UserRemove { id, by } => SystemMessage::UserRemove { user: w(id), by: w(by) },
        S::UserJoined { id } => SystemMessage::UserJoined { user: w(id) },
        S::UserLeft { id } => SystemMessage::UserLeft { user: w(id) },
        S::UserKicked { id } => SystemMessage::UserKicked { user: w(id) },
        S::UserBanned { id } => SystemMessage::UserBanned { user: w(id) },
        S::ChannelRenamed { by, .. } => SystemMessage::ChannelRenamed { by: w(by) },
        S::ChannelDescriptionChanged { by } => SystemMessage::ChannelDescriptionChanged { by: w(by) },
        S::ChannelIconChanged { by } => SystemMessage::ChannelIconChanged { by: w(by) },
        S::ChannelOwnershipChanged { from, to } => SystemMessage::ChannelOwnershipChanged {
            from: w(from),
            to: w(to),
        },
        S::MessagePinned { by, .. } => SystemMessage::MessagePinned { by: w(by) },
        S::MessageUnpinned { by, .. } => SystemMessage::MessageUnpinned { by: w(by) },
        _ => SystemMessage::Other,
    }
}

/// A [`NotifyText`] in the app's language.
pub fn text(body: &NotifyText) -> String {
    match body {
        NotifyText::Plain(s) => s.clone(),
        NotifyText::Msgid { id, args } if args.is_empty() => t(id).into_owned(),
        NotifyText::Msgid { id, args } => {
            let names: Vec<String> = (0..args.len()).map(|i| i.to_string()).collect();
            let pairs: Vec<(&str, zrzur_i18n::Arg<'_>)> = names
                .iter()
                .zip(args)
                .map(|(n, a)| (n.as_str(), a.as_str().into()))
                .collect();
            t_args(id, &pairs)
        }
    }
}

/// `(title, body)` to show for `message`, or `None` when it stays quiet.
/// Plays the message sound when the web would.
pub fn for_message(
    store: &Store,
    message: &v0::Message,
    open_channel: Option<&str>,
    focused: bool,
    visible: bool,
    cx: &gpui::App,
) -> Option<(String, String)> {
    if !crate::notify::enabled() {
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
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let (level, muted, mentioned, streamer) = {
        let stores = super::stores().lock();
        let level = match stores.notifications.compute_for_channel(&ch_ref, server_ref.as_ref()) {
            Some(NotificationState::All) => NotifyLevel::All,
            Some(NotificationState::Mention) => NotifyLevel::Mention,
            _ => NotifyLevel::None,
        };
        let mentioned = stores.notifications.mentions_for_notification(
            Some(&ch_ref),
            me,
            message.mentions.as_deref(),
            message.flags,
            mentions_my_role(store, server_id, message),
        );
        (
            level,
            stores.notifications.is_muted_channel(&ch_ref, now),
            mentioned,
            stores.settings.streamer_mode(),
        )
    };
    let author = store.users.get(&message.author);
    let facts = MessageFacts {
        self_id: me,
        author_id: Some(&message.author),
        channel_id: &message.channel,
        viewing_channel_id: open_channel,
        focused,
        visible,
        author_blocked: author.is_some_and(|u| matches!(u.relationship, v0::RelationshipStatus::Blocked)),
        author_ignored: false,
        channel: channel.map(|_| kind),
        channel_muted: muted,
        pending_request: false,
        mentioned,
        level,
        presence: presence(store),
    };
    nc::should_notify(&facts).ok()?;

    let username = match &message.masquerade {
        Some(v0::Masquerade { name: Some(name), .. }) => name.clone(),
        _ => store.display_name(&message.author, server_id),
    };
    let (channel_name, server_name) = match channel {
        Some(v0::Channel::TextChannel { name, .. }) => (Some(name.as_str()), server.map(|s| s.name.as_str())),
        Some(v0::Channel::Group { name, .. }) => (Some(name.as_str()), None),
        _ => (None, None),
    };
    let title = nc::notification_title(kind, Some(&username), Some(&message.author), channel_name, server_name);
    let sys = message.system.as_ref().map(|s| system(store, s, server_id));
    let (body, icon) = nc::notification_body(&MessageBodyFacts {
        e2ee: false,
        content: message.content.as_deref(),
        content_plain: message.content.as_deref(),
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
        streamer,
    )?;
    if shown.sound {
        super::sounds::play(SoundKey::Message, false, cx);
    }
    Some((shown.title, shown.body.as_ref().map(text).unwrap_or_default()))
}

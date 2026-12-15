//! Port of `components/client/NotificationsController.ts` and the decision
//! logic of `components/client/NotificationsWorker.tsx` (`onMessage`).
//!
//! When a new message raises a desktop notification (and the message
//! sound), its title, body and picture, and the permission/push state
//! rules of the settings switches. The app gathers the facts (store,
//! notification options, window focus) and shows the result.
//!
//! Push (service worker, VAPID) does not exist in the desktop app
//! (`isDesktopApp()`): [`enable_push_subscription`] is a no-op there. The
//! request bodies are still here for a phone port: `POST /push/subscribe`
//! ([`PushSubscribeBody`]), `POST /push/unsubscribe`, `POST /push/test`.

use serde::{Deserialize, Serialize};

use super::notification_rules::{SkipInput, skip_desktop_notification};
use super::page_notification::NotificationPermissionState;

/// First Strong Isolate / Pop Directional Isolate (`@revolt/i18n/bidi`)
pub const FSI: char = '\u{2068}';
pub const PDI: char = '\u{2069}';

/// The system user's id: its group messages carry only the group's name
pub const SYSTEM_USER_ID: &str = "00000000000000000000000000";

/// How long a push subscription waits for the service worker (ms)
pub const WORKER_WAIT_MS: u64 = 10_000;

/// Title of the test notification (not translated on the web)
pub const TEST_TITLE: &str = "Zrzur";
/// Tag of the test notification
pub const TEST_TAG: &str = "zrzur";
/// Page the test notification opens
pub const TEST_PATH: &str = "/settings/notifications";

/// msgids the controller shows (web `t`)
pub mod msg {
    pub const DENIED: &str =
        "Failed to enable notifications. Zrzur does not have notification permission.";
    pub const PUSH_FAILED: &str = "Failed to enable push notifications. Please try again later.";
    pub const TEST_BODY: &str = "Notifications are on. A new message will look like this.";
    pub const TEST_PUSH_BODY: &str =
        "Push works: notifications reach you even while Zrzur is closed.";
    pub const ENCRYPTED: &str = "Encrypted message";
    pub const NEW_MESSAGE: &str = "New message";
    pub const SENT_ATTACHMENTS: &str = "Sent {0} attachments";
    pub const USER_ADDED: &str = "{0} was added by {1}";
    pub const USER_REMOVE: &str = "{0} was removed by {1}";
    pub const USER_JOINED: &str = "{0} joined";
    pub const USER_LEFT: &str = "{0} left";
    pub const USER_KICKED: &str = "{0} was kicked";
    pub const USER_BANNED: &str = "{0} was banned";
    pub const CHANNEL_RENAMED: &str = "{0} renamed the channel";
    pub const CHANNEL_DESCRIPTION: &str = "{0} changed the channel description";
    pub const CHANNEL_ICON: &str = "{0} changed the channel icon";
    pub const OWNERSHIP: &str = "{0} made {1} the new group owner";
    pub const PINNED: &str = "{0} pinned a message";
    pub const UNPINNED: &str = "{0} unpinned a message";
}

/// A channel's notification level after the person's choices
/// (`state.notifications.computeForChannel`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyLevel {
    All,
    Mention,
    None,
}

/// The account's presence (`status.presence`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    #[default]
    Online,
    Idle,
    Focus,
    Busy,
    Invisible,
}

/// The kind of channel a message is in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    SavedMessages,
    DirectMessage,
    Group,
    TextChannel,
}

/// Plugin rules (`notificationPolicy()`); the desktop app has none: default
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NotificationPolicy {
    pub suppress: bool,
    pub hide_preview: bool,
    pub mute_sound: bool,
}

/// Facts about a new message, in the order the web checks them
#[derive(Clone, Debug)]
pub struct MessageFacts<'a> {
    pub self_id: Option<&'a str>,
    pub author_id: Option<&'a str>,
    pub channel_id: &'a str,
    /// Channel open on screen
    pub viewing_channel_id: Option<&'a str>,
    /// Window has focus (`pageFocused()`)
    pub focused: bool,
    /// Window is visible (not minimised/hidden)
    pub visible: bool,
    /// `author.relationship === "Blocked"`
    pub author_blocked: bool,
    /// `isIgnored(authorId)` (ignored.rs)
    pub author_ignored: bool,
    /// The channel is known; `None` = not loaded yet (no notification)
    pub channel: Option<ChannelKind>,
    /// `state.notifications.isMuted(channel)`
    pub channel_muted: bool,
    /// `isPendingRequest(channel)` (shield.rs)
    pub pending_request: bool,
    /// `state.notifications.mentionsForNotification(message, selfId)`
    pub mentioned: bool,
    /// `state.notifications.computeForChannel(channel)`
    pub level: NotifyLevel,
    pub presence: Presence,
}

/// Why a message stays quiet (no notification, no sound)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    OwnOrReading,
    Blocked,
    Ignored,
    UnknownChannel,
    Muted,
    PendingRequest,
    LevelNone,
    NotMentioned,
    Busy,
    Focus,
    SavedMessages,
}

/// Whether a new message notifies, before the permission gate
/// ([`permission_gate`]). `Ok(())` = build and show it.
pub fn should_notify(f: &MessageFacts<'_>) -> Result<(), Quiet> {
    if skip_desktop_notification(&SkipInput {
        self_id: f.self_id,
        author_id: f.author_id,
        channel_id: f.channel_id,
        viewing_channel_id: f.viewing_channel_id,
        focused: f.focused,
        visible: f.visible,
    }) {
        return Err(Quiet::OwnOrReading);
    }
    if f.author_blocked {
        return Err(Quiet::Blocked);
    }
    if f.author_ignored {
        return Err(Quiet::Ignored);
    }
    let Some(kind) = f.channel else {
        return Err(Quiet::UnknownChannel);
    };
    if f.channel_muted {
        return Err(Quiet::Muted);
    }
    if f.pending_request {
        return Err(Quiet::PendingRequest);
    }
    match f.level {
        NotifyLevel::None => return Err(Quiet::LevelNone),
        NotifyLevel::Mention if !f.mentioned => return Err(Quiet::NotMentioned),
        _ => {}
    }
    if f.presence == Presence::Busy {
        return Err(Quiet::Busy);
    }
    if f.presence == Presence::Focus && !f.mentioned {
        return Err(Quiet::Focus);
    }
    if kind == ChannelKind::SavedMessages {
        return Err(Quiet::SavedMessages);
    }
    Ok(())
}

/// After the title and body were built: no notification and no sound
/// without permission, or in a side window (the main window does them).
pub fn permission_gate(
    is_side_window: bool,
    system_permission_granted: bool,
    desktop_state: NotificationPermissionState,
) -> bool {
    !is_side_window
        && system_permission_granted
        && desktop_state == NotificationPermissionState::Allowed
}

/// `FSI + text + PDI`: each name reads in its own direction
pub fn isolate(text: Option<&str>) -> String {
    let mut out = String::new();
    out.push(FSI);
    out.push_str(text.unwrap_or(""));
    out.push(PDI);
    out
}

/// The notification's title (not translated: names only). `None` for a
/// group message of the system user without a group name, as the web's
/// `title` is then `undefined`; `SavedMessages` never notifies.
pub fn notification_title(
    kind: ChannelKind,
    username: Option<&str>,
    author_id: Option<&str>,
    channel_name: Option<&str>,
    server_name: Option<&str>,
) -> Option<String> {
    match kind {
        ChannelKind::SavedMessages => None,
        ChannelKind::DirectMessage => Some(format!("@{}", isolate(username))),
        ChannelKind::Group => {
            if author_id == Some(SYSTEM_USER_ID) {
                channel_name.map(str::to_owned)
            } else {
                Some(format!(
                    "@{} - {}",
                    isolate(username),
                    isolate(channel_name)
                ))
            }
        }
        ChannelKind::TextChannel => Some(format!(
            "@{} (#{}, {})",
            isolate(username),
            isolate(channel_name),
            isolate(server_name)
        )),
    }
}

/// A person named in a system message (`username`, `avatarURL`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    pub username: Option<String>,
    pub avatar_url: Option<String>,
}

/// The system messages a notification describes
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemMessage {
    Text {
        content: String,
    },
    UserAdded {
        user: Who,
        by: Who,
    },
    UserRemove {
        user: Who,
        by: Who,
    },
    UserJoined {
        user: Who,
    },
    UserLeft {
        user: Who,
    },
    UserKicked {
        user: Who,
    },
    UserBanned {
        user: Who,
    },
    ChannelRenamed {
        by: Who,
    },
    ChannelDescriptionChanged {
        by: Who,
    },
    ChannelIconChanged {
        by: Who,
    },
    ChannelOwnershipChanged {
        from: Who,
        to: Who,
    },
    MessagePinned {
        by: Who,
    },
    MessageUnpinned {
        by: Who,
    },
    /// Any other type: no body, no icon
    Other,
}

/// Text to show: plain (the message's own) or a msgid with `{0}`, `{1}` args
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyText {
    Plain(String),
    Msgid { id: &'static str, args: Vec<String> },
}

impl NotifyText {
    fn id(id: &'static str, args: &[Option<&String>]) -> Self {
        // `${undefined}` in a template literal reads "undefined"
        NotifyText::Msgid {
            id,
            args: args
                .iter()
                .map(|a| a.cloned().unwrap_or_else(|| "undefined".to_owned()))
                .collect(),
        }
    }
}

/// The message as far as the body needs it
#[derive(Clone, Debug, Default)]
pub struct MessageBodyFacts<'a> {
    /// End-to-end encrypted (0023): the text never goes to the system
    pub e2ee: bool,
    /// Raw content (non-empty means "has content")
    pub content: Option<&'a str>,
    /// `contentPlain`: the content as plain text (markdown stripped, mentions as names)
    pub content_plain: Option<&'a str>,
    /// Author's avatar URL (`message.avatarURL`)
    pub avatar_url: Option<&'a str>,
    pub system: Option<&'a SystemMessage>,
    pub attachments: usize,
}

/// `(body, icon)` of the notification; both may be missing.
pub fn notification_body(m: &MessageBodyFacts<'_>) -> (Option<NotifyText>, Option<String>) {
    let avatar = m.avatar_url.map(str::to_owned);
    if m.e2ee {
        return (Some(NotifyText::id(msg::ENCRYPTED, &[])), avatar);
    }
    if m.content.is_some_and(|c| !c.is_empty()) {
        return (
            Some(NotifyText::Plain(
                m.content_plain.unwrap_or_default().to_owned(),
            )),
            avatar,
        );
    }
    if let Some(system) = m.system {
        use SystemMessage as S;
        let one = |id, w: &Who| {
            (
                Some(NotifyText::id(id, &[w.username.as_ref()])),
                w.avatar_url.clone(),
            )
        };
        return match system {
            S::Text { content } => (Some(NotifyText::Plain(content.clone())), None),
            S::UserAdded { user, by } => (
                Some(NotifyText::id(
                    msg::USER_ADDED,
                    &[user.username.as_ref(), by.username.as_ref()],
                )),
                user.avatar_url.clone(),
            ),
            S::UserRemove { user, by } => (
                Some(NotifyText::id(
                    msg::USER_REMOVE,
                    &[user.username.as_ref(), by.username.as_ref()],
                )),
                user.avatar_url.clone(),
            ),
            S::UserJoined { user } => one(msg::USER_JOINED, user),
            S::UserLeft { user } => one(msg::USER_LEFT, user),
            S::UserKicked { user } => one(msg::USER_KICKED, user),
            S::UserBanned { user } => one(msg::USER_BANNED, user),
            S::ChannelRenamed { by } => one(msg::CHANNEL_RENAMED, by),
            S::ChannelDescriptionChanged { by } => one(msg::CHANNEL_DESCRIPTION, by),
            S::ChannelIconChanged { by } => one(msg::CHANNEL_ICON, by),
            S::ChannelOwnershipChanged { from, to } => (
                Some(NotifyText::id(
                    msg::OWNERSHIP,
                    &[from.username.as_ref(), to.username.as_ref()],
                )),
                from.avatar_url.clone(),
            ),
            S::MessagePinned { by } => one(msg::PINNED, by),
            S::MessageUnpinned { by } => one(msg::UNPINNED, by),
            S::Other => (None, None),
        };
    }
    if m.attachments > 0 {
        return (
            Some(NotifyText::Msgid {
                id: msg::SENT_ATTACHMENTS,
                args: vec![m.attachments.to_string()],
            }),
            None,
        );
    }
    (None, None)
}

/// Streamer mode keeps DM and group messages off the screen; plugins may
/// hide every preview.
pub fn hide_preview(policy: &NotificationPolicy, streamer_mode: bool, kind: ChannelKind) -> bool {
    policy.hide_preview
        || (streamer_mode && matches!(kind, ChannelKind::DirectMessage | ChannelKind::Group))
}

/// The notification the app shows
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub title: String,
    /// `New message` when the preview is hidden; else the body (may be empty)
    pub body: Option<NotifyText>,
    /// Person's picture (the app applies its default avatar / PNG drawing)
    pub icon: Option<String>,
    /// First image attachment's preview, unless the preview is hidden
    pub image: Option<String>,
    /// The conversation: a newer message replaces it; closed on read
    pub tag: String,
    /// Whether the message sound plays
    pub sound: bool,
    /// The desktop overlay picture: https only
    pub overlay_avatar: String,
}

/// Everything after [`should_notify`] and [`permission_gate`] passed.
/// `None` when the plugin policy suppresses it (no sound either), or the
/// title is missing (the web would show "undefined"; see report).
#[allow(clippy::too_many_arguments)]
pub fn build_notification(
    title: Option<String>,
    body: Option<NotifyText>,
    icon: Option<String>,
    first_image_preview: Option<String>,
    channel_id: &str,
    kind: ChannelKind,
    policy: &NotificationPolicy,
    streamer_mode: bool,
) -> Option<Shown> {
    if policy.suppress {
        return None;
    }
    let hidden = hide_preview(policy, streamer_mode, kind);
    let overlay_avatar = icon
        .as_deref()
        .filter(|i| i.starts_with("https://"))
        .unwrap_or("")
        .to_owned();
    Some(Shown {
        title: title?,
        body: if hidden {
            Some(NotifyText::id(msg::NEW_MESSAGE, &[]))
        } else {
            body
        },
        icon,
        image: if hidden { None } else { first_image_preview },
        tag: channel_id.to_owned(),
        sound: !policy.mute_sound,
        overlay_avatar,
    })
}

// ---- the controller (`useNotifications`) ----

/// The two stored switches (`settings.desktopNotificationsState`,
/// `settings.pushNotificationsState`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NotificationSwitches {
    pub desktop: NotificationPermissionState,
    pub push: NotificationPermissionState,
}

/// `notificationStateMismatch`: a switch says allowed but the system
/// permission is gone. `system_granted` = no Notification API, or granted.
pub fn notification_state_mismatch(s: NotificationSwitches, system_granted: bool) -> bool {
    let allowed = s.desktop == NotificationPermissionState::Allowed
        || s.push == NotificationPermissionState::Allowed;
    allowed && !system_granted
}

/// `initNotifications`: whether to ask for permission at the first click
pub fn init_needs_request(s: NotificationSwitches, system_granted: bool) -> bool {
    s.desktop == NotificationPermissionState::Default
        || notification_state_mismatch(s, system_granted)
}

/// `onDeny`: both switches reset to "denied" (`resetNotificationsState`)
/// and the push subscription is removed. `show_modal` shows [`msg::DENIED`].
pub fn on_deny(s: &mut NotificationSwitches) {
    s.desktop = NotificationPermissionState::Denied;
    s.push = NotificationPermissionState::Denied;
}

/// What the app does next after a switch change
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextStep {
    /// Ask the system for permission, then call the `*_after_request` fn
    RequestPermission,
    /// Done; nothing to ask
    Done,
    /// Remove the push subscription (`POST /push/unsubscribe`)
    KillPush,
}

/// `toggleNotificationPermission`, first half
pub fn toggle_notification(s: &mut NotificationSwitches) -> NextStep {
    if s.desktop != NotificationPermissionState::Allowed {
        NextStep::RequestPermission
    } else {
        s.desktop = NotificationPermissionState::Denied;
        NextStep::Done
    }
}

/// `toggleNotificationPermission`, after the system answered. `false` =
/// denied: call [`on_deny`] (and show [`msg::DENIED`] when asked to).
pub fn toggle_notification_after_request(s: &mut NotificationSwitches, granted: bool) -> bool {
    if granted {
        s.desktop = NotificationPermissionState::Allowed;
    } else {
        on_deny(s);
    }
    granted
}

/// `enablePushSubscription`: the desktop app has no push service (it showed
/// "Failed to enable push notifications" on its first start). Returns
/// whether the app must subscribe now.
pub fn enable_push_subscription(s: &mut NotificationSwitches, is_desktop_app: bool) -> bool {
    if is_desktop_app {
        return false;
    }
    s.push = NotificationPermissionState::Allowed;
    true
}

/// Subscribing failed: show [`msg::PUSH_FAILED`], switch back to default
pub fn push_subscription_failed(s: &mut NotificationSwitches) {
    s.push = NotificationPermissionState::Default;
}

/// `togglePushPermission`, first half
pub fn toggle_push(s: &mut NotificationSwitches) -> NextStep {
    if s.push != NotificationPermissionState::Allowed {
        NextStep::RequestPermission
    } else {
        s.push = NotificationPermissionState::Denied;
        NextStep::KillPush
    }
}

/// `refreshPushSubscription`: send this device's subscription again at start
pub fn should_refresh_push(
    s: NotificationSwitches,
    is_desktop_app: bool,
    system_granted: bool,
) -> bool {
    !is_desktop_app && s.push == NotificationPermissionState::Allowed && system_granted
}

/// `sendTestNotification` result
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TestResult {
    Shown,
    Pushed,
    Denied,
    Unsupported,
    Failed,
}

/// After the test notification was shown (`shown_ok`): whether to also ask
/// the server for a test push (`POST /push/test` with [`PushTestBody`]).
pub fn test_wants_push(
    shown_ok: bool,
    s: NotificationSwitches,
    is_desktop_app: bool,
) -> Result<bool, TestResult> {
    if !shown_ok {
        return Err(TestResult::Failed);
    }
    Ok(!is_desktop_app && s.push == NotificationPermissionState::Allowed)
}

/// `POST /push/subscribe`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushSubscribeBody {
    pub endpoint: String,
    /// base64url of the key
    pub p256dh: String,
    /// base64url of the auth secret
    pub auth: String,
}

/// `POST /push/test`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushTestBody {
    pub title: String,
    pub body: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use NotificationPermissionState as P;

    fn facts() -> MessageFacts<'static> {
        MessageFacts {
            self_id: Some("ME"),
            author_id: Some("OTHER"),
            channel_id: "C1",
            viewing_channel_id: Some("C2"),
            focused: true,
            visible: true,
            author_blocked: false,
            author_ignored: false,
            channel: Some(ChannelKind::TextChannel),
            channel_muted: false,
            pending_request: false,
            mentioned: false,
            level: NotifyLevel::All,
            presence: Presence::Online,
        }
    }

    #[test]
    fn order_of_quiet_reasons() {
        assert_eq!(should_notify(&facts()), Ok(()));
        let own = MessageFacts {
            author_id: Some("ME"),
            author_blocked: true,
            ..facts()
        };
        assert_eq!(should_notify(&own), Err(Quiet::OwnOrReading));
        assert_eq!(
            should_notify(&MessageFacts {
                author_blocked: true,
                ..facts()
            }),
            Err(Quiet::Blocked)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                author_ignored: true,
                ..facts()
            }),
            Err(Quiet::Ignored)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                channel: None,
                ..facts()
            }),
            Err(Quiet::UnknownChannel)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                channel_muted: true,
                ..facts()
            }),
            Err(Quiet::Muted)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                pending_request: true,
                ..facts()
            }),
            Err(Quiet::PendingRequest)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                level: NotifyLevel::None,
                mentioned: true,
                ..facts()
            }),
            Err(Quiet::LevelNone)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                level: NotifyLevel::Mention,
                ..facts()
            }),
            Err(Quiet::NotMentioned)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                level: NotifyLevel::Mention,
                mentioned: true,
                ..facts()
            }),
            Ok(())
        );
    }

    #[test]
    fn presence_rules() {
        let busy = MessageFacts {
            presence: Presence::Busy,
            mentioned: true,
            ..facts()
        };
        assert_eq!(should_notify(&busy), Err(Quiet::Busy));
        assert_eq!(
            should_notify(&MessageFacts {
                presence: Presence::Focus,
                ..facts()
            }),
            Err(Quiet::Focus)
        );
        assert_eq!(
            should_notify(&MessageFacts {
                presence: Presence::Focus,
                mentioned: true,
                ..facts()
            }),
            Ok(())
        );
        // invisible still notifies on the web
        assert_eq!(
            should_notify(&MessageFacts {
                presence: Presence::Invisible,
                ..facts()
            }),
            Ok(())
        );
        assert_eq!(
            should_notify(&MessageFacts {
                channel: Some(ChannelKind::SavedMessages),
                ..facts()
            }),
            Err(Quiet::SavedMessages)
        );
    }

    #[test]
    fn titles_isolate_each_name() {
        assert_eq!(
            notification_title(ChannelKind::DirectMessage, Some("ali"), None, None, None).unwrap(),
            "@\u{2068}ali\u{2069}"
        );
        assert_eq!(
            notification_title(ChannelKind::Group, Some("ali"), Some("A"), Some("g"), None)
                .unwrap(),
            "@\u{2068}ali\u{2069} - \u{2068}g\u{2069}"
        );
        assert_eq!(
            notification_title(
                ChannelKind::Group,
                None,
                Some(SYSTEM_USER_ID),
                Some("g"),
                None
            )
            .unwrap(),
            "g"
        );
        assert_eq!(
            notification_title(
                ChannelKind::TextChannel,
                Some("ali"),
                None,
                Some("general"),
                Some("S")
            )
            .unwrap(),
            "@\u{2068}ali\u{2069} (#\u{2068}general\u{2069}, \u{2068}S\u{2069})"
        );
    }

    #[test]
    fn bodies() {
        let enc = MessageBodyFacts {
            e2ee: true,
            content: Some("secret"),
            avatar_url: Some("a"),
            ..Default::default()
        };
        assert_eq!(
            notification_body(&enc).0,
            Some(NotifyText::Msgid {
                id: msg::ENCRYPTED,
                args: vec![]
            })
        );
        let text = MessageBodyFacts {
            content: Some("**hi**"),
            content_plain: Some("hi"),
            avatar_url: Some("a"),
            ..Default::default()
        };
        assert_eq!(
            notification_body(&text),
            (Some(NotifyText::Plain("hi".into())), Some("a".into()))
        );
        let sys = SystemMessage::UserAdded {
            user: Who {
                username: Some("u".into()),
                avatar_url: Some("ua".into()),
            },
            by: Who {
                username: Some("b".into()),
                avatar_url: None,
            },
        };
        let m = MessageBodyFacts {
            system: Some(&sys),
            ..Default::default()
        };
        assert_eq!(
            notification_body(&m),
            (
                Some(NotifyText::Msgid {
                    id: msg::USER_ADDED,
                    args: vec!["u".into(), "b".into()]
                }),
                Some("ua".into())
            )
        );
        let files = MessageBodyFacts {
            attachments: 3,
            avatar_url: Some("a"),
            ..Default::default()
        };
        assert_eq!(
            notification_body(&files),
            (
                Some(NotifyText::Msgid {
                    id: msg::SENT_ATTACHMENTS,
                    args: vec!["3".into()]
                }),
                None
            )
        );
        assert_eq!(
            notification_body(&MessageBodyFacts::default()),
            (None, None)
        );
    }

    #[test]
    fn preview_hidden_in_streamer_mode_for_dms() {
        let p = NotificationPolicy::default();
        let shown = build_notification(
            Some("t".into()),
            Some(NotifyText::Plain("b".into())),
            Some("http://x".into()),
            Some("img".into()),
            "C1",
            ChannelKind::DirectMessage,
            &p,
            true,
        )
        .unwrap();
        assert_eq!(
            shown.body,
            Some(NotifyText::Msgid {
                id: msg::NEW_MESSAGE,
                args: vec![]
            })
        );
        assert_eq!(shown.image, None);
        assert_eq!(shown.overlay_avatar, "");
        assert!(shown.sound);
        assert!(!hide_preview(&p, true, ChannelKind::TextChannel));
        let suppress = NotificationPolicy {
            suppress: true,
            ..p
        };
        assert!(
            build_notification(
                Some("t".into()),
                None,
                None,
                None,
                "C",
                ChannelKind::Group,
                &suppress,
                false
            )
            .is_none()
        );
    }

    #[test]
    fn permission_and_switches() {
        assert!(permission_gate(false, true, P::Allowed));
        assert!(!permission_gate(true, true, P::Allowed));
        assert!(!permission_gate(false, true, P::Default));
        let mut s = NotificationSwitches {
            desktop: P::Allowed,
            push: P::Default,
        };
        assert!(notification_state_mismatch(s, false));
        assert!(!notification_state_mismatch(s, true));
        assert!(init_needs_request(NotificationSwitches::default(), true));
        assert_eq!(toggle_notification(&mut s), NextStep::Done);
        assert_eq!(s.desktop, P::Denied);
        assert_eq!(toggle_notification(&mut s), NextStep::RequestPermission);
        assert!(!toggle_notification_after_request(&mut s, false));
        assert_eq!(
            s,
            NotificationSwitches {
                desktop: P::Denied,
                push: P::Denied
            }
        );
        assert!(!enable_push_subscription(&mut s, true));
        assert_eq!(s.push, P::Denied);
        assert!(enable_push_subscription(&mut s, false));
        assert_eq!(toggle_push(&mut s), NextStep::KillPush);
        assert_eq!(test_wants_push(false, s, true), Err(TestResult::Failed));
        assert_eq!(test_wants_push(true, s, true), Ok(false));
    }
}

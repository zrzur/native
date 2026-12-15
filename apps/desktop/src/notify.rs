//! Desktop notifications for new messages, with the web's rules: a direct
//! or group message, or a mention of me, one of my roles or everyone;
//! never my own messages, never while "Do not disturb" is on, and not for
//! the conversation that is open in a focused window.

use std::sync::atomic::{AtomicBool, Ordering};

use zrzur_core::Store;
use zrzur_core::models as v0;

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Reads the saved choice (Settings → Notifications) at start.
pub fn init() {
    let off = std::fs::read_to_string(crate::session::data_dir().join("notifications")).is_ok_and(|v| v.trim() == "off");
    ENABLED.store(!off, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    let dir = crate::session::data_dir();
    let _ = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("notifications"), if on { "on" } else { "off" }));
}

/// What to show for `message`, or `None` when it should stay quiet.
pub fn for_message(store: &Store, message: &v0::Message, open_channel: Option<&str>, focused: bool) -> Option<(String, String)> {
    if !enabled() {
        return None;
    }
    let me = store.me.as_deref()?;
    if message.author == me || message.system.is_some() {
        return None;
    }
    if focused && open_channel == Some(message.channel.as_str()) {
        return None;
    }
    let busy = store
        .me()
        .and_then(|u| u.status.as_ref())
        .and_then(|s| s.presence.as_ref())
        .is_some_and(|p| matches!(p, v0::Presence::Busy | v0::Presence::Invisible));
    if busy {
        return None;
    }
    let channel = store.channels.get(&message.channel)?;
    let private = matches!(channel, v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. });
    let content = message.content.as_deref().unwrap_or_default();
    let mentioned = message.mentions.as_ref().is_some_and(|m| m.iter().any(|u| u == me))
        || content.contains("@everyone")
        || content.contains("@online")
        || mentions_my_role(store, channel, message);
    if !private && !mentioned {
        return None;
    }

    let server = match channel {
        v0::Channel::TextChannel { server, .. } => Some(server.as_str()),
        _ => None,
    };
    let author = match &message.masquerade {
        Some(v0::Masquerade { name: Some(name), .. }) => name.clone(),
        _ => store.display_name(&message.author, server),
    };
    let title = match channel {
        v0::Channel::TextChannel { name, server, .. } => {
            let server_name = store.servers.get(server).map(|s| s.name.as_str()).unwrap_or_default();
            format!("{author} (#{name}, {server_name})")
        }
        v0::Channel::Group { name, .. } => format!("{author} ({name})"),
        _ => author,
    };
    let mut body = zrzur_markdown::parse(content).plain_text();
    if body.trim().is_empty() {
        body = message
            .attachments
            .as_ref()
            .and_then(|a| a.first())
            .map(|f| f.filename.clone())
            .unwrap_or_default();
    }
    Some((title, truncate(&body, 160)))
}

fn mentions_my_role(store: &Store, channel: &v0::Channel, message: &v0::Message) -> bool {
    let (Some(roles), v0::Channel::TextChannel { server, .. }) = (&message.role_mentions, channel) else { return false };
    let Some(me) = store.me.as_deref() else { return false };
    store.members.get(&(server.clone(), me.to_owned())).is_some_and(|m| m.roles.iter().any(|r| roles.contains(r)))
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

/// Shows the notification without holding up the window.
pub fn show(title: String, body: String) {
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&title).body(&body).appname("Zrzur");
        // shown under "Zrzur" with its icon (platform/identity.rs registers the id)
        #[cfg(windows)]
        n.app_id(crate::platform::identity::APP_ID);
        if let Err(e) = n.show() {
            log::warn!("notification not shown: {e}");
        }
    });
}

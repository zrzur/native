//! Port of `components/client/pageNotification.ts`.
//!
//! The rules of showing a notification from the app: how it was shown, the
//! notifications remembered per conversation (closed once it is read, here
//! or on another device), the stored permission state and its repair.
//!
//! Native: there is no service worker; the app builds the system
//! notification itself ("page"). `with_default_avatar` (sampleAvatars, a UI
//! file) and drawing an SVG picture as PNG stay in the app; this module only
//! says when a picture is an SVG ([`is_svg_picture`]).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// As stored in settings (`notifications:desktop`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationPermissionState {
    #[default]
    Default,
    Denied,
    Allowed,
    Unsupported,
}

impl NotificationPermissionState {
    /// The stored string (`"default"`, ...)
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Denied => "denied",
            Self::Allowed => "allowed",
            Self::Unsupported => "unsupported",
        }
    }

    /// Lenient read of the stored string
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "default" => Self::Default,
            "denied" => Self::Denied,
            "allowed" => Self::Allowed,
            "unsupported" => Self::Unsupported,
            _ => return None,
        })
    }
}

/// How `showPageNotification` showed one
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownVia {
    /// Built in the page (desktop browsers, the desktop app)
    Page,
    /// Through the service worker (phones)
    Worker,
    None,
}

/// The order of `showPageNotification`: the page's own notification first;
/// when it is missing or refused, the service worker's, if registered and
/// it did not fail.
///
/// - `page`: `None` no constructor, `Some(true)` built, `Some(false)` refused
/// - `worker`: `None` no registration, `Some(ok)` whether `showNotification` worked
pub fn shown_via(page: Option<bool>, worker: Option<bool>) -> ShownVia {
    if page == Some(true) {
        return ShownVia::Page;
    }
    match worker {
        Some(true) => ShownVia::Worker,
        _ => ShownVia::None,
    }
}

/// How many notifications a busy conversation keeps (newest)
pub const SHOWN_PER_TAG: usize = 20;

/// Notifications built in this app, by tag (the conversation's id). `T` is
/// the app's handle of a shown notification.
#[derive(Debug)]
pub struct ShownNotifications<T> {
    shown: HashMap<String, Vec<T>>,
}

impl<T> Default for ShownNotifications<T> {
    fn default() -> Self {
        Self {
            shown: HashMap::new(),
        }
    }
}

impl<T> ShownNotifications<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remembers a shown notification; without a tag nothing is kept. Returns
    /// the handles that dropped out (older than the newest [`SHOWN_PER_TAG`]).
    pub fn remember(&mut self, tag: Option<&str>, notification: T) -> Vec<T> {
        let Some(tag) = tag.filter(|t| !t.is_empty()) else {
            return Vec::new();
        };
        let list = self.shown.entry(tag.to_owned()).or_default();
        list.push(notification);
        let extra = list.len().saturating_sub(SHOWN_PER_TAG);
        list.drain(..extra).collect()
    }

    /// `closeNotificationsFor`: the conversation was read; takes its
    /// notifications so the app closes them (the count is what was closed).
    pub fn close_for(&mut self, tag: &str) -> Vec<T> {
        self.shown.remove(tag).unwrap_or_default()
    }
}

/// Whether this browser can show notifications, after the page tried to
/// build a test one. A refused constructor alone does not mean no: phones
/// show them through the service worker.
pub fn can_notify_after_probe(probe_threw: bool, has_service_worker: bool) -> bool {
    !probe_threw || has_service_worker
}

/// Until 26.3, a phone whose browser refused the test notification was
/// stored as "unsupported" for good. Such a phone starts over from "default".
pub fn repaired_desktop_state(
    stored: NotificationPermissionState,
    has_notification: bool,
    has_service_worker: bool,
) -> NotificationPermissionState {
    if stored == NotificationPermissionState::Unsupported && has_notification && has_service_worker
    {
        NotificationPermissionState::Default
    } else {
        stored
    }
}

/// `/\.svg(?:[?#]|$)/i`: a picture system notifications cannot show, drawn
/// as a 128 px PNG first (`notificationPicture`).
pub fn is_svg_picture(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(".svg") {
        let end = from + at + 4;
        match lower[end..].chars().next() {
            None | Some('?') | Some('#') => return true,
            _ => from = end,
        }
    }
    false
}

/// Size of the PNG an SVG picture is drawn at
pub const PICTURE_SIZE: u32 = 128;

#[cfg(test)]
mod tests {
    use super::NotificationPermissionState as S;
    use super::*;

    #[test]
    fn shows_page_notification_where_allowed() {
        assert_eq!(shown_via(Some(true), Some(true)), ShownVia::Page);
    }

    #[test]
    fn falls_back_to_worker_when_constructor_refused() {
        assert_eq!(shown_via(Some(false), Some(true)), ShownVia::Worker);
    }

    #[test]
    fn nothing_shown_when_neither_way_exists() {
        assert_eq!(shown_via(None, None), ShownVia::None);
    }

    #[test]
    fn nothing_shown_when_worker_not_registered() {
        assert_eq!(shown_via(Some(false), None), ShownVia::None);
        assert_eq!(shown_via(None, Some(false)), ShownVia::None);
    }

    #[test]
    fn can_notify_after_probe_cases() {
        assert!(can_notify_after_probe(false, false));
        assert!(can_notify_after_probe(true, true));
        assert!(!can_notify_after_probe(true, false));
    }

    #[test]
    fn repaired_gives_phones_another_chance() {
        assert_eq!(
            repaired_desktop_state(S::Unsupported, true, true),
            S::Default
        );
    }

    #[test]
    fn repaired_keeps_unsupported_where_none_exist() {
        assert_eq!(
            repaired_desktop_state(S::Unsupported, false, true),
            S::Unsupported
        );
        assert_eq!(
            repaired_desktop_state(S::Unsupported, true, false),
            S::Unsupported
        );
    }

    #[test]
    fn repaired_leaves_other_choices() {
        for state in [S::Default, S::Allowed, S::Denied] {
            assert_eq!(repaired_desktop_state(state, true, true), state);
        }
    }

    #[test]
    fn closes_conversation_notifications_once_read() {
        let mut shown = ShownNotifications::new();
        for (i, tag) in ["R1", "R1", "R2"].iter().enumerate() {
            shown.remember(Some(tag), i);
        }
        assert_eq!(shown.close_for("R1").len(), 2);
        assert_eq!(shown.close_for("R1").len(), 0);
        assert_eq!(shown.close_for("R2").len(), 1);
    }

    #[test]
    fn keeps_newest_twenty_and_ignores_untagged() {
        let mut shown = ShownNotifications::new();
        assert!(shown.remember(None, 0).is_empty());
        for i in 0..25 {
            shown.remember(Some("C"), i);
        }
        let left = shown.close_for("C");
        assert_eq!(left.len(), 20);
        assert_eq!(left[0], 5);
    }

    #[test]
    fn svg_detection() {
        assert!(is_svg_picture("https://x/a.svg"));
        assert!(is_svg_picture("https://x/a.SVG?v=1"));
        assert!(is_svg_picture("/a.svg#x"));
        assert!(!is_svg_picture("https://x/a.svg.png"));
        assert!(!is_svg_picture("https://x/a.png"));
    }

    #[test]
    fn state_serde_is_lowercase() {
        assert_eq!(serde_json::to_string(&S::Allowed).unwrap(), "\"allowed\"");
        assert_eq!(S::parse("unsupported"), Some(S::Unsupported));
        assert_eq!(S::parse("x"), None);
    }
}

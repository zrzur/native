//! Port of `components/client/notificationRules.ts`.
//!
//! When a message must not raise a desktop notification or sound, and the
//! service-worker rules (which page handles a push, which page a tapped
//! notification goes to). Pure, so the app and its tests share one rule.

use serde_json::Value;

/// Input of [`skip_desktop_notification`]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkipInput<'a> {
    /// This account's user id
    pub self_id: Option<&'a str>,
    /// Author of the message
    pub author_id: Option<&'a str>,
    /// Channel of the message
    pub channel_id: &'a str,
    /// Channel open on screen, if any
    pub viewing_channel_id: Option<&'a str>,
    /// Whether the window has focus
    pub focused: bool,
    /// Whether the page (window) is visible
    pub visible: bool,
}

/// When a message must not raise a desktop notification or sound.
pub fn skip_desktop_notification(input: &SkipInput<'_>) -> bool {
    // your own messages, sent here or from another device, never notify you
    if let Some(me) = input.self_id
        && !me.is_empty()
        && input.author_id == Some(me)
    {
        return true;
    }
    // you are reading this channel right now
    input.viewing_channel_id == Some(input.channel_id) && input.focused && input.visible
}

/// An open page as the service worker sees it (`Client`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageClient {
    /// `"visible"`, `"hidden"`, ...
    pub visibility_state: String,
    pub focused: bool,
}

/// Service worker: whether an open page shows notifications itself, so a
/// web push must not show a second one. A visible or focused page is
/// connected and decides on its own (and knows which channel is open).
pub fn page_handles_push(clients: &[PageClient]) -> bool {
    clients
        .iter()
        .any(|client| client.visibility_state == "visible" || client.focused)
}

/// Message the service worker sends an open page after a notification tap
pub const NOTIFICATION_OPEN: &str = "NOTIFICATION_OPEN";

/// The page a tapped notification asks an open page to show, if the message
/// is one: only a path inside this app, never another site.
pub fn open_from_notification(data: &Value) -> Option<String> {
    let object = data.as_object()?;
    if object.get("type").and_then(Value::as_str) != Some(NOTIFICATION_OPEN) {
        return None;
    }
    let path = object.get("path")?.as_str()?;
    (path.starts_with('/') && !path.starts_with("//")).then(|| path.to_owned())
}

/// Service worker: which open page a tapped notification goes to (index into
/// `clients`). The one in front first, else a visible one, else any; none
/// means a new window.
pub fn page_for_notification(clients: &[PageClient]) -> Option<usize> {
    clients
        .iter()
        .position(|client| client.focused)
        .or_else(|| {
            clients
                .iter()
                .position(|client| client.visibility_state == "visible")
        })
        .or(if clients.is_empty() { None } else { Some(0) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ME: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAA";
    const OTHER: &str = "01ARZ3NDEKTSV4RRFFQ69G5FBB";

    fn base() -> SkipInput<'static> {
        SkipInput {
            self_id: Some(ME),
            author_id: Some(OTHER),
            channel_id: "C1",
            viewing_channel_id: Some("C2"),
            focused: true,
            visible: true,
        }
    }

    #[test]
    fn never_notifies_for_own_message() {
        assert!(skip_desktop_notification(&SkipInput {
            author_id: Some(ME),
            ..base()
        }));
        assert!(skip_desktop_notification(&SkipInput {
            author_id: Some(ME),
            focused: false,
            ..base()
        }));
    }

    #[test]
    fn skips_channel_looked_at_in_focused_visible_window() {
        assert!(skip_desktop_notification(&SkipInput {
            viewing_channel_id: Some("C1"),
            ..base()
        }));
    }

    #[test]
    fn notifies_open_channel_when_unfocused_or_hidden() {
        assert!(!skip_desktop_notification(&SkipInput {
            viewing_channel_id: Some("C1"),
            focused: false,
            ..base()
        }));
        assert!(!skip_desktop_notification(&SkipInput {
            viewing_channel_id: Some("C1"),
            visible: false,
            ..base()
        }));
    }

    #[test]
    fn notifies_for_someone_else_in_another_channel() {
        assert!(!skip_desktop_notification(&base()));
    }

    fn page(visibility: &str, focused: bool) -> PageClient {
        PageClient {
            visibility_state: visibility.into(),
            focused,
        }
    }

    #[test]
    fn page_handles_push_when_visible() {
        assert!(page_handles_push(&[page("visible", false)]));
        assert!(page_handles_push(&[page("hidden", true)]));
    }

    #[test]
    fn push_shown_when_no_page_or_all_background() {
        assert!(!page_handles_push(&[]));
        assert!(!page_handles_push(&[page("hidden", false)]));
    }

    #[test]
    fn open_from_notification_takes_app_path() {
        assert_eq!(
            open_from_notification(&json!({"type": NOTIFICATION_OPEN, "path": "/channel/C1"})),
            Some("/channel/C1".into())
        );
    }

    #[test]
    fn open_from_notification_ignores_others() {
        assert_eq!(
            open_from_notification(&json!({"type": "LANGUAGE", "path": "/x"})),
            None
        );
        assert_eq!(
            open_from_notification(&json!({"type": NOTIFICATION_OPEN, "path": "//evil.test/"})),
            None
        );
        assert_eq!(
            open_from_notification(
                &json!({"type": NOTIFICATION_OPEN, "path": "https://evil.test/"})
            ),
            None
        );
        assert_eq!(open_from_notification(&Value::Null), None);
        assert_eq!(open_from_notification(&json!("SKIP_WAITING")), None);
    }

    #[test]
    fn page_for_notification_prefers_front_then_visible_then_any() {
        let hidden = page("hidden", false);
        let visible = page("visible", false);
        let front = page("visible", true);
        assert_eq!(
            page_for_notification(&[hidden.clone(), visible.clone(), front]),
            Some(2)
        );
        assert_eq!(page_for_notification(&[hidden.clone(), visible]), Some(1));
        assert_eq!(page_for_notification(&[hidden]), Some(0));
    }

    #[test]
    fn page_for_notification_none_when_no_page() {
        assert_eq!(page_for_notification(&[]), None);
    }
}

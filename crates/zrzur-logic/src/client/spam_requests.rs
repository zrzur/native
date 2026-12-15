//! Port of `components/client/spamRequests.ts`.
//!
//! Spam folders (proposal 0026): a message or friend request from someone
//! who looks like a mass sender waits in a Spam folder. Nothing in the folder
//! notifies: no unread mark, no count on the app's icon or the Friends tab.
//!
//! The server marks them: a message request carries `requestSpam`; the
//! friend requests in the folder are read from [`SPAM_ROUTE`] on every
//! (re)connection ([`SpamRequests::wants_reload`] for Ready) and whenever a
//! new request comes in. A folder that can't be read keeps what was known.

use serde_json::Value;

use super::shield::is_pending_request;

/// `GET` the friend requests in the Spam folder (an array of user ids)
pub const SPAM_ROUTE: &str = "/users/@me/friend_requests/spam";

/// The friend requests in the Spam folder (the web's module-wide signal)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpamRequests {
    friends: Vec<String>,
}

impl SpamRequests {
    /// Whether this person's friend request waits in the Spam folder
    pub fn is_spam_friend_request(&self, user_id: Option<&str>) -> bool {
        user_id.is_some_and(|id| !id.is_empty() && self.friends.iter().any(|f| f == id))
    }

    /// Takes the folder's answer; anything but an array changes nothing.
    /// Non-string entries are dropped.
    pub fn take(&mut self, answer: &Value) -> bool {
        let Some(list) = answer.as_array() else {
            return false;
        };
        let mut ids: Vec<String> = Vec::new();
        for id in list.iter().filter_map(Value::as_str) {
            if !ids.iter().any(|i| i == id) {
                ids.push(id.to_owned());
            }
        }
        self.friends = ids;
        true
    }

    /// Whether a gateway event asks to read the folder again: a friend
    /// request came in (`UserRelationship` with `Incoming`)
    pub fn wants_reload(event: &Value) -> bool {
        event.get("type").and_then(Value::as_str) == Some("UserRelationship")
            && event.pointer("/user/relationship").and_then(Value::as_str) == Some("Incoming")
    }

    /// Signed out: nothing of the last account stays
    pub fn forget(&mut self) {
        self.friends.clear();
    }
}

/// Whether this conversation is a message request in the Spam folder
/// (`isSpamConversation`)
pub fn is_spam_conversation(
    kind: &str,
    is_message_request: bool,
    recipient_relationship: Option<&str>,
    request_spam: bool,
) -> bool {
    is_pending_request(kind, is_message_request, recipient_relationship) && request_spam
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dm(request: bool, spam: bool, relationship: &str) -> bool {
        is_spam_conversation("DirectMessage", request, Some(relationship), spam)
    }

    #[test]
    fn keeps_marked_request_apart_until_accepted() {
        assert!(dm(true, true, "None"));
        assert!(!dm(true, false, "None"));
        assert!(!dm(false, true, "None"));
        assert!(!dm(true, true, "Friend"));
    }

    #[test]
    fn reads_friend_requests_in_folder() {
        let mut s = SpamRequests::default();
        s.take(&json!(["A", 7, "B"]));
        assert!(s.is_spam_friend_request(Some("A")));
        assert!(s.is_spam_friend_request(Some("B")));
        assert!(!s.is_spam_friend_request(Some("C")));
        assert!(!s.is_spam_friend_request(None));
    }

    #[test]
    fn keeps_what_it_knew_when_unreadable() {
        let mut s = SpamRequests::default();
        s.take(&json!(["A"]));
        // a failed read never calls take; a bad answer changes nothing
        assert!(!s.take(&json!({"error": 1})));
        assert!(s.is_spam_friend_request(Some("A")));
    }

    #[test]
    fn reads_again_when_friend_request_comes_in() {
        assert!(!SpamRequests::wants_reload(
            &json!({"type": "UserRelationship", "user": {"relationship": "Friend"}})
        ));
        assert!(SpamRequests::wants_reload(
            &json!({"type": "UserRelationship", "user": {"relationship": "Incoming"}})
        ));
    }
}

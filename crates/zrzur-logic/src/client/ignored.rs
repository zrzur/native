//! Port of `components/client/ignored.ts`.
//!
//! Ignore (like Discord's): someone you ignore can still write to you and is
//! not told, but nothing of theirs notifies you. Their direct message counts
//! as muted (no unread mark, no count, no notification), goes to the bottom
//! of the list, and their messages fold into "Ignored message".
//!
//! Routes (not in the SDK's typed table): `GET /users/@me/ignored` on every
//! Ready, `PUT /users/{id}/ignore`, `DELETE /users/{id}/ignore`; each answers
//! `{ users: [...] }` → [`Ignored::take`]. Other sessions send the event
//! `IgnoredUpdate { users }` → [`Ignored::on_event`]. A list that can't be
//! read keeps what was known (do not call `take` on a failure).

use serde_json::Value;

/// The people ignored, oldest first (the web's module-wide signal; the app
/// keeps one per signed-in client and calls [`Ignored::forget`] on sign-out)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ignored {
    users: Vec<String>,
}

/// Route of the list
pub const LIST_ROUTE: &str = "/users/@me/ignored";

/// `PUT` (ignore) or `DELETE` (stop) this path
pub fn ignore_route(user_id: &str) -> String {
    format!("/users/{user_id}/ignore")
}

impl Ignored {
    /// `ignoredUsers()`
    pub fn users(&self) -> &[String] {
        &self.users
    }

    /// Whether this person is ignored
    pub fn is_ignored(&self, user_id: Option<&str>) -> bool {
        user_id.is_some_and(|id| !id.is_empty() && self.users.iter().any(|u| u == id))
    }

    /// A direct message with someone ignored: quiet like a muted one. `kind`
    /// is the channel type (`"DirectMessage"`, ...).
    pub fn is_ignored_conversation<'a>(
        &self,
        kind: &str,
        recipient_ids: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        if kind != "DirectMessage" || self.users.is_empty() {
            return false;
        }
        // nobody can ignore themselves: any ignored id is the other person
        recipient_ids
            .into_iter()
            .any(|id| self.is_ignored(Some(id)))
    }

    /// Takes an answer `{ users: [...] }`; anything else changes nothing.
    /// Returns whether the list was replaced.
    pub fn take(&mut self, answer: &Value) -> bool {
        let Some(users) = answer.get("users").and_then(Value::as_array) else {
            return false;
        };
        // a Set of the array: unique, first-seen order (non-strings kept by
        // the web too; they can never match an id, so they are dropped here)
        let mut list: Vec<String> = Vec::new();
        for id in users.iter().filter_map(Value::as_str) {
            if !list.iter().any(|u| u == id) {
                list.push(id.to_owned());
            }
        }
        self.users = list;
        true
    }

    /// A gateway event; only `IgnoredUpdate` counts
    pub fn on_event(&mut self, event: &Value) -> bool {
        event.get("type").and_then(Value::as_str) == Some("IgnoredUpdate") && self.take(event)
    }

    /// `toggleIgnore`: `(method, path)` of the request to send
    pub fn toggle_request(&self, user_id: &str) -> (&'static str, String) {
        if self.is_ignored(Some(user_id)) {
            ("DELETE", ignore_route(user_id))
        } else {
            ("PUT", ignore_route(user_id))
        }
    }

    /// Signed out: nothing of the last account stays
    pub fn forget(&mut self) {
        self.users.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The server's list, answering like the fake client of the web test
    struct Server(Vec<String>);
    impl Server {
        fn send(&mut self, (method, path): (&str, String)) -> Value {
            let id = path.split('/').nth(2).unwrap().to_owned();
            match method {
                "PUT" if !self.0.contains(&id) => self.0.push(id),
                "DELETE" => self.0.retain(|o| *o != id),
                _ => {}
            }
            json!({ "users": self.0 })
        }
    }

    #[test]
    fn ignores_and_undoes_from_same_place() {
        let mut server = Server(vec![]);
        let mut ignored = Ignored::default();
        ignored.take(&server.send(("PUT", ignore_route("B"))));
        assert!(ignored.is_ignored(Some("B")));
        assert_eq!(ignored.users(), ["B"]);
        let req = ignored.toggle_request("B");
        ignored.take(&server.send(req));
        assert!(!ignored.is_ignored(Some("B")));
    }

    #[test]
    fn quiets_only_conversation_with_ignored() {
        let mut ignored = Ignored::default();
        ignored.take(&json!({"users": ["B"]}));
        assert!(ignored.is_ignored_conversation("DirectMessage", ["me", "B"]));
        assert!(!ignored.is_ignored_conversation("DirectMessage", ["me", "C"]));
        // a group is not muted for one of its people
        assert!(!ignored.is_ignored_conversation("Group", ["me", "B"]));
    }

    #[test]
    fn follows_change_from_another_session() {
        let mut ignored = Ignored::default();
        ignored.on_event(&json!({"type": "IgnoredUpdate", "users": ["X", "Y"]}));
        assert_eq!(ignored.users(), ["X", "Y"]);
        ignored.on_event(&json!({"type": "SomethingElse", "users": []}));
        assert_eq!(ignored.users(), ["X", "Y"]);
    }

    #[test]
    fn bad_answer_keeps_list_and_forget_clears() {
        let mut ignored = Ignored::default();
        ignored.take(&json!({"users": ["A"]}));
        assert!(!ignored.take(&json!({"users": "A"})));
        assert!(ignored.is_ignored(Some("A")));
        assert!(!ignored.is_ignored(None));
        ignored.forget();
        assert!(ignored.users().is_empty());
    }
}

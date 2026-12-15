//! Port of `components/app/interface/saved/savedStore.ts`: the saved list
//! and reminders calls, and the little the app remembers between screens
//! (which messages are known to be saved, the reminders that came due while
//! the app was open). The app makes the calls; this builds their paths and
//! bodies and keeps the state.
//!
//! Routes (called by path on the web; `zrzur-core` routes.rs has
//! `home_saved`, `home_reminders` and the saved `DELETE`):
//! - `GET /users/@me/saved?limit=&before=&query=` → [`SavedPage`]
//! - `PUT /users/@me/saved/:message`, `DELETE /users/@me/saved/:message`
//! - `GET /users/@me/reminders` → [`RemindersAnswer`]
//! - `POST /users/@me/reminders` `{message, due_at}` → [`Reminder`]
//! - `PATCH /users/@me/reminders/:id` `{due_at}` → [`Reminder`]
//! - `DELETE /users/@me/reminders/:id`
//!
//! The messages and users an answer carries go into the app's caches
//! (`keep`), as with any other fetch.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::saved_model::ReminderLike;

/// `SavedEntry`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedEntry {
    pub message: String,
    pub channel: String,
    pub saved_at: i64,
    pub available: bool,
}

/// `Reminder`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    #[serde(rename = "_id")]
    pub id: String,
    pub message: String,
    pub channel: String,
    pub due_at: i64,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_at: Option<i64>,
    pub available: bool,
}

impl ReminderLike for Reminder {
    fn due_at(&self) -> i64 {
        self.due_at
    }
    fn delivered_at(&self) -> Option<i64> {
        self.delivered_at
    }
}

/// `SavedPage`: a page of the saved list, with the messages and users.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedPage {
    pub entries: Vec<SavedEntry>,
    pub total: u64,
    pub max: u64,
    #[serde(default)]
    pub messages: Vec<Value>,
    #[serde(default)]
    pub users: Vec<Value>,
}

/// `RemindersAnswer`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemindersAnswer {
    pub reminders: Vec<Reminder>,
    pub max_active: u64,
    pub max_active_plus: u64,
    #[serde(default)]
    pub messages: Vec<Value>,
    #[serde(default)]
    pub users: Vec<Value>,
}

/// `ReminderDueEvent`: the `MessageReminderDue` socket event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReminderDueEvent {
    pub reminder: Reminder,
    #[serde(default)]
    pub message: Option<Value>,
    #[serde(default)]
    pub user: Option<Value>,
}

impl ReminderDueEvent {
    /// Reads a socket event; `None` unless it is a `MessageReminderDue` with
    /// a reminder.
    pub fn from_event(event: &Value) -> Option<Self> {
        if event.get("type").and_then(Value::as_str) != Some("MessageReminderDue") {
            return None;
        }
        serde_json::from_value(event.clone()).ok()
    }
}

/// `fetchSaved`'s options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedQuery {
    pub before: Option<i64>,
    pub query: Option<String>,
    pub limit: Option<u32>,
}

/// The query parameters of `GET /users/@me/saved`, in the web's order
/// (limit, default 30; before; query when not empty).
pub fn saved_params(options: &SavedQuery) -> Vec<(&'static str, String)> {
    let mut params = vec![("limit", options.limit.unwrap_or(30).to_string())];
    if let Some(before) = options.before {
        params.push(("before", before.to_string()));
    }
    if let Some(q) = options.query.as_deref().filter(|q| !q.is_empty()) {
        params.push(("query", q.to_string()));
    }
    params
}

/// The body of `POST /users/@me/reminders` (`createReminder`).
pub fn create_reminder_body(message: &str, due_at_ms: i64) -> Value {
    json!({ "message": message, "due_at": due_at_ms })
}

/// The body of `PATCH /users/@me/reminders/:id` (`moveReminder`).
pub fn move_reminder_body(due_at_ms: i64) -> Value {
    json!({ "due_at": due_at_ms })
}

/// `messageOf`: the message id to read from the cache, when available.
pub fn message_of(message: &str, available: bool) -> Option<&str> {
    available.then_some(message)
}

/// The module's signals: saved ids, arrived reminders, the change counter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedState {
    /// insertion-ordered set of message ids known to be saved
    saved_ids: Vec<String>,
    arrived: Vec<Reminder>,
    /// `reminderChanges`: bumped when a reminder is set, moved or removed
    pub changes: u64,
}

impl SavedState {
    /// `isKnownSaved`
    pub fn is_known_saved(&self, id: &str) -> bool {
        self.saved_ids.iter().any(|x| x == id)
    }

    fn mark(&mut self, ids: &[String], saved: bool) {
        for id in ids {
            let has = self.is_known_saved(id);
            if saved && !has {
                self.saved_ids.push(id.clone());
            } else if !saved && has {
                self.saved_ids.retain(|x| x != id);
            }
        }
    }

    /// After `fetchSaved`: every entry of the page is known saved.
    pub fn fetched_saved(&mut self, page: &SavedPage) {
        let ids: Vec<String> = page.entries.iter().map(|e| e.message.clone()).collect();
        self.mark(&ids, true);
    }

    /// After `saveMessage` succeeded.
    pub fn saved(&mut self, id: &str) {
        self.mark(&[id.to_string()], true);
    }

    /// After `unsaveMessage` succeeded.
    pub fn unsaved(&mut self, id: &str) {
        self.mark(&[id.to_string()], false);
    }

    /// After `fetchReminders`: what the list holds replaces what arrived live.
    pub fn fetched_reminders(&mut self) {
        self.arrived.clear();
    }

    /// After `removeReminder` succeeded.
    pub fn removed_reminder(&mut self, id: &str) {
        self.arrived.retain(|r| r.id != id);
    }

    /// `arrivedReminders`: came due while the app was open, not looked at.
    pub fn arrived(&self) -> &[Reminder] {
        &self.arrived
    }

    /// `remindersChanged`
    pub fn reminders_changed(&mut self) {
        self.changes += 1;
    }

    /// `attachReminders`' event handler: a reminder came due. Returns the
    /// reminder for `onDue` (the notice); the app puts the event's message
    /// and user into its caches first.
    pub fn reminder_due(&mut self, event: &ReminderDueEvent) -> Reminder {
        let r = event.reminder.clone();
        self.arrived.retain(|x| x.id != r.id);
        self.arrived.insert(0, r.clone());
        self.reminders_changed();
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reminder(id: &str) -> Reminder {
        Reminder {
            id: id.into(),
            message: "M".into(),
            channel: "C".into(),
            due_at: 10,
            created_at: 1,
            delivered_at: None,
            available: true,
        }
    }

    #[test]
    fn params_like_the_web() {
        assert_eq!(
            saved_params(&SavedQuery::default()),
            vec![("limit", "30".to_string())]
        );
        let q = SavedQuery {
            before: Some(5),
            query: Some("hi".into()),
            limit: Some(10),
        };
        assert_eq!(
            saved_params(&q),
            vec![
                ("limit", "10".into()),
                ("before", "5".into()),
                ("query", "hi".into())
            ]
        );
        let empty = SavedQuery {
            query: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(saved_params(&empty).len(), 1);
        assert_eq!(
            create_reminder_body("M", 7),
            json!({"message": "M", "due_at": 7})
        );
        assert_eq!(move_reminder_body(7), json!({"due_at": 7}));
    }

    #[test]
    fn known_saved_follows_calls() {
        let mut s = SavedState::default();
        let page: SavedPage = serde_json::from_value(json!({
            "entries": [{"message": "a", "channel": "c", "saved_at": 1, "available": true}],
            "total": 1, "max": 100, "messages": [], "users": []
        }))
        .unwrap();
        s.fetched_saved(&page);
        assert!(s.is_known_saved("a"));
        s.unsaved("a");
        assert!(!s.is_known_saved("a"));
        s.saved("b");
        assert!(s.is_known_saved("b"));
    }

    #[test]
    fn due_reminders_arrive_newest_first() {
        let mut s = SavedState::default();
        let event = json!({"type": "MessageReminderDue", "reminder": reminder("r1")});
        let due = ReminderDueEvent::from_event(&event).unwrap();
        s.reminder_due(&due);
        s.reminder_due(&ReminderDueEvent {
            reminder: reminder("r2"),
            message: None,
            user: None,
        });
        s.reminder_due(&due);
        assert_eq!(
            s.arrived()
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["r1", "r2"]
        );
        assert_eq!(s.changes, 3);
        s.removed_reminder("r1");
        assert_eq!(s.arrived().len(), 1);
        s.fetched_reminders();
        assert!(s.arrived().is_empty());
        assert!(ReminderDueEvent::from_event(&json!({"type": "Other"})).is_none());
        assert!(ReminderDueEvent::from_event(&json!({"type": "MessageReminderDue"})).is_none());
        assert_eq!(message_of("m", false), None);
    }
}

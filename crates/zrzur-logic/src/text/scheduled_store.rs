//! Port of `components/app/interface/scheduled/scheduledStore.ts`: the
//! scheduled messages list the composer shows. The app makes the calls;
//! this keeps the list and builds the bodies.
//!
//! Routes (by path on the web):
//! - `GET /users/@me/scheduled_messages` → [`ScheduledAnswer`]
//! - `POST /users/@me/scheduled_messages` [`ScheduleData`] → `ScheduledMessage`
//! - `PATCH /users/@me/scheduled_messages/:id` [`ScheduledEdit`] → `ScheduledMessage`
//! - `DELETE /users/@me/scheduled_messages/:id`

use serde::{Deserialize, Serialize};

use super::scheduled_model::{SCHEDULE_MAX_DAYS, ScheduledMessage, ScheduledReply};

/// `ScheduledAnswer` (missing fields read as the web's fallbacks).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledAnswer {
    #[serde(default)]
    pub scheduled: Vec<ScheduledMessage>,
    #[serde(default)]
    pub max_pending: Option<u64>,
    #[serde(default)]
    pub max_days_ahead: Option<i64>,
}

/// The body of `scheduleMessage`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleData {
    pub channel: String,
    pub content: String,
    pub send_at: i64,
    pub silent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies: Option<Vec<ScheduledReply>>,
}

/// The body of `editScheduled` (only the fields given are sent).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silent: Option<bool>,
}

/// The module's signals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledStore {
    /// `scheduledMessages`: every scheduled message, as last fetched
    pub all: Vec<ScheduledMessage>,
    /// `scheduleMaxDays`: how far ahead the server allows, in days
    pub max_days: i64,
    /// the account the list was loaded for (`loadedFor`)
    loaded_for: Option<String>,
}

impl Default for ScheduledStore {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            max_days: SCHEDULE_MAX_DAYS,
            loaded_for: None,
        }
    }
}

impl ScheduledStore {
    /// `refreshScheduled`'s answer arrived.
    pub fn refreshed(&mut self, answer: &ScheduledAnswer) {
        self.all = answer.scheduled.clone();
        self.max_days = answer.max_days_ahead.unwrap_or(SCHEDULE_MAX_DAYS);
    }

    /// `loadScheduledOnce`: whether to fetch now for this account (once per
    /// account; call [`ScheduledStore::load_failed`] when the fetch fails).
    pub fn should_load(&mut self, user_id: Option<&str>) -> bool {
        let Some(who) = user_id.filter(|w| !w.is_empty()) else {
            return false;
        };
        if self.loaded_for.as_deref() == Some(who) {
            return false;
        }
        self.loaded_for = Some(who.to_string());
        true
    }

    /// The once-per-account fetch failed: the next mount asks again.
    pub fn load_failed(&mut self) {
        self.loaded_for = None;
    }

    /// `scheduleMessage`'s answer: put in (replacing one with the same id).
    pub fn scheduled(&mut self, made: ScheduledMessage) {
        self.all.retain(|m| m.id != made.id);
        self.all.push(made);
    }

    /// `editScheduled`'s answer.
    pub fn edited(&mut self, id: &str, edited: ScheduledMessage) {
        for m in self.all.iter_mut() {
            if m.id == id {
                *m = edited.clone();
            }
        }
    }

    /// `cancelScheduled` succeeded.
    pub fn cancelled(&mut self, id: &str) {
        self.all.retain(|m| m.id != id);
    }

    /// `resetScheduled`: tests and sign-out.
    pub fn reset(&mut self) {
        self.all.clear();
        self.loaded_for = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::scheduled_model::ScheduledState;
    use serde_json::json;

    fn make(id: &str, at: i64) -> ScheduledMessage {
        ScheduledMessage {
            id: id.into(),
            channel: "C".into(),
            send_at: at,
            created_at: 0,
            content: id.into(),
            replies: None,
            silent: false,
            state: ScheduledState::Pending,
            error: None,
        }
    }

    #[test]
    fn loads_once_per_account() {
        let mut s = ScheduledStore::default();
        assert!(!s.should_load(None));
        assert!(s.should_load(Some("u1")));
        assert!(!s.should_load(Some("u1")));
        s.load_failed();
        assert!(s.should_load(Some("u1")));
        assert!(s.should_load(Some("u2")));
        s.reset();
        assert!(s.should_load(Some("u2")));
    }

    #[test]
    fn list_follows_calls() {
        let mut s = ScheduledStore::default();
        let answer: ScheduledAnswer = serde_json::from_value(json!({"scheduled": []})).unwrap();
        s.refreshed(&answer);
        assert_eq!(s.max_days, 30);
        s.refreshed(&ScheduledAnswer {
            max_days_ahead: Some(7),
            ..answer
        });
        assert_eq!(s.max_days, 7);
        s.scheduled(make("a", 1));
        s.scheduled(make("b", 2));
        s.scheduled(make("a", 3));
        assert_eq!(
            s.all.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["b", "a"]
        );
        s.edited("b", make("b", 9));
        assert_eq!(s.all[0].send_at, 9);
        s.cancelled("a");
        assert_eq!(s.all.len(), 1);
    }

    #[test]
    fn bodies() {
        let edit = ScheduledEdit {
            send_at: Some(5),
            ..Default::default()
        };
        assert_eq!(serde_json::to_value(&edit).unwrap(), json!({"send_at": 5}));
        let data = ScheduleData {
            channel: "C".into(),
            content: "x".into(),
            send_at: 1,
            silent: false,
            replies: None,
        };
        assert_eq!(
            serde_json::to_value(&data).unwrap(),
            json!({"channel": "C", "content": "x", "send_at": 1, "silent": false})
        );
    }
}

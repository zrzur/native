//! Port of `components/app/interface/scheduled/scheduledModel.ts`: the rules
//! the app checks before scheduling a message (the server checks again).

use serde::{Deserialize, Serialize};

/// `SCHEDULE_MAX_DAYS`: how far ahead a message may be scheduled.
pub const SCHEDULE_MAX_DAYS: i64 = 30;
/// `SCHEDULE_MIN_AHEAD_MS`: the soonest a message may be scheduled.
pub const SCHEDULE_MIN_AHEAD_MS: i64 = 60_000;

/// `ScheduleProblem`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleProblem {
    Past,
    Far,
}

/// `scheduleProblem`: what is wrong with a time (ms), if anything. `None`
/// (no time, or an invalid one) is "past". `max_days`: the server's
/// `max_days_ahead` ([`SCHEDULE_MAX_DAYS`] by default).
pub fn schedule_problem(at_ms: Option<i64>, now_ms: i64, max_days: i64) -> Option<ScheduleProblem> {
    let Some(at) = at_ms else {
        return Some(ScheduleProblem::Past);
    };
    if at < now_ms + SCHEDULE_MIN_AHEAD_MS {
        return Some(ScheduleProblem::Past);
    }
    if at > now_ms + max_days * 24 * 60 * 60_000 {
        return Some(ScheduleProblem::Far);
    }
    None
}

/// A reply of a scheduled message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledReply {
    pub id: String,
    pub mention: bool,
}

/// `state` of a scheduled message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScheduledState {
    Pending,
    Sending,
    Failed,
}

/// `ScheduledMessage`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledMessage {
    #[serde(rename = "_id")]
    pub id: String,
    pub channel: String,
    pub send_at: i64,
    pub created_at: i64,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies: Option<Vec<ScheduledReply>>,
    pub silent: bool,
    pub state: ScheduledState,
    /// error code of a refused send
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `forChannel`: the scheduled messages of one channel, soonest first.
pub fn for_channel(all: &[ScheduledMessage], channel_id: &str) -> Vec<ScheduledMessage> {
    let mut list: Vec<ScheduledMessage> = all
        .iter()
        .filter(|m| m.channel == channel_id)
        .cloned()
        .collect();
    list.sort_by_key(|m| m.send_at);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-10T20:00:00Z
    const NOW: i64 = 1_796_932_800_000;
    fn minutes(n: f64) -> Option<i64> {
        Some(NOW + (n * 60_000.0) as i64)
    }

    #[test]
    fn at_least_a_minute_ahead() {
        let p = |at| schedule_problem(at, NOW, SCHEDULE_MAX_DAYS);
        assert_eq!(p(Some(NOW)), Some(ScheduleProblem::Past));
        assert_eq!(p(minutes(-5.0)), Some(ScheduleProblem::Past));
        assert_eq!(p(minutes(0.5)), Some(ScheduleProblem::Past));
        assert_eq!(p(minutes(1.0)), None);
        assert_eq!(p(None), Some(ScheduleProblem::Past));
    }

    #[test]
    fn within_the_allowed_days() {
        let day = 24.0 * 60.0;
        assert_eq!(schedule_problem(minutes(30.0 * day), NOW, 30), None);
        assert_eq!(
            schedule_problem(minutes(30.0 * day + 1.0), NOW, 30),
            Some(ScheduleProblem::Far)
        );
        assert_eq!(
            schedule_problem(minutes(3.0 * day), NOW, 2),
            Some(ScheduleProblem::Far)
        );
    }

    fn make(id: &str, channel: &str, send_at: i64) -> ScheduledMessage {
        ScheduledMessage {
            id: id.into(),
            channel: channel.into(),
            send_at,
            created_at: 0,
            content: id.into(),
            replies: None,
            silent: false,
            state: ScheduledState::Pending,
            error: None,
        }
    }

    #[test]
    fn channel_list_soonest_first() {
        let all = vec![make("b", "C1", 20), make("x", "C2", 5), make("a", "C1", 10)];
        let ids: Vec<_> = for_channel(&all, "C1").into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["a", "b"]);
        assert!(for_channel(&all, "C3").is_empty());
    }

    #[test]
    fn reads_the_api_shape() {
        let m: ScheduledMessage = serde_json::from_value(serde_json::json!({
            "_id": "S", "channel": "C", "send_at": 1, "created_at": 0, "content": "hi",
            "silent": true, "state": "Failed", "error": null
        }))
        .unwrap();
        assert_eq!(m.state, ScheduledState::Failed);
        assert_eq!(m.error, None);
    }
}

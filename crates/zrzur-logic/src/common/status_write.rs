//! Port of `components/common/lib/statusWrite.ts`: presence edits, the
//! status line, and the rate-limit retry of a status write (the waiting
//! itself is the app's timer; this decides).

use serde_json::Value;

use super::js::{is_ulid, js_trim};
use super::status_patch::{EditStatus, StatusEdit};

/// `statusRetryDelay`: how long to wait before retrying a failed write, only
/// for an explicit rate-limit answer (`retry_after`, ms): that plus 100 ms,
/// kept within 100..=60 000. A string error is read as JSON first.
pub fn status_retry_delay(error: &Value) -> Option<i64> {
    let parsed;
    let data = match error {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).ok()?;
            &parsed
        }
        other => other,
    };
    let value = data.as_object()?.get("retry_after")?.as_f64()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some((value + 100.0).clamp(100.0, 60_000.0) as i64)
}

/// `presencePatch`: only the presence (`Online`, `Idle`, `Focus`, `Busy`,
/// `Invisible`); sending the text back would replace its emoji and expiry
pub fn presence_patch(presence: &str) -> StatusEdit {
    StatusEdit {
        status: Some(EditStatus {
            presence: Some(presence.to_string()),
            ..Default::default()
        }),
        remove: None,
    }
}

/// `statusLine`: the emoji first (a custom emoji as its `:id:` code), then
/// the text; `None` when both are empty
pub fn status_line(emoji: Option<&str>, text: Option<&str>) -> Option<String> {
    let mark = emoji.filter(|e| !e.is_empty()).map(|e| {
        if is_ulid(e, false) {
            format!(":{e}:")
        } else {
            e.to_string()
        }
    });
    let text = text
        .map(js_trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    let line = [mark, text]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty()).then_some(line)
}

/// What to do after a failed write
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryStep {
    /// Show "retrying", wait this long, then write again
    Wait(i64),
    /// Give the error to the caller
    GiveUp,
}

/// `writeStatusWithRetry` without the timers: retry only explicit rate-limit
/// answers, at most `retries` times (web default 2; a long setup such as a
/// server template may allow more). Cancelling (the dialog closed) stops it.
#[derive(Clone, Debug)]
pub struct StatusWriteRetry {
    attempt: u32,
    retries: u32,
    cancelled: bool,
}

impl Default for StatusWriteRetry {
    fn default() -> Self {
        Self::new(2)
    }
}

impl StatusWriteRetry {
    pub fn new(retries: u32) -> Self {
        Self {
            attempt: 0,
            retries,
            cancelled: false,
        }
    }

    /// `signal.throwIfAborted()` before each write: false once cancelled
    pub fn may_write(&self) -> bool {
        !self.cancelled
    }

    /// The write failed with `error`
    pub fn on_failure(&mut self, error: &Value) -> RetryStep {
        if self.cancelled {
            return RetryStep::GiveUp;
        }
        match status_retry_delay(error) {
            Some(delay) if self.attempt < self.retries => {
                self.attempt += 1;
                RetryStep::Wait(delay)
            }
            _ => RetryStep::GiveUp,
        }
    }

    /// The dialog was closed: a delayed write never happens (`AbortError`)
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn honours_a_rate_limit_delay() {
        let mut r = StatusWriteRetry::default();
        assert_eq!(
            r.on_failure(&json!("{\"retry_after\":1000}")),
            RetryStep::Wait(1100)
        );
    }

    #[test]
    fn cancelling_stops_a_delayed_write() {
        let mut r = StatusWriteRetry::default();
        assert_eq!(
            r.on_failure(&json!({ "retry_after": 1000 })),
            RetryStep::Wait(1100)
        );
        r.cancel();
        assert!(!r.may_write());
    }

    #[test]
    fn gives_up_after_two_retries() {
        let mut r = StatusWriteRetry::default();
        let e = json!({ "retry_after": 100 });
        assert_eq!(r.on_failure(&e), RetryStep::Wait(200));
        assert_eq!(r.on_failure(&e), RetryStep::Wait(200));
        assert_eq!(r.on_failure(&e), RetryStep::GiveUp);
    }

    #[test]
    fn longer_setup_more_retries() {
        let mut r = StatusWriteRetry::new(8);
        for _ in 0..5 {
            assert!(matches!(
                r.on_failure(&json!({ "retry_after": 100 })),
                RetryStep::Wait(_)
            ));
        }
    }

    #[test]
    fn other_failures_not_retried() {
        let mut r = StatusWriteRetry::default();
        assert_eq!(r.on_failure(&json!("offline")), RetryStep::GiveUp);
        assert_eq!(status_retry_delay(&json!({ "retry_after": -1 })), None);
        assert_eq!(
            status_retry_delay(&json!({ "retry_after": 999999 })),
            Some(60_000)
        );
    }

    #[test]
    fn presence_only() {
        assert_eq!(
            serde_json::to_value(presence_patch("Idle")).unwrap(),
            json!({ "status": { "presence": "Idle" } })
        );
    }

    #[test]
    fn line() {
        assert_eq!(
            status_line(Some("🍕"), Some("At lunch")).as_deref(),
            Some("🍕 At lunch")
        );
        assert_eq!(
            status_line(Some("01J00000000000000000000000"), Some("Hi")).as_deref(),
            Some(":01J00000000000000000000000: Hi")
        );
        assert_eq!(status_line(Some("🎧"), None).as_deref(), Some("🎧"));
        assert_eq!(status_line(None, Some("Away")).as_deref(), Some("Away"));
        assert_eq!(status_line(None, Some("  ")), None);
    }
}

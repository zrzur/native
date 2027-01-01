//! `components/state/stores/outboxRules.ts`: what happens to a message of
//! the outbox after an attempt to send it.
//!
//! Every message keeps one idempotency key (nonce) for its whole life, so a
//! second post of it is answered with `DuplicateNonce` and never posted twice.

use serde_json::Value;

/// `OutboxOutcome`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutboxOutcome {
    /// The server has it (now, or from an earlier attempt): leave the outbox.
    Sent,
    /// The network failed: it waits and is sent again by itself.
    Wait,
    /// The server refused it: it stays, marked, until the person decides.
    Failed { error: Option<String> },
}

/// `ALREADY_SENT`: API error types meaning this exact message is posted.
pub const ALREADY_SENT: &[&str] = &["DuplicateNonce"];

/// `TRY_AGAIN`: API error types another try can fix by itself.
pub const TRY_AGAIN: &[&str] = &["InternalError", "DatabaseError", "ProxyError"];

/// `outcomeOfError(error)` for the API error's `type` (`None`: no answer
/// at all, a network failure).
pub fn outcome_of_error(error_type: Option<&str>) -> OutboxOutcome {
    match error_type {
        None => OutboxOutcome::Wait,
        Some(t) if ALREADY_SENT.contains(&t) => OutboxOutcome::Sent,
        Some(t) if TRY_AGAIN.contains(&t) => OutboxOutcome::Wait,
        Some(t) => OutboxOutcome::Failed {
            error: Some(t.to_owned()),
        },
    }
}

/// `outcomeOfError(error)` for a thrown JSON value (`{ "type": ... }`).
pub fn outcome_of_error_value(error: &Value) -> OutboxOutcome {
    outcome_of_error(error.get("type").and_then(Value::as_str))
}

/// `outboxRetryDelay(failures)`: ms before the queue is tried again,
/// doubling from 2 s, at most a minute.
pub fn outbox_retry_delay(failures: i64) -> u64 {
    let exp = (failures - 1).max(0);
    if exp >= 5 {
        60_000
    } else {
        (2_000u64 << exp).min(60_000)
    }
}

/// `waitsToBeSent(entry)`: only "unsent" entries are sent by the queue.
pub fn waits_to_be_sent(status: &str) -> bool {
    status == "unsent"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // outboxRules.test.ts
    #[test]
    fn waits_when_no_answer() {
        assert_eq!(outcome_of_error(None), OutboxOutcome::Wait);
        assert_eq!(outcome_of_error_value(&json!(null)), OutboxOutcome::Wait);
        assert_eq!(
            outcome_of_error_value(&json!("Upload Error")),
            OutboxOutcome::Wait
        );
    }

    #[test]
    fn sent_when_server_has_it() {
        assert_eq!(
            outcome_of_error_value(&json!({"type": "DuplicateNonce"})),
            OutboxOutcome::Sent
        );
    }

    #[test]
    fn waits_on_server_fault() {
        assert_eq!(outcome_of_error(Some("InternalError")), OutboxOutcome::Wait);
        assert_eq!(outcome_of_error(Some("DatabaseError")), OutboxOutcome::Wait);
    }

    #[test]
    fn stays_marked_when_refused() {
        for t in ["MissingPermission", "PayloadTooLarge", "MediaBlocked"] {
            assert_eq!(
                outcome_of_error(Some(t)),
                OutboxOutcome::Failed {
                    error: Some(t.into())
                }
            );
        }
    }

    #[test]
    fn queue_sends_only_unsent() {
        assert!(waits_to_be_sent("unsent"));
        assert!(!waits_to_be_sent("failed"));
        assert!(!waits_to_be_sent("sending"));
    }

    #[test]
    fn retry_delay_doubles_to_a_minute() {
        assert_eq!(outbox_retry_delay(1), 2_000);
        assert_eq!(outbox_retry_delay(2), 4_000);
        assert_eq!(outbox_retry_delay(3), 8_000);
        assert_eq!(outbox_retry_delay(20), 60_000);
        assert_eq!(outbox_retry_delay(0), 2_000);
    }
}

//! Messages being sent: shown at once, sent with a nonce and an idempotency
//! key, retried while offline, never sent twice. Port of the web's
//! `components/state/stores/outboxRules.ts` and its Draft outbox.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::api::ApiError;

/// One message waiting to be sent or that failed.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pending {
    /// Client id, also the message nonce and the idempotency key.
    pub nonce: String,
    pub channel: String,
    pub content: String,
    /// Message ids this one replies to (with mention flag).
    #[serde(default)]
    pub replies: Vec<(String, bool)>,
    /// Uploaded file ids.
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Send without notifying (`@silent`).
    #[serde(default)]
    pub silent: bool,
    pub status: Status,
    #[serde(default)]
    pub failures: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Status {
    /// Waiting for its turn or for the network.
    Unsent,
    /// On its way now.
    Sending,
    /// The server refused it (`error` is the server's error type).
    Failed { error: String },
}

/// Flags of a silent message: bit `MessageFlags::SuppressNotifications` (1),
/// the web's `flagsFor(true)`.
pub const SILENT_FLAGS: u32 = 1 << 1;

/// What a send attempt means for the entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Wait,
    Failed(String),
}

/// The web's `outcomeOfError`: a duplicate nonce means it already arrived;
/// server hiccups and no answer at all mean try again later; anything else
/// (permissions, too long, blocked) is a failure the person sees.
pub fn outcome_of_error(e: &ApiError) -> Outcome {
    match e.kind().as_deref() {
        None => Outcome::Wait,
        Some("DuplicateNonce") => Outcome::Sent,
        Some("InternalError" | "DatabaseError" | "ProxyError") => Outcome::Wait,
        Some(other) => Outcome::Failed(other.to_owned()),
    }
}

/// The web's `outboxRetryDelay`: 2 s, 4 s, 8 s … up to a minute.
pub fn retry_delay(failures: u32) -> Duration {
    let ms = 2_000u64.saturating_mul(1u64 << failures.saturating_sub(1).min(20));
    Duration::from_millis(ms.min(60_000))
}

/// A new nonce: a ULID-like time-sortable id, as the web uses `ulid()`.
pub fn new_nonce() -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut out = String::with_capacity(26);
    for i in (0..10).rev() {
        out.push(ALPHABET[((now >> (i * 5)) & 31) as usize] as char);
    }
    // 80 random bits from the clock's nanos and a counter (enough for a nonce)
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos
        ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)
        ^ (std::process::id() as u64) << 32;
    for _ in 0..16 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push(ALPHABET[(x & 31) as usize] as char);
    }
    out
}

impl Pending {
    pub fn new(channel: &str, content: &str) -> Self {
        Self {
            nonce: new_nonce(),
            channel: channel.into(),
            content: content.into(),
            replies: vec![],
            attachments: vec![],
            silent: false,
            status: Status::Unsent,
            failures: 0,
        }
    }

    /// The request body (`DataMessageSend`).
    pub fn body(&self) -> serde_json::Value {
        let mut body = serde_json::json!({ "nonce": self.nonce, "content": self.content });
        if !self.replies.is_empty() {
            body["replies"] = self
                .replies
                .iter()
                .map(|(id, mention)| serde_json::json!({ "id": id, "mention": mention }))
                .collect();
        }
        if !self.attachments.is_empty() {
            body["attachments"] = serde_json::json!(self.attachments);
        }
        if self.silent {
            body["flags"] = serde_json::json!(SILENT_FLAGS);
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delays_match_the_web() {
        assert_eq!(retry_delay(0), Duration::from_secs(2));
        assert_eq!(retry_delay(1), Duration::from_secs(2));
        assert_eq!(retry_delay(2), Duration::from_secs(4));
        assert_eq!(retry_delay(3), Duration::from_secs(8));
        assert_eq!(retry_delay(10), Duration::from_secs(60));
    }

    #[test]
    fn nonces_are_ulid_shaped_and_unique() {
        let a = new_nonce();
        let b = new_nonce();
        assert_eq!(a.len(), 26);
        assert_ne!(a, b);
    }

    #[test]
    fn network_errors_wait() {
        assert_eq!(
            outcome_of_error(&ApiError::Network("down".into())),
            Outcome::Wait
        );
    }

    #[test]
    fn body_has_replies_and_flags() {
        let mut p = Pending::new("C", "hi");
        p.replies.push(("M".into(), true));
        p.silent = true;
        let b = p.body();
        assert_eq!(b["replies"][0]["mention"], true);
        assert_eq!(b["flags"], 2);
    }
}

//! (lane e2ee) The message codec: the web SDK's `MessageCodec`. While set
//! ([`crate::session::AppCore::set_codec`]), every message leaves through
//! it and may leave encrypted (end-to-end encryption, proposal 0023); an
//! encrypted chat never gets readable text from a device that cannot
//! encrypt. No GPUI, no keys here: the codec owns those.

use std::future::Future;
use std::pin::Pin;

use crate::models as v0;

/// A boxed future the codec answers with (`Send`: it runs on the core runtime).
pub type CodecFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Turns messages into what is sent, and learns what was sent.
pub trait MessageCodec: Send + Sync {
    /// The `DataMessageSend` body of a message to `channel` → the body to
    /// send (the same, or with `e2ee` in place of `content`), or the error
    /// type to show (`E2eeRequired`, `FileTypeNotAllowed`, …).
    fn encode(
        &self,
        channel: String,
        body: serde_json::Value,
    ) -> CodecFuture<Result<serde_json::Value, String>>;

    /// An edit of `message` in `channel` → the `DataEditMessage` body, or
    /// the error type.
    fn encode_edit(
        &self,
        channel: String,
        message: String,
        content: String,
    ) -> CodecFuture<Result<serde_json::Value, String>>;

    /// The server stored a message this device sent (an encrypted one is
    /// remembered: MLS cannot decrypt its own messages).
    fn sent(&self, message: &v0::Message);
}

/// An [`crate::api::ApiError`] carrying a server error type made here (for
/// the error texts in [`crate::errors`]).
pub fn error_of_kind(kind: &str) -> crate::api::ApiError {
    let body = serde_json::json!({ "type": kind, "location": "codec" }).to_string();
    crate::api::error_from_body(400, body.as_bytes())
}

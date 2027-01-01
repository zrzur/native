//! End-to-end encryption for the native apps (proposal 0023, security
//! level 1): direct messages and private groups encrypted with MLS
//! (RFC 9420), encrypted calls (0029), keys only in memory.
//!
//! - [`keys`]: the web client's encryption Worker (`worker.ts`), on the web's
//!   own MLS core (`packages/e2ee-core`, OpenMLS 0.9.2) linked as a Rust
//!   library: byte for byte the MLS the browser speaks.
//! - [`wire`]: the server's delivery service (`/e2ee/*`,
//!   `/channels/:id/e2ee/*`).
//! - [`service`]: the web's `E2ee.ts`: unlocking, devices, chats' groups,
//!   reading and sending, the history archive, call keys.
//! - [`Codec`]: plugs it into the core's outbox and edits
//!   ([`zrzur_core::codec::MessageCodec`]).
//!
//! No GPUI here; the desktop app draws it (`apps/desktop/src/e2ee.rs`).

pub mod keys;
pub mod service;
pub mod wire;

pub use service::{Chat, Decoded, E2ee, Event, Failure, Sealed, Status};

use zrzur_core::codec::{CodecFuture, MessageCodec};
use zrzur_core::models as v0;

/// The core's message codec, backed by an [`E2ee`]
pub struct Codec(pub E2ee);

impl MessageCodec for Codec {
    fn encode(
        &self,
        channel: String,
        body: serde_json::Value,
    ) -> CodecFuture<Result<serde_json::Value, String>> {
        let e2ee = self.0.clone();
        Box::pin(async move {
            match e2ee.encode(&channel, &body).await {
                Ok(Some(out)) => Ok(out),
                Ok(None) => Ok(body),
                Err(e) => {
                    log::warn!("e2ee: a message was not sent: {}", e.kind());
                    Err(e.kind())
                }
            }
        })
    }

    fn encode_edit(
        &self,
        channel: String,
        _message: String,
        content: String,
    ) -> CodecFuture<Result<serde_json::Value, String>> {
        let e2ee = self.0.clone();
        Box::pin(async move {
            e2ee.encode_edit(&channel, &content)
                .await
                .map_err(|e| e.kind())
        })
    }

    fn sent(&self, message: &v0::Message) {
        if let Some(e2ee) = &message.e2ee {
            self.0.sent(&message.channel, &message.id, &e2ee.data);
        }
    }
}

//! (lane privacy) Routes for privacy work that `routes.rs` does not have:
//! the media proxy ticket (`POST /auth/session/proxy_ticket`, the SDK's
//! `ProxyTicketKeeper`). A signed, short-lived ticket put on proxy addresses
//! as `&t=`, so the proxy serves only signed-in people without ever seeing
//! the session token.

use serde::Deserialize;
use serde_json::json;

use crate::api::{Api, Result};

/// What `POST /auth/session/proxy_ticket` answers.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ProxyTicket {
    pub ticket: String,
    /// Unix seconds
    pub expires_at: i64,
}

impl Api {
    /// `POST /auth/session/proxy_ticket`: a media proxy ticket for this session.
    pub async fn proxy_ticket(&self) -> Result<ProxyTicket> {
        self.post("/auth/session/proxy_ticket", &json!({})).await
    }
}

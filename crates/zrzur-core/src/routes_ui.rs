//! (lane infra) Calls the desktop screens used to make with their own HTTP
//! verbs or their own HTTP clients. Screens say *what* they do ([`Op`]);
//! the core picks the verb, the client and the redirect policy, so no code
//! under `apps/desktop/src/ui/` touches `reqwest` (guarded by the app's
//! `ui/no_http.rs` test).

use std::time::Duration;

use reqwest::Method;
use serde_json::Value;

use crate::api::{Api, Extra, Result, seg};

/// What a screen does to a resource: read it, create it, replace it,
/// change part of it, or withdraw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `GET`
    Read,
    /// `POST`
    Create,
    /// `PUT`
    Replace,
    /// `PATCH`
    Change,
    /// `DELETE`
    Withdraw,
}

impl Op {
    fn method(self) -> Method {
        match self {
            Op::Read => Method::GET,
            Op::Create => Method::POST,
            Op::Replace => Method::PUT,
            Op::Change => Method::PATCH,
            Op::Withdraw => Method::DELETE,
        }
    }
}

impl Api {
    /// `/servers/:id/discover`: the server's Discovery listing
    pub async fn server_listing(&self, server: &str, op: Op, body: Option<Value>) -> Result<Value> {
        self.server_discover(server, op.method(), body).await
    }

    /// `/bots/:id/discover`: the bot's Discovery listing
    pub async fn bot_listing(&self, bot: &str, op: Op, body: Option<Value>) -> Result<Value> {
        self.bot_discover(bot, op.method(), body).await
    }

    /// `/bots/:id/verification`: read, ask, change or withdraw a bot's
    /// verification request
    pub async fn bot_verification_request(
        &self,
        bot: &str,
        op: Op,
        body: Option<Value>,
    ) -> Result<Value> {
        self.bot_verification(bot, op.method(), body).await
    }

    /// A file's bytes, asked for with the session token (`X-Session-Token`):
    /// the server gives application files only to the applicant and the
    /// reviewers. A non-2xx answer is an error.
    pub async fn session_file_bytes(&self, url: &str) -> std::result::Result<Vec<u8>, String> {
        let mut req = self.http().get(url);
        if let Some(token) = self.token() {
            req = req.header("X-Session-Token", token);
        }
        let answer = req.send().await.map_err(|e| e.to_string())?;
        let answer = answer.error_for_status().map_err(|e| e.to_string())?;
        Ok(answer.bytes().await.map_err(|e| e.to_string())?.to_vec())
    }

    /// `POST /discover/requests/server/:id` `{ decision }` (staff review of a
    /// server listing; the dev listing test approves its own)
    pub async fn decide_server_listing(&self, server: &str, approve: bool) -> Result<Value> {
        let decision = if approve { "Approve" } else { "Reject" };
        self.request(
            Method::POST,
            &format!("/discover/requests/server/{}", seg(server)),
            Some(serde_json::json!({ "decision": decision })),
            &Extra::default(),
        )
        .await
    }
}

/// `GET` on our own GIF service: the answer's `data`. The session token
/// proves who asks and never follows a redirect (no redirects at all);
/// `{ result: false }` and non-2xx answers are errors.
pub async fn gif_service_get(
    url: &str,
    token: Option<String>,
) -> std::result::Result<Value, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // (secfix) never left waiting on a stalled answer
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get(url);
    // proves to our own GIF service who asks; never passed on to KLIPY
    if let Some(tok) = token {
        req = req.header("X-Session-Token", tok);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("GIF service {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    if body.get("result") == Some(&Value::Bool(false)) {
        return Err("GIF service error".into());
    }
    Ok(body.get("data").cloned().unwrap_or_default())
}

/// A request to the server Assistant service at `base` (`base` + `path`):
/// the answer, or the HTTP status (0: not reached). The bearer token stays
/// on the service's origin; the caller ends its session on 401.
pub async fn assistant_request(
    base: &str,
    token: Option<String>,
    op: Op,
    path: &str,
    body: Option<Value>,
) -> std::result::Result<Value, u16> {
    // (secfix) the bearer token stays on the service's origin; timeouts
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .redirect(crate::net_policy::same_origin_redirects())
            .build()
            .unwrap_or_default()
    });
    let mut req = client.request(op.method(), format!("{base}{path}"));
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    if let Some(body) = body {
        req = req.json(&body);
    }
    let resp = req.send().await.map_err(|_| 0u16)?;
    let status = resp.status().as_u16();
    let data: Value = resp.json().await.unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return Err(status);
    }
    Ok(data)
}

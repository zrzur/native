//! (lane passkey) Passkey routes, the backend's `crates/delta/src/routes/passkey`
//! (proposal 0026) and the passkey form of `POST /auth/session/login`.
//!
//! The web calls them from `components/client/passkeys.ts` and
//! `settings/user/Account.tsx`. Adding or removing a passkey needs an MFA
//! ticket (`X-MFA-Ticket`); the sign-in challenge needs no session.
//! Challenges and credential ids are secrets of one ceremony: never log them.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{Api, Extra, Result, seg};

/// `v0::PasskeyChallenge`: a one-time challenge (base64url, five minutes)
/// and the relying party id (the host of the instance's `app` address).
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct PasskeyChallenge {
    pub challenge: String,
    pub rp_id: String,
    /// For a new passkey: the account (user handle, base64url) and the name
    /// to show
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<PasskeyUser>,
    /// The account's passkeys, so the same device is not added twice
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
}

/// Never prints the challenge.
impl std::fmt::Debug for PasskeyChallenge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyChallenge")
            .field("rp_id", &self.rp_id)
            .field("user", &self.user.is_some())
            .field("exclude", &self.exclude.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PasskeyUser {
    pub id: String,
    pub name: String,
}

/// `v0::PasskeyInfo`: one passkey of the account (ISO 8601 times).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PasskeyInfo {
    pub id: String,
    pub name: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
}

/// `v0::PasskeyAssertion`: the device's answer to a sign-in challenge
/// (base64url), as `DataLogin.passkey`.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct PasskeyAssertion {
    pub id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
}

impl std::fmt::Debug for PasskeyAssertion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasskeyAssertion { .. }")
    }
}

/// `v0::DataPasskeyRegister`: the device's new passkey (base64url).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DataPasskeyRegister {
    pub name: String,
    pub client_data_json: String,
    pub authenticator_data: String,
}

/// Passkeys one account may have (the server's `PASSKEY_LIMIT`)
pub const PASSKEY_LIMIT: usize = 10;

/// The body of `POST /auth/session/login` for a passkey (the web's
/// `{ passkey, keep_account? }`; the caller adds `friendly_name`).
pub fn passkey_login_body(passkey: &PasskeyAssertion, keep_account: bool) -> Value {
    let mut body = json!({ "passkey": passkey });
    if keep_account {
        body["keep_account"] = json!(true);
    }
    body
}

/// The relying party of an instance from its `app` address, as the server
/// works it out (`RelyingParty::from_app_url`): `(rp id, origin)`. The
/// origin goes into the client data the app builds; `None` where the server
/// itself refuses passkeys (plain http other than localhost, no host).
pub fn relying_party(app: &str) -> Option<(String, String)> {
    let (scheme, rest) = app.trim().split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
        _ => authority,
    };
    if host.is_empty() || authority.contains('@') {
        return None;
    }
    if scheme == "http" && host != "localhost" && !host.ends_with(".localhost") {
        return None;
    }
    Some((
        host.to_ascii_lowercase(),
        format!("{scheme}://{}", authority.to_ascii_lowercase()),
    ))
}

/// The relying party a server's challenge names belongs to this instance:
/// it is the app's host or a parent domain of it (as WebAuthn allows), and
/// the API the app talks to sits under the same name. Anything else (a
/// server answering for another site's passkeys) is refused.
pub fn rp_matches(rp_id: &str, app: &str, api: &str) -> bool {
    let rp = rp_id.trim().to_ascii_lowercase();
    if rp.is_empty() || (rp != "localhost" && !rp.contains('.')) {
        return false;
    }
    let under = |host: &str| host == rp || host.ends_with(&format!(".{rp}"));
    let Some((app_host, _)) = relying_party(app) else {
        return false;
    };
    let api_host = reqwest::Url::parse(api.trim()).ok().and_then(|u| {
        u.host_str()
            .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
    });
    under(&app_host) && api_host.is_some_and(|h| under(&h))
}

fn with_ticket(ticket: &str) -> Extra {
    Extra {
        mfa_ticket: Some(ticket.into()),
        ..Default::default()
    }
}

impl Api {
    /// `POST /auth/passkey/challenge`: a sign-in challenge, tied to no account.
    pub async fn passkey_sign_in_challenge(&self) -> Result<PasskeyChallenge> {
        self.post("/auth/passkey/challenge", &json!({})).await
    }

    /// `POST /auth/passkey/register/challenge`: a challenge for a new passkey
    /// (needs an MFA ticket).
    pub async fn passkey_register_challenge(&self, ticket: &str) -> Result<PasskeyChallenge> {
        self.request(
            reqwest::Method::POST,
            "/auth/passkey/register/challenge",
            None,
            &with_ticket(ticket),
        )
        .await
    }

    /// `POST /auth/passkey/register`: the device's answer to that challenge.
    pub async fn passkey_register(&self, data: &DataPasskeyRegister) -> Result<PasskeyInfo> {
        self.post("/auth/passkey/register", data).await
    }

    /// `GET /auth/passkey/`: this account's passkeys.
    pub async fn passkeys(&self) -> Result<Vec<PasskeyInfo>> {
        self.get("/auth/passkey/").await
    }

    /// `PATCH /auth/passkey/:id`: a new name (the web has no control for it
    /// yet; kept for parity with the server).
    pub async fn rename_passkey(&self, id: &str, name: &str) -> Result<PasskeyInfo> {
        self.patch(
            &format!("/auth/passkey/{}", seg(id)),
            &json!({ "name": name }),
        )
        .await
    }

    /// `DELETE /auth/passkey/:id` (needs an MFA ticket).
    pub async fn remove_passkey(&self, id: &str, ticket: &str) -> Result<()> {
        self.send_raw(
            reqwest::Method::DELETE,
            &format!("/auth/passkey/{}", seg(id)),
            None,
            &with_ticket(ticket),
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rp_id_must_be_this_instance() {
        assert!(rp_matches(
            "zrzur.com",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
        assert!(rp_matches(
            "zrzur.com",
            "https://app.zrzur.com",
            "https://api.zrzur.com"
        ));
        assert!(rp_matches(
            "app.zrzur.com",
            "https://app.zrzur.com",
            "https://app.zrzur.com/api"
        ));
        assert!(rp_matches(
            "localhost",
            "http://localhost:5267",
            "http://localhost:14702"
        ));
        // another site's passkeys
        assert!(!rp_matches(
            "evil.example",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
        assert!(!rp_matches(
            "bank.com",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
        // the API elsewhere
        assert!(!rp_matches(
            "zrzur.com",
            "https://zrzur.com",
            "https://api.evil.example"
        ));
        // a subdomain the app is not on, a bare suffix, look-alikes
        assert!(!rp_matches(
            "app.zrzur.com",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
        assert!(!rp_matches(
            "com",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
        assert!(!rp_matches(
            "rzur.com",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
        assert!(!rp_matches(
            "",
            "https://zrzur.com",
            "https://api.zrzur.com"
        ));
    }

    #[test]
    fn relying_party_as_the_server_reads_it() {
        assert_eq!(
            relying_party("http://localhost:5265"),
            Some(("localhost".into(), "http://localhost:5265".into()))
        );
        assert_eq!(
            relying_party("https://App.Zrzur.com/x"),
            Some(("app.zrzur.com".into(), "https://app.zrzur.com".into()))
        );
        assert_eq!(relying_party("http://zrzur.com"), None);
        assert_eq!(relying_party("http://127.0.0.1:5265"), None);
        assert_eq!(relying_party("https://x@evil.test"), None);
        assert_eq!(relying_party("ftp://zrzur.com"), None);
    }

    #[test]
    fn login_body_and_no_secrets_in_debug() {
        let a = PasskeyAssertion {
            id: "CQk".into(),
            client_data_json: "AQ".into(),
            authenticator_data: "Ag".into(),
            signature: "Aw".into(),
        };
        let body = passkey_login_body(&a, false);
        assert_eq!(body["passkey"]["signature"], "Aw");
        assert!(body.get("keep_account").is_none());
        assert_eq!(passkey_login_body(&a, true)["keep_account"], true);
        assert!(!format!("{a:?}").contains("CQk"));
        let c: PasskeyChallenge =
            serde_json::from_value(json!({"challenge": "SECRETCHALLENGE", "rp_id": "localhost"}))
                .unwrap();
        assert!(!format!("{c:?}").contains("SECRET"));
        assert!(c.exclude.is_empty() && c.user.is_none());
    }
}

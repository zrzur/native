//! Port of `components/client/passkeys.ts` (proposal 0026): the encoding and
//! decisions of the browser side of WebAuthn. The server sends a one-time
//! challenge; the device signs it after the person unlocks it. Only ES256
//! keys, user verification required.
//!
//! Routes: `POST /auth/passkey/challenge` (sign-in) → [`Challenge`]; the
//! assertion goes into `DataLogin.passkey` ([`PasskeyAssertion`]).
//! `POST /auth/passkey/register/challenge` with header `X-MFA-Ticket`, then
//! `POST /auth/passkey/register` ([`register_body`]).
//!
//! Native WebAuthn needs a platform authenticator API the crate does not
//! have: Windows `webauthn.dll` (`WebAuthNAuthenticatorGetAssertion` /
//! `MakeCredential`, `windows` crate `Win32_Networking_WindowsWebServices`),
//! macOS `ASAuthorizationPlatformPublicKeyCredentialProvider` (needs an
//! associated-domains entitlement for the rp id), Linux none built in
//! (CTAP2 over libfido2 for security keys only). There the app builds the
//! client data itself ([`client_data_json`]) with the web origin the server
//! expects, since no browser makes it.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Two minutes to unlock the device (ms)
pub const TIMEOUT_MS: u32 = 120_000;
/// COSE ES256: the only kind the server accepts
pub const ES256: i32 = -7;
/// Relying party name shown by the authenticator
pub const RP_NAME: &str = "Zrzur";
/// Header carrying the validated MFA ticket when registering
pub const MFA_TICKET_HEADER: &str = "X-MFA-Ticket";

/// Thrown (as a string) when the person closes the dialog
pub const PASSKEY_CANCELLED: &str = "PasskeyCancelled";
/// Thrown when this device already has a passkey for the account
pub const PASSKEY_EXISTS: &str = "PasskeyExists";

/// A challenge from the server
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Challenge {
    pub challenge: String,
    pub rp_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<ChallengeUser>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeUser {
    pub id: String,
    pub name: String,
}

/// The answer to a sign-in challenge, as `DataLogin.passkey`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyAssertion {
    pub id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
}

/// Whether a passkey can be made for this address: browsers refuse an IP
/// address; a name such as localhost or zrzur.com works
pub fn host_takes_passkeys(hostname: &str) -> bool {
    if hostname.is_empty() {
        return false;
    }
    if hostname.starts_with('[') || hostname.contains(':') {
        return false;
    }
    !is_ipv4_like(hostname)
}

/// `/^\d{1,3}(\.\d{1,3}){3}$/`
fn is_ipv4_like(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64url without padding
pub fn to_base64_url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// Base64url (with or without padding; `+` and `/` also read) to bytes.
/// `None` where `atob` would throw.
pub fn from_base64_url(text: &str) -> Option<Vec<u8>> {
    let body = text.trim_end_matches('=');
    if text.len() - body.len() > 2 {
        return None;
    }
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for c in body.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    // one leftover character (6 bits) is not a valid length
    if body.len() % 4 == 1 {
        return None;
    }
    Some(out)
}

/// What the device is asked to sign at sign-in (`navigator.credentials.get`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GetOptions {
    pub challenge: Vec<u8>,
    pub rp_id: String,
    /// Always "required"
    pub user_verification: &'static str,
    pub timeout_ms: u32,
}

/// From the sign-in challenge; `None` when the challenge is not base64url
pub fn get_options(challenge: &Challenge) -> Option<GetOptions> {
    Some(GetOptions {
        challenge: from_base64_url(&challenge.challenge)?,
        rp_id: challenge.rp_id.clone(),
        user_verification: "required",
        timeout_ms: TIMEOUT_MS,
    })
}

/// What the device is asked to make (`navigator.credentials.create`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateOptions {
    pub challenge: Vec<u8>,
    pub rp_id: String,
    pub rp_name: &'static str,
    pub user_id: Vec<u8>,
    /// Also the display name
    pub user_name: String,
    /// Only ES256
    pub algorithms: Vec<i32>,
    pub exclude_credentials: Vec<Vec<u8>>,
    /// residentKey "required", requireResidentKey true
    pub resident_key_required: bool,
    pub user_verification: &'static str,
    /// Always "none"
    pub attestation: &'static str,
    pub timeout_ms: u32,
}

/// From the register challenge; `None` without a user or with bad base64
pub fn create_options(challenge: &Challenge) -> Option<CreateOptions> {
    let user = challenge.user.as_ref()?;
    let exclude = challenge
        .exclude
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|id| from_base64_url(id))
        .collect::<Option<Vec<_>>>()?;
    Some(CreateOptions {
        challenge: from_base64_url(&challenge.challenge)?,
        rp_id: challenge.rp_id.clone(),
        rp_name: RP_NAME,
        user_id: from_base64_url(&user.id)?,
        user_name: user.name.clone(),
        algorithms: vec![ES256],
        exclude_credentials: exclude,
        resident_key_required: true,
        user_verification: "required",
        attestation: "none",
        timeout_ms: TIMEOUT_MS,
    })
}

/// The signed answer, as the server checks it
pub fn assertion(
    raw_id: &[u8],
    client_data_json: &[u8],
    authenticator_data: &[u8],
    signature: &[u8],
) -> PasskeyAssertion {
    PasskeyAssertion {
        id: to_base64_url(raw_id),
        client_data_json: to_base64_url(client_data_json),
        authenticator_data: to_base64_url(authenticator_data),
        signature: to_base64_url(signature),
    }
}

/// `POST /auth/passkey/register` body
pub fn register_body(name: &str, client_data_json: &[u8], authenticator_data: &[u8]) -> Value {
    json!({
        "name": name,
        "client_data_json": to_base64_url(client_data_json),
        "authenticator_data": to_base64_url(authenticator_data),
    })
}

/// How a failure of the device's dialog is reported (`cancelledOr`): by
/// the DOMException name. `None` = the error as it is.
pub fn cancelled_or(error_name: &str) -> Option<&'static str> {
    match error_name {
        "NotAllowedError" | "AbortError" => Some(PASSKEY_CANCELLED),
        // this device already has a passkey for the account
        "InvalidStateError" => Some(PASSKEY_EXISTS),
        _ => None,
    }
}

/// Native only (no browser builds it): the WebAuthn client data,
/// `kind` = `"webauthn.get"` or `"webauthn.create"`, `origin` the web
/// origin the server expects (e.g. `https://zrzur.com`).
pub fn client_data_json(kind: &str, challenge_b64url: &str, origin: &str) -> Vec<u8> {
    json!({ "type": kind, "challenge": challenge_b64url, "origin": origin, "crossOrigin": false })
        .to_string()
        .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_round_trips() {
        let data = [0xfb, 0xff, 0xbf, 0x00, 0x01];
        let text = to_base64_url(&data);
        assert_eq!(text, "-_-_AAE");
        assert_eq!(from_base64_url(&text).unwrap(), data);
        assert_eq!(from_base64_url(&format!("{text}=")).unwrap(), data);
        assert_eq!(from_base64_url("A"), None);
        assert_eq!(from_base64_url("A*"), None);
    }

    #[test]
    fn signs_server_challenge() {
        let c: Challenge =
            serde_json::from_value(json!({"challenge": "AQID", "rp_id": "localhost"})).unwrap();
        let o = get_options(&c).unwrap();
        assert_eq!(o.challenge, vec![1, 2, 3]);
        assert_eq!(o.rp_id, "localhost");
        assert_eq!(o.user_verification, "required");
        assert_eq!(
            assertion(&[9, 9], &[1], &[2], &[3]),
            PasskeyAssertion {
                id: "CQk".into(),
                client_data_json: "AQ".into(),
                authenticator_data: "Ag".into(),
                signature: "Aw".into()
            }
        );
    }

    #[test]
    fn closed_dialog_is_cancel() {
        assert_eq!(cancelled_or("NotAllowedError"), Some(PASSKEY_CANCELLED));
        assert_eq!(cancelled_or("AbortError"), Some(PASSKEY_CANCELLED));
        assert_eq!(cancelled_or("Other"), None);
    }

    #[test]
    fn create_only_es256_and_register_body() {
        let c: Challenge = serde_json::from_value(json!({
            "challenge": "AQID",
            "rp_id": "localhost",
            "user": {"id": "MDFIWA", "name": "someone@zrzur.test"},
            "exclude": ["CQk"]
        }))
        .unwrap();
        let o = create_options(&c).unwrap();
        assert_eq!(o.algorithms, vec![-7]);
        assert_eq!(o.user_verification, "required");
        assert_eq!(o.exclude_credentials.len(), 1);
        assert_eq!(
            register_body("Laptop", &[4], &[5]),
            json!({"name": "Laptop", "client_data_json": "BA", "authenticator_data": "BQ"})
        );
    }

    #[test]
    fn existing_passkey() {
        assert_eq!(cancelled_or("InvalidStateError"), Some(PASSKEY_EXISTS));
    }

    #[test]
    fn hosts() {
        assert!(host_takes_passkeys("localhost"));
        assert!(host_takes_passkeys("zrzur.com"));
        assert!(!host_takes_passkeys("127.0.0.1"));
        assert!(!host_takes_passkeys("[::1]"));
        assert!(!host_takes_passkeys("::1"));
        assert!(!host_takes_passkeys(""));
    }
}

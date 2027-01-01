//! The server's delivery service for encrypted chats (proposal 0023,
//! `crates/delta/src/routes/e2ee`), as the web client calls it. Every blob
//! travels as standard padded base64; credential ids as base64url.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zrzur_core::api::{Api, ApiError, Extra};

pub type Result<T> = std::result::Result<T, ApiError>;

pub fn to_b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn from_b64(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok()
}

pub fn to_b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn from_b64url(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

/// One way to open the bundle key: a passkey's wrap or the recovery words'
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Wrap {
    /// `passkey` or `recovery`
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
    pub data: String,
}

#[derive(Deserialize)]
struct Bundle {
    wraps: Vec<Wrap>,
}

#[derive(Debug, Deserialize)]
pub struct SavedState {
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub version: u64,
    #[serde(default)]
    pub device: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct StateSaved {
    pub version: u64,
}

#[derive(Debug, Deserialize)]
pub struct KeyPackageCount {
    pub count: u64,
    #[serde(default)]
    pub last_resort: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct ClaimedPackage {
    pub user: String,
    pub device: String,
    pub data: String,
}

#[derive(Debug, Deserialize)]
pub struct DeviceRef {
    pub user: String,
    pub device: String,
}

#[derive(Debug, Deserialize)]
pub struct Claim {
    #[serde(default)]
    pub key_packages: Vec<ClaimedPackage>,
    #[serde(default)]
    pub devices: Vec<DeviceRef>,
}

#[derive(Debug, Deserialize)]
pub struct Welcome {
    pub id: String,
    pub channel: String,
    pub data: String,
}

#[derive(Debug, Deserialize)]
pub struct Commit {
    pub epoch: u64,
    pub device: String,
    pub data: String,
}

#[derive(Debug, Deserialize)]
pub struct Commits {
    pub epoch: u64,
    #[serde(default)]
    pub commits: Vec<Commit>,
}

#[derive(Debug, Deserialize)]
pub struct GroupInfo {
    pub epoch: u64,
    #[serde(default)]
    pub group_info: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WelcomeOut {
    pub device: String,
    pub data: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub message: String,
    pub data: String,
}

#[derive(Deserialize)]
struct Archive {
    #[serde(default)]
    entries: Vec<ArchiveEntry>,
}

fn seg(id: &str) -> String {
    zrzur_core::api::seg(id)
}

/// The delivery service, on one signed-in API client.
#[derive(Clone)]
pub struct Wire {
    pub api: Api,
}

impl Wire {
    /// `GET /e2ee/bundle`; `Ok(None)` when this account never switched it on (404)
    pub async fn bundle(&self) -> Result<Option<Vec<Wrap>>> {
        match self.api.get::<Bundle>("/e2ee/bundle").await {
            Ok(b) => Ok(Some(b.wraps)),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `PUT /e2ee/bundle`, always with a confirmed identity (MFA ticket)
    pub async fn save_bundle(&self, wraps: &[Wrap], ticket: &str) -> Result<()> {
        let extra = Extra {
            mfa_ticket: Some(ticket.to_owned()),
            ..Default::default()
        };
        self.api
            .send_raw(
                Method::PUT,
                "/e2ee/bundle",
                Some(json!({ "wraps": wraps })),
                &extra,
            )
            .await
            .map(|_| ())
    }

    /// `DELETE /e2ee/devices/@me`
    pub async fn drop_device(&self) -> Result<()> {
        self.api.delete("/e2ee/devices/@me").await
    }

    /// `GET /e2ee/devices/@me/state`
    pub async fn state(&self) -> Result<SavedState> {
        self.api.get("/e2ee/devices/@me/state").await
    }

    /// `PUT /e2ee/devices/@me/state`; the first save (`if_version` 0) names the device
    pub async fn save_state(
        &self,
        locked: &[u8],
        if_version: u64,
        device: Option<&str>,
    ) -> Result<StateSaved> {
        let mut body = json!({ "state": to_b64(locked), "if_version": if_version });
        if let Some(device) = device {
            body["device"] = json!(device);
        }
        self.api.put("/e2ee/devices/@me/state", &body).await
    }

    /// `POST /e2ee/devices/@me/key_packages` with fresh KeyPackages
    pub async fn upload_key_packages(&self, packages: &[Vec<u8>]) -> Result<KeyPackageCount> {
        let list: Vec<String> = packages.iter().map(|p| to_b64(p)).collect();
        self.api
            .post(
                "/e2ee/devices/@me/key_packages",
                &json!({ "key_packages": list }),
            )
            .await
    }

    /// The same route with this device's last-resort KeyPackage
    pub async fn upload_last_resort(&self, package: &[u8]) -> Result<()> {
        self.api
            .post::<Value>(
                "/e2ee/devices/@me/key_packages",
                &json!({ "last_resort": to_b64(package) }),
            )
            .await
            .map(|_| ())
    }

    /// `POST /e2ee/key_packages/claim`
    pub async fn claim(
        &self,
        users: &[String],
        have: Option<&[String]>,
        dry_run: bool,
    ) -> Result<Claim> {
        let mut body = json!({ "users": users });
        if let Some(have) = have {
            body["have"] = json!(have);
        }
        if dry_run {
            body["dry_run"] = json!(true);
        }
        self.api.post("/e2ee/key_packages/claim", &body).await
    }

    /// `GET /e2ee/welcomes`
    pub async fn welcomes(&self) -> Result<Vec<Welcome>> {
        self.api.get("/e2ee/welcomes").await
    }

    /// `DELETE /e2ee/welcomes/:id`
    pub async fn delete_welcome(&self, id: &str) -> Result<()> {
        self.api
            .delete(&format!("/e2ee/welcomes/{}", seg(id)))
            .await
    }

    /// `GET /channels/:id/e2ee/commits?from=`
    pub async fn commits(&self, channel: &str, from: u64) -> Result<Commits> {
        self.api
            .get(&format!(
                "/channels/{}/e2ee/commits?from={from}",
                seg(channel)
            ))
            .await
    }

    /// `POST /channels/:id/e2ee/commit`
    pub async fn commit(
        &self,
        channel: &str,
        epoch: u64,
        commit: &[u8],
        welcomes: Vec<WelcomeOut>,
        group_info: Option<&[u8]>,
    ) -> Result<()> {
        let mut body = json!({ "epoch": epoch, "commit": to_b64(commit), "welcomes": welcomes });
        if let Some(info) = group_info {
            body["group_info"] = json!(to_b64(info));
        }
        self.api
            .send_raw(
                Method::POST,
                &format!("/channels/{}/e2ee/commit", seg(channel)),
                Some(body),
                &Extra::default(),
            )
            .await
            .map(|_| ())
    }

    /// `GET /channels/:id/e2ee/group_info`
    pub async fn group_info(&self, channel: &str) -> Result<GroupInfo> {
        self.api
            .get(&format!("/channels/{}/e2ee/group_info", seg(channel)))
            .await
    }

    /// `PUT /e2ee/archive`
    pub async fn archive_put(&self, entries: &[ArchiveEntry]) -> Result<()> {
        self.api
            .send_raw(
                Method::PUT,
                "/e2ee/archive",
                Some(json!({ "entries": entries })),
                &Extra::default(),
            )
            .await
            .map(|_| ())
    }

    /// `POST /e2ee/archive/fetch`
    pub async fn archive_fetch(&self, messages: &[String]) -> Result<Vec<ArchiveEntry>> {
        self.api
            .post::<Archive>("/e2ee/archive/fetch", &json!({ "messages": messages }))
            .await
            .map(|a| a.entries)
    }

    /// `GET /channels/:id`: who is in a chat, when the app did not say
    pub async fn chat(&self, channel: &str) -> Result<Value> {
        self.api.get(&format!("/channels/{}", seg(channel))).await
    }
}

/// Whether an error is the server's `E2eeConflict` (someone moved the group first)
pub fn is_conflict(e: &ApiError) -> bool {
    e.kind().as_deref() == Some("E2eeConflict")
}

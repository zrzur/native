//! (lane gaps) Routes the web calls by path that the typed [`crate::routes`]
//! does not have yet: the copy of your data (`settings/user/myData/api.ts`)
//! and approving a Zrzur Voice sign-in (`src/interface/VoiceSignIn.tsx`).

use reqwest::Method;
use serde_json::Value;

use crate::api::{Api, Extra, Result, seg};

const DATA_EXPORT: &str = "/auth/account/data-export";

impl Api {
    /// `GET /auth/account/data-export` (`fetchDataExport`): `{ status,
    /// requested_at, expires_at, next_request_in_seconds,
    /// deletion_grace_days, contact_email }`.
    pub async fn data_export_info(&self) -> Result<Value> {
        self.get(DATA_EXPORT).await
    }

    /// `POST /auth/account/data-export` with a fresh MFA ticket
    /// (`requestDataExport`); the answer is the new state.
    pub async fn request_data_export(&self, ticket: &str) -> Result<Value> {
        let extra = Extra { mfa_ticket: Some(ticket.into()), ..Default::default() };
        self.request(Method::POST, DATA_EXPORT, None, &extra).await
    }

    /// `GET /auth/account/data-export/download` (`fetchDataExportFile`): the
    /// ZIP, as the signed-in person (the session header is the proof).
    pub async fn data_export_download(&self) -> Result<Vec<u8>> {
        self.send_raw(Method::GET, &format!("{DATA_EXPORT}/download"), None, &Extra::default()).await
    }

    /// `GET /auth/session/handoff/:code`: what a waiting Zrzur Voice sign-in
    /// asks for (`{ name, same_network }`).
    pub async fn handoff_info(&self, code: &str) -> Result<Value> {
        self.get(&format!("/auth/session/handoff/{}", seg(code))).await
    }

    /// `POST /auth/session/handoff/:code/allow`: gives Zrzur Voice a
    /// session of its own.
    pub async fn handoff_allow(&self, code: &str) -> Result<()> {
        self.send_raw(Method::POST, &format!("/auth/session/handoff/{}/allow", seg(code)), None, &Extra::default()).await.map(|_| ())
    }
}

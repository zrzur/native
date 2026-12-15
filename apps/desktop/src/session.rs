//! Signed-in accounts on this computer.
//!
//! The session token lives in the operating system's credential store
//! (Windows Credential Manager, macOS Keychain, Secret Service), never in a
//! plain file. A small JSON file in the app's data folder lists which
//! accounts exist (server address, user id, name) so the account switcher
//! can show them before any token is read.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

const SERVICE: &str = "chat.zrzur.desktop";

/// One account on this computer (no secret here).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    /// API address, e.g. `https://api.zrzur.com`.
    pub api: String,
    pub user_id: String,
    pub session_id: String,
    /// Shown in the switcher.
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Accounts {
    pub list: Vec<Account>,
    /// `user_id` of the account in use.
    pub current: Option<String>,
}

/// Folder for the app's own files (not the workspace, not drive C: rules —
/// the OS's per-user data folder, like every desktop app).
pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join(if cfg!(debug_assertions) { "Zrzur Native (dev)" } else { "Zrzur Native" });
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn accounts_file() -> PathBuf {
    data_dir().join("accounts.json")
}

impl Accounts {
    pub fn load() -> Self {
        std::fs::read(accounts_file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let tmp = accounts_file().with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(tmp, accounts_file());
            }
        }
    }

    pub fn current(&self) -> Option<&Account> {
        let id = self.current.as_ref()?;
        self.list.iter().find(|a| &a.user_id == id)
    }

    pub fn upsert(&mut self, account: Account) {
        self.current = Some(account.user_id.clone());
        match self.list.iter_mut().find(|a| a.user_id == account.user_id) {
            Some(a) => *a = account,
            None => self.list.push(account),
        }
    }

    pub fn remove(&mut self, user_id: &str) {
        self.list.retain(|a| a.user_id != user_id);
        if self.current.as_deref() == Some(user_id) {
            self.current = self.list.first().map(|a| a.user_id.clone());
        }
        let _ = delete_token(user_id);
    }
}

fn entry(user_id: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, user_id)
}

pub fn store_token(user_id: &str, token: &str) -> anyhow::Result<()> {
    entry(user_id)?.set_password(token)?;
    Ok(())
}

pub fn load_token(user_id: &str) -> Option<String> {
    entry(user_id).ok()?.get_password().ok()
}

pub fn delete_token(user_id: &str) -> anyhow::Result<()> {
    match entry(user_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// The chosen interface language, kept outside any account (the sign-in
/// screen uses it too).
pub fn save_locale(code: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::write(data_dir().join("locale"), code)
}

pub fn load_locale() -> Option<String> {
    std::fs::read_to_string(data_dir().join("locale")).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

pub fn save_text_size(size: f32) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::write(data_dir().join("text-size"), size.to_string())
}

pub fn load_text_size() -> Option<f32> {
    std::fs::read_to_string(data_dir().join("text-size")).ok()?.trim().parse().ok()
}

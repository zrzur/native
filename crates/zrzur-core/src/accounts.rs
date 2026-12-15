//! Signed-in accounts on this device (moved from the desktop app's
//! `session.rs`, core lane step 3).
//!
//! The session token lives in the platform's credential store
//! ([`SecureStore`]), never in a plain file. A small JSON file in the app's
//! data folder ([`Paths`]) lists which accounts exist (server address, user
//! id, name) so the account switcher can show them before any token is read.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::platform::{Paths, SecureStore};

/// One account on this device (no secret here).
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

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Accounts {
    pub list: Vec<Account>,
    /// `user_id` of the account in use.
    pub current: Option<String>,
}

fn accounts_file(paths: &dyn Paths) -> PathBuf {
    paths.data_dir().join("accounts.json")
}

impl Accounts {
    /// The list saved in the data folder (empty when missing or unreadable).
    pub fn load_from(paths: &dyn Paths) -> Self {
        std::fs::read(accounts_file(paths)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Saves the list (written to a temporary file, then renamed).
    pub fn save_to(&self, paths: &dyn Paths) {
        let file = accounts_file(paths);
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let tmp = file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(tmp, file);
            }
        }
    }

    pub fn current(&self) -> Option<&Account> {
        let id = self.current.as_ref()?;
        self.list.iter().find(|a| &a.user_id == id)
    }

    /// Adds or replaces `account` and makes it the one in use.
    pub fn upsert(&mut self, account: Account) {
        self.current = Some(account.user_id.clone());
        match self.list.iter_mut().find(|a| a.user_id == account.user_id) {
            Some(a) => *a = account,
            None => self.list.push(account),
        }
    }

    /// Drops an account from the list (the next one becomes current if it
    /// was) and its token from the credential store.
    pub fn remove_with(&mut self, user_id: &str, secure: &dyn SecureStore) {
        self.list.retain(|a| a.user_id != user_id);
        if self.current.as_deref() == Some(user_id) {
            self.current = self.list.first().map(|a| a.user_id.clone());
        }
        let _ = secure.delete(user_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{FixedPaths, MemorySecureStore};

    fn account(id: &str) -> Account {
        Account { api: "http://x".into(), user_id: id.into(), session_id: format!("s-{id}"), name: id.into() }
    }

    #[test]
    fn upsert_remove_and_save() {
        let dir = std::env::temp_dir().join(format!("zrzur-core-accounts-{}", std::process::id()));
        let paths = FixedPaths(dir.clone());
        let secure = MemorySecureStore::default();
        let mut a = Accounts::default();
        a.upsert(account("a"));
        a.upsert(account("b"));
        assert_eq!(a.current.as_deref(), Some("b"));
        secure.set("b", "tok").unwrap();
        a.remove_with("b", &secure);
        assert_eq!(a.current.as_deref(), Some("a"));
        assert!(secure.get("b").is_none());
        a.save_to(&paths);
        assert_eq!(Accounts::load_from(&paths), a);
        let _ = std::fs::remove_dir_all(dir);
    }
}

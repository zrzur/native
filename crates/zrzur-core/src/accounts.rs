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
    /// Shown in the switcher (the person's display name, never the
    /// session's device name).
    #[serde(default)]
    pub name: String,
    /// (lane accounts) How the account looks in the switcher until it is
    /// opened again (the web's `SavedAccount.username` / `avatar`).
    #[serde(default)]
    pub username: String,
    /// The avatar's URL (no secret: a public file address).
    #[serde(default)]
    pub avatar: Option<String>,
}

/// Most accounts one device keeps signed in at once (the web's
/// `MAX_ACCOUNTS`, as Discord).
pub const MAX_ACCOUNTS: usize = 5;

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

    /// Adds or replaces `account` and makes it the one in use. What the
    /// list showed of it (name, username, avatar) stays when the new entry
    /// has none; a new account past [`MAX_ACCOUNTS`] pushes out the one not
    /// opened longest (the web's `#keep`).
    /// Returns the accounts pushed out (their tokens are the caller's to
    /// delete).
    pub fn upsert(&mut self, mut account: Account) -> Vec<Account> {
        self.current = Some(account.user_id.clone());
        if let Some(i) = self.list.iter().position(|a| a.user_id == account.user_id) {
            let old = self.list.remove(i);
            if account.name.is_empty() {
                account.name = old.name;
            }
            if account.username.is_empty() {
                account.username = old.username;
            }
            if account.avatar.is_none() {
                account.avatar = old.avatar;
            }
        }
        let mut dropped = Vec::new();
        while self.list.len() >= MAX_ACCOUNTS {
            dropped.extend(self.list.pop());
        }
        self.list.insert(0, account);
        dropped
    }

    /// Every account, the one in use first (the web's `getAccounts`).
    pub fn ordered(&self) -> Vec<Account> {
        let current = self.current.as_deref();
        let mut list: Vec<Account> = self.list.iter().filter(|a| Some(a.user_id.as_str()) == current).cloned().collect();
        list.extend(self.list.iter().filter(|a| Some(a.user_id.as_str()) != current).cloned());
        list
    }

    /// Whether one more account can be signed in here (`canAddAccount`).
    pub fn can_add(&self) -> bool {
        self.list.len() < MAX_ACCOUNTS
    }

    /// Remembers how the open account looks, for the list (the web's
    /// `describeActive`). True when something changed.
    pub fn describe(&mut self, user_id: &str, name: &str, username: &str, avatar: Option<&str>) -> bool {
        let Some(a) = self.list.iter_mut().find(|a| a.user_id == user_id) else { return false };
        if a.name == name && a.username == username && a.avatar.as_deref() == avatar {
            return false;
        }
        a.name = name.to_owned();
        a.username = username.to_owned();
        a.avatar = avatar.map(str::to_owned);
        true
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
        Account {
            api: "http://x".into(),
            user_id: id.into(),
            session_id: format!("s-{id}"),
            name: id.into(),
            username: String::new(),
            avatar: None,
        }
    }

    #[test]
    fn limit_order_and_describe() {
        let mut a = Accounts::default();
        for id in ["1", "2", "3", "4", "5", "6"] {
            a.upsert(account(id));
        }
        assert_eq!(a.list.len(), MAX_ACCOUNTS);
        // the oldest went, the newest is first and current
        assert!(!a.list.iter().any(|x| x.user_id == "1"));
        assert_eq!(a.ordered()[0].user_id, "6");
        a.current = Some("3".into());
        assert_eq!(a.ordered()[0].user_id, "3");
        assert!(!a.can_add());
        assert!(a.describe("3", "Three", "three", Some("http://f/a")));
        assert!(!a.describe("3", "Three", "three", Some("http://f/a")));
        // a new sign-in of the same account keeps how it looks
        let mut again = account("3");
        again.name = String::new();
        a.upsert(again);
        let three = a.current().unwrap();
        assert_eq!((three.name.as_str(), three.username.as_str()), ("Three", "three"));
        assert_eq!(three.avatar.as_deref(), Some("http://f/a"));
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

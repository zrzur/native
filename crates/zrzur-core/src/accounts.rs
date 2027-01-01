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

/// The server people use unless they host their own.
pub const DEFAULT_API: &str = "https://api.zrzur.com";

/// `scheme://host[:port]` of an API address (lower case), or the text
/// itself when it is not an address.
pub fn origin_of(api: &str) -> String {
    match reqwest::Url::parse(api) {
        Ok(u) => u.origin().ascii_serialization(),
        Err(_) => api.trim_end_matches('/').to_ascii_lowercase(),
    }
}

/// True when `api` is the default server ([`DEFAULT_API`]).
pub fn is_default_server(api: &str) -> bool {
    origin_of(api) == origin_of(DEFAULT_API)
}

/// (secfix) The name an account is kept under on this device (credential
/// store entries, cache file, cache key, the accounts list): the server's
/// origin and the user id, so another server answering with the same user
/// id never reaches this account's token or cache. On the default server
/// it is the user id alone (what older versions used, so their entries
/// still open); elsewhere `<user_id>-<first 16 hex of SHA-256(origin)>`.
/// Only `[A-Za-z0-9_-]`, safe for file and entry names.
pub fn account_key(api: &str, user_id: &str) -> String {
    if is_default_server(api) {
        return user_id.to_owned();
    }
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(origin_of(api).as_bytes());
    let hash: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("{user_id}-{hash}")
}

/// One account on this device (no secret here).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    /// API address, e.g. `https://api.zrzur.com`.
    pub api: String,
    pub user_id: String,
    /// (secfix) [`account_key`] of this account. Empty in lists saved by
    /// older versions: those entries are the default server's and keyed by
    /// the user id ([`Self::key`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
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

impl Account {
    /// The name this account is kept under ([`account_key`]).
    pub fn key(&self) -> &str {
        if self.key.is_empty() {
            &self.user_id
        } else {
            &self.key
        }
    }

    /// The host of this account's server when it is not Zrzur's own, to
    /// show beside its name.
    pub fn elsewhere(&self) -> Option<String> {
        (!is_default_server(&self.api)).then(|| crate::own_server::shown_host(&self.api))
    }
}

/// Most accounts one device keeps signed in at once (the web's
/// `MAX_ACCOUNTS`, as Discord).
pub const MAX_ACCOUNTS: usize = 5;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Accounts {
    pub list: Vec<Account>,
    /// [`Account::key`] of the account in use (the user id on the default
    /// server).
    pub current: Option<String>,
}

fn accounts_file(paths: &dyn Paths) -> PathBuf {
    paths.data_dir().join("accounts.json")
}

impl Accounts {
    /// The list saved in the data folder (empty when missing or unreadable).
    pub fn load_from(paths: &dyn Paths) -> Self {
        std::fs::read(accounts_file(paths))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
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
        self.list.iter().find(|a| a.key() == id)
    }

    /// Adds or replaces `account` and makes it the one in use. What the
    /// list showed of it (name, username, avatar) stays when the new entry
    /// has none; a new account past [`MAX_ACCOUNTS`] pushes out the one not
    /// opened longest (the web's `#keep`).
    /// Returns the accounts pushed out (their tokens are the caller's to
    /// delete).
    pub fn upsert(&mut self, mut account: Account) -> Vec<Account> {
        self.current = Some(account.key().to_owned());
        if let Some(i) = self.list.iter().position(|a| a.key() == account.key()) {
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
        let mut list: Vec<Account> = self
            .list
            .iter()
            .filter(|a| Some(a.key()) == current)
            .cloned()
            .collect();
        list.extend(
            self.list
                .iter()
                .filter(|a| Some(a.key()) != current)
                .cloned(),
        );
        list
    }

    /// Whether one more account can be signed in here (`canAddAccount`).
    pub fn can_add(&self) -> bool {
        self.list.len() < MAX_ACCOUNTS
    }

    /// Remembers how the open account looks, for the list (the web's
    /// `describeActive`). True when something changed.
    pub fn describe(
        &mut self,
        key: &str,
        name: &str,
        username: &str,
        avatar: Option<&str>,
    ) -> bool {
        let Some(a) = self.list.iter_mut().find(|a| a.key() == key) else {
            return false;
        };
        if a.name == name && a.username == username && a.avatar.as_deref() == avatar {
            return false;
        }
        a.name = name.to_owned();
        a.username = username.to_owned();
        a.avatar = avatar.map(str::to_owned);
        true
    }

    /// The account kept under `key` ([`Account::key`]).
    pub fn get(&self, key: &str) -> Option<&Account> {
        self.list.iter().find(|a| a.key() == key)
    }

    /// Drops an account (by [`Account::key`]) from the list (the next one
    /// becomes current if it was) and its token from the credential store.
    pub fn remove_with(&mut self, key: &str, secure: &dyn SecureStore) {
        self.list.retain(|a| a.key() != key);
        if self.current.as_deref() == Some(key) {
            self.current = self.list.first().map(|a| a.key().to_owned());
        }
        let _ = secure.delete(key);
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
            key: String::new(),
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
        assert_eq!(
            (three.name.as_str(), three.username.as_str()),
            ("Three", "three")
        );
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

    #[test]
    fn keys_by_server_origin() {
        // the default server keeps the bare user id (older entries still open)
        assert_eq!(account_key("https://api.zrzur.com", "U1"), "U1");
        assert_eq!(account_key("https://API.zrzur.com/", "U1"), "U1");
        let other = account_key("https://chat.example.org", "U1");
        assert!(other.starts_with("U1-") && other.len() == "U1-".len() + 16);
        assert!(
            other
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_ne!(other, account_key("https://chat.example.org:8443", "U1"));
        assert_ne!(other, account_key("http://chat.example.org", "U1"));
        assert_eq!(other, account_key("https://chat.example.org/api/", "U1"));
        // the same user id on two servers: two accounts, neither replaces the other
        let mut a = Accounts::default();
        let mut home = account("U1");
        home.api = DEFAULT_API.into();
        let mut away = account("U1");
        away.api = "https://chat.example.org".into();
        away.key = account_key(&away.api, "U1");
        a.upsert(home);
        a.upsert(away.clone());
        assert_eq!(a.list.len(), 2);
        assert_eq!(a.current().unwrap().api, away.api);
        assert_eq!(
            a.list
                .iter()
                .filter_map(Account::elsewhere)
                .collect::<Vec<_>>(),
            ["chat.example.org"]
        );
        let secure = MemorySecureStore::default();
        secure.set("U1", "home-token").unwrap();
        secure.set(&away.key, "away-token").unwrap();
        a.remove_with(&away.key, &secure);
        assert_eq!(secure.get("U1").as_deref(), Some("home-token"));
        assert_eq!(a.current.as_deref(), Some("U1"));
        // an older saved list (no `key`) reads as the user id
        let old: Account = serde_json::from_str(
            r#"{"api":"https://api.zrzur.com","user_id":"U9","session_id":"S"}"#,
        )
        .unwrap();
        assert_eq!(old.key(), "U9");
    }
}

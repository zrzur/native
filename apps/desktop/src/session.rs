//! Signed-in accounts on this computer: the desktop's credential store and
//! data folder (`platform/services.rs` hands them to the core).
//!
//! The session token lives in the operating system's credential store
//! (Windows Credential Manager, macOS Keychain, Secret Service), never in a
//! plain file. A small JSON file in the app's data folder lists which
//! accounts exist (server address, user id, name) so the account switcher
//! can show them before any token is read.

use std::path::PathBuf;

/// The accounts list moved into the core (lane core, step 3):
/// `zrzur_core::accounts`, kept through `zrzur_core::session::AppCore`.
pub use zrzur_core::accounts::Accounts;

const SERVICE: &str = "chat.zrzur.desktop";

/// Folder for the app's own files (not the workspace, not drive C: rules —
/// the OS's per-user data folder, like every desktop app).
pub fn data_dir() -> PathBuf {
    // (lane screens) `ZRZUR_DATA_DIR`: a data folder of its own (test lanes,
    // so a lane's sizes, language and layouts never reach the shared one).
    // Development builds only (security, deep review): a shipped app always
    // keeps its data in the per-user folder, so a variable set by something
    // else cannot move it, or its cache, somewhere others can read.
    if cfg!(debug_assertions)
        && let Some(own) = std::env::var_os("ZRZUR_DATA_DIR").filter(|v| !v.is_empty())
    {
        let dir = PathBuf::from(own);
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    // never a shared temporary folder: without a per-user folder the app
    // does not run (fail closed)
    let base = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("share")))
        .expect("no per-user data folder (set HOME)");
    let dir = base.join(if cfg!(debug_assertions) {
        "Zrzur Native (dev)"
    } else {
        "Zrzur Native"
    });
    let _ = std::fs::create_dir_all(&dir);
    dir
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

/// The key that encrypts this account's local cache (`zrzur_cache::XChaCha`),
/// kept in the credential store next to the token, never in the data folder.
/// Made on first use; the flag is true when it was just made (an older cache
/// of the account, plain or under a lost key, is then wiped by the caller).
/// `None` when the credential store cannot keep it: then no cache at all.
pub fn cache_key(
    user_id: &str,
) -> Option<(zrzur_cache::Zeroizing<[u8; zrzur_cache::KEY_LEN]>, bool)> {
    secret_key(&format!("cache-key/{user_id}"))
}

/// The key of this account's private profile notes kept on this device
/// (`notes-key/<user>`). Unlike the cache key it stays at sign-out, like the
/// web's notes in localStorage: the notes are the person's own data.
pub fn notes_key(
    user_id: &str,
) -> Option<(zrzur_cache::Zeroizing<[u8; zrzur_cache::KEY_LEN]>, bool)> {
    secret_key(&format!("notes-key/{user_id}"))
}

/// The key of the files kept of activities (`ui/activity/cache.rs`). It goes
/// with the cache key.
pub fn activity_key(
    user_id: &str,
) -> Option<(zrzur_cache::Zeroizing<[u8; zrzur_cache::KEY_LEN]>, bool)> {
    secret_key(&activity_key_name(user_id))
}

fn activity_key_name(user_id: &str) -> String {
    format!("activity-files-key/{user_id}")
}

fn secret_key(name: &str) -> Option<(zrzur_cache::Zeroizing<[u8; zrzur_cache::KEY_LEN]>, bool)> {
    let entry = keyring::Entry::new(SERVICE, name).ok()?;
    if let Ok(stored) = entry.get_password() {
        let stored = zrzur_cache::Zeroizing::new(stored);
        if let Some(key) = from_hex(stored.trim()) {
            return Some((key, false));
        }
        log::warn!("the key of the local cache is unreadable, making a new one");
    }
    let key = zrzur_cache::XChaCha::new_key().ok()?;
    let hex =
        zrzur_cache::Zeroizing::new(key.iter().map(|b| format!("{b:02x}")).collect::<String>());
    if let Err(e) = entry.set_password(&hex) {
        log::warn!("the credential store refused the key of the local cache: {e}");
        return None;
    }
    // read back: a store that forgets would leave a cache nobody can open
    let back = zrzur_cache::Zeroizing::new(entry.get_password().ok()?);
    (back.trim() == hex.as_str()).then_some((key, true))
}

/// Every way an account ends here comes by: the key of its cache goes, and
/// the files kept of its activities with their key.
pub fn delete_cache_key(user_id: &str) {
    crate::ui::activity::cache::forget_account(user_id);
    for entry in [
        cache_key_entry(user_id),
        keyring::Entry::new(SERVICE, &activity_key_name(user_id)),
    ]
    .into_iter()
    .flatten()
    {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => log::warn!("cache key: {e}"),
        }
    }
}

/// Everything this device keeps of an account that is gone: its encrypted
/// cache (with what it kept while not open) and the key of that cache.
pub fn wipe_local_account(user_id: &str) {
    let _ = zrzur_cache::Cache::wipe_account(&data_dir().join("cache"), user_id);
    delete_cache_key(user_id);
}

fn cache_key_entry(user_id: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("cache-key/{user_id}"))
}

fn from_hex(s: &str) -> Option<zrzur_cache::Zeroizing<[u8; zrzur_cache::KEY_LEN]>> {
    let bytes = s.as_bytes();
    if bytes.len() != zrzur_cache::KEY_LEN * 2 {
        return None;
    }
    let mut key = zrzur_cache::Zeroizing::new([0u8; zrzur_cache::KEY_LEN]);
    for (i, pair) in bytes.chunks(2).enumerate() {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        key[i] = (hi * 16 + lo) as u8;
    }
    Some(key)
}

/// (secfix) Servers other than Zrzur's own that the person agreed to sign
/// in to on this computer (origins, one per line). Zrzur's own server
/// needs no agreement.
fn servers_file() -> PathBuf {
    data_dir().join("servers-allowed")
}

/// True for Zrzur's own server, or one the person agreed to
/// ([`approve_server`]).
pub fn server_approved(api: &str) -> bool {
    if zrzur_core::accounts::is_default_server(api) {
        return true;
    }
    let origin = zrzur_core::accounts::origin_of(api);
    std::fs::read_to_string(servers_file()).is_ok_and(|s| s.lines().any(|l| l.trim() == origin))
}

/// Remembers that the person agreed to sign in to `api`'s server.
pub fn approve_server(api: &str) {
    zrzur_core::net_policy::accept_plain(api);
    if server_approved(api) {
        return;
    }
    let mut list = std::fs::read_to_string(servers_file()).unwrap_or_default();
    if !list.is_empty() && !list.ends_with('\n') {
        list.push('\n');
    }
    list.push_str(&zrzur_core::accounts::origin_of(api));
    list.push('\n');
    let _ = std::fs::write(servers_file(), list);
}

/// At start: the servers on a private network the person agreed to use
/// without encryption may be talked to again (their saved accounts too).
pub fn accept_plain_servers() {
    for origin in std::fs::read_to_string(servers_file())
        .unwrap_or_default()
        .lines()
    {
        zrzur_core::net_policy::accept_plain(origin.trim());
    }
}

fn sign_in_server_file() -> PathBuf {
    data_dir().join("sign-in-server")
}

/// Keeps the server chosen on the sign-in page for the next sign-in. Saved
/// accounts keep their own ([`Accounts`]).
pub fn save_sign_in_server(api: &str) {
    let done = if zrzur_core::accounts::is_default_server(api) {
        match std::fs::remove_file(sign_in_server_file()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    } else {
        std::fs::write(sign_in_server_file(), api)
    };
    if let Err(e) = done {
        log::warn!("the server chosen for signing in was not kept: {e}");
    }
}

/// The server chosen last, when it is not Zrzur's own. Only one the person
/// agreed to, and only an address the app may talk to.
pub fn load_sign_in_server() -> Option<String> {
    let api = std::fs::read_to_string(sign_in_server_file())
        .ok()?
        .trim()
        .to_owned();
    (zrzur_core::net_policy::api_url_allowed(&api) && server_approved(&api)).then_some(api)
}

/// The chosen interface language, kept outside any account (the sign-in
/// screen uses it too).
pub fn save_locale(code: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::write(data_dir().join("locale"), code)
}

pub fn load_locale() -> Option<String> {
    std::fs::read_to_string(data_dir().join("locale"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn save_text_size(size: f32) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::write(data_dir().join("text-size"), size.to_string())
}

pub fn load_text_size() -> Option<f32> {
    std::fs::read_to_string(data_dir().join("text-size"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

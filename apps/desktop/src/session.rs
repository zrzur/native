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
pub use zrzur_core::accounts::{Account, Accounts};

const SERVICE: &str = "chat.zrzur.desktop";

/// Folder for the app's own files (not the workspace, not drive C: rules —
/// the OS's per-user data folder, like every desktop app).
pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join(if cfg!(debug_assertions) { "Zrzur Native (dev)" } else { "Zrzur Native" });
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

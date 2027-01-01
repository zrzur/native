//! The desktop's side of `zrzur_core::platform` (lane core, step 2): the
//! core's device traits, each wrapping code the app already had.
//!
//! - [`Paths`]: `session::data_dir()` (the OS's per-user data folder)
//! - [`SecureStore`]: the OS credential store through `keyring`
//!   (`session::{store,load,delete}_token`)
//! - [`Notifier`]: `notify::show` (the plain system notification; message
//!   toasts with reply and picture stay in `parity/toast.rs`, which needs the
//!   app state)
//! - [`IdleSource`]: `parity::idle::idle_for` (last input on the computer)
//! - [`FileSource`]: files from disk

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use zrzur_core::platform::{
    FileSource, IdleSource, Notification, Notifier, Paths, Platform, SecureStore,
};

pub struct DesktopPaths;

impl Paths for DesktopPaths {
    fn data_dir(&self) -> PathBuf {
        crate::session::data_dir()
    }
}

pub struct Keyring;

impl SecureStore for Keyring {
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        crate::session::store_token(key, secret).map_err(|e| e.to_string())
    }
    fn get(&self, key: &str) -> Option<String> {
        crate::session::load_token(key)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        crate::session::delete_token(key).map_err(|e| e.to_string())
    }
}

pub struct SystemNotifier;

impl Notifier for SystemNotifier {
    fn notify(&self, n: Notification) {
        if crate::notify::enabled() {
            crate::notify::show(n.title, n.body);
        }
    }
}

pub struct LastInput;

impl IdleSource for LastInput {
    fn idle_for(&self) -> Option<Duration> {
        crate::parity::idle::idle_for()
    }
}

pub struct DiskFiles;

impl FileSource for DiskFiles {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }
}

/// The services handed to `zrzur_core::session::AppCore`.
pub fn desktop() -> Platform {
    Platform {
        paths: Arc::new(DesktopPaths),
        secure: Arc::new(Keyring),
        notifier: Arc::new(SystemNotifier),
        idle: Arc::new(LastInput),
        files: Arc::new(DiskFiles),
    }
}

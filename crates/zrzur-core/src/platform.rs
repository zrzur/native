//! What the core needs from the device it runs on, as traits each app
//! implements: the desktop app wraps its own code (`apps/desktop/src/
//! platform/services.rs`), a phone app implements them in Kotlin or Swift
//! through `zrzur-ffi`. The core never calls an OS API itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Where the app keeps its own files (accounts list, caches, settings).
pub trait Paths: Send + Sync {
    /// The per-user data folder; created by the caller when missing.
    fn data_dir(&self) -> PathBuf;
}

/// Secrets (session tokens) in the OS's credential store: Windows
/// Credential Manager, macOS/iOS Keychain, Android Keystore, Secret Service.
pub trait SecureStore: Send + Sync {
    fn set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn get(&self, key: &str) -> Option<String>;
    /// Deleting a missing key is not an error.
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// One notification to show (already decided by
/// `zrzur_logic` / the app's notification rules).
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    /// The conversation it opens when clicked.
    pub channel: Option<String>,
    pub message: Option<String>,
    pub author: Option<String>,
}

/// Shows notifications (toast, system notification, phone push).
pub trait Notifier: Send + Sync {
    fn notify(&self, notification: Notification);
}

/// How long the person has not touched the device (automatic Idle).
pub trait IdleSource: Send + Sync {
    /// `None` when the platform cannot tell.
    fn idle_for(&self) -> Option<Duration>;
}

/// Reads the bytes of a file to upload: a path on desktop, a content URI
/// (Android) or a security-scoped URL (iOS) carried in the path on phones.
pub trait FileSource: Send + Sync {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>>;
}

/// Everything above, handed to [`crate::session::AppCore::new`].
#[derive(Clone)]
pub struct Platform {
    pub paths: Arc<dyn Paths>,
    pub secure: Arc<dyn SecureStore>,
    pub notifier: Arc<dyn Notifier>,
    pub idle: Arc<dyn IdleSource>,
    pub files: Arc<dyn FileSource>,
}

impl Platform {
    /// Plain implementations for tests and tools: a folder, secrets in
    /// memory, notifications dropped, idle unknown, files from disk.
    pub fn plain(data_dir: PathBuf) -> Self {
        Self {
            paths: Arc::new(FixedPaths(data_dir)),
            secure: Arc::new(MemorySecureStore::default()),
            notifier: Arc::new(NoNotifier),
            idle: Arc::new(NoIdle),
            files: Arc::new(DiskFiles),
        }
    }
}

/// A fixed data folder.
pub struct FixedPaths(pub PathBuf);

impl Paths for FixedPaths {
    fn data_dir(&self) -> PathBuf {
        self.0.clone()
    }
}

/// Secrets kept in memory only (tests; never for real sessions).
#[derive(Default)]
pub struct MemorySecureStore(parking_lot::Mutex<std::collections::HashMap<String, String>>);

impl SecureStore for MemorySecureStore {
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        self.0.lock().insert(key.to_owned(), secret.to_owned());
        Ok(())
    }
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().get(key).cloned()
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.lock().remove(key);
        Ok(())
    }
}

/// Drops every notification.
pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn notify(&self, _: Notification) {}
}

/// Never knows the idle time.
pub struct NoIdle;

impl IdleSource for NoIdle {
    fn idle_for(&self) -> Option<Duration> {
        None
    }
}

/// Reads files from the local disk (`std::fs::read`).
pub struct DiskFiles;

impl FileSource for DiskFiles {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }
}

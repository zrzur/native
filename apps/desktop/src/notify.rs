//! Desktop notifications: the on/off switch (Settings → Notifications) and
//! the plain system notification. Which message notifies is decided in the
//! core (`zrzur_core::notify::decide`, through `logic::notifications`); the
//! older copy of those rules that lived here (unused) is gone (lane core).

use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Reads the saved choice (Settings → Notifications) at start.
pub fn init() {
    let off = std::fs::read_to_string(crate::session::data_dir().join("notifications"))
        .is_ok_and(|v| v.trim() == "off");
    ENABLED.store(!off, Ordering::Relaxed);
    init_content();
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    let dir = crate::session::data_dir();
    let _ = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(dir.join("notifications"), if on { "on" } else { "off" }));
}

static SHOW_CONTENT: AtomicBool = AtomicBool::new(true);

/// Whether a message notification shows the message text (privacy lane).
/// Off: it says only who wrote ("New message"), so nothing of the text lands
/// in the system's notification history. Read at start with [`init_content`].
pub fn show_content() -> bool {
    SHOW_CONTENT.load(Ordering::Relaxed)
}

pub fn init_content() {
    let off = std::fs::read_to_string(crate::session::data_dir().join("notification-content"))
        .is_ok_and(|v| v.trim() == "off");
    SHOW_CONTENT.store(!off, Ordering::Relaxed);
}

pub fn set_show_content(on: bool) {
    SHOW_CONTENT.store(on, Ordering::Relaxed);
    let dir = crate::session::data_dir();
    let _ = std::fs::create_dir_all(&dir).and_then(|_| {
        std::fs::write(
            dir.join("notification-content"),
            if on { "on" } else { "off" },
        )
    });
}

/// Shows the notification without holding up the window.
pub fn show(title: String, body: String) {
    // the system draws it, so viewers would see it
    if crate::ui::hide_all::on() {
        return;
    }
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&title).body(&body).appname("Zrzur");
        // shown under "Zrzur" with its icon (platform/identity.rs registers the id)
        #[cfg(windows)]
        n.app_id(crate::platform::identity::APP_ID);
        // a Mac shows it under the app of this bundle id (else the Finder's)
        #[cfg(target_os = "macos")]
        {
            static NAMED: std::sync::Once = std::sync::Once::new();
            NAMED.call_once(|| {
                if let Err(e) = notify_rust::set_application(crate::platform::identity::APP_ID) {
                    log::debug!("notifications keep the system's name: {e}");
                }
            });
        }
        if let Err(e) = n.show() {
            log::warn!("notification not shown: {e}");
        }
    });
}

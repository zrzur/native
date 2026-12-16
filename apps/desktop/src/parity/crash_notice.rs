//! After a crash, the next start says so in a small notice with a "Logs"
//! button that opens the folder with the crash log (platform/crash.rs).
//! Nothing is ever sent anywhere: the log stays on this computer, for the
//! person to look at or attach to a report themselves.

use gpui::{AnyWindowHandle, App};
use zrzur_i18n::t;

/// Was the last run ended by a crash? (the marker is removed: asked once)
pub fn crashed_last_time() -> bool {
    let marker = crate::platform::crash::marker();
    let crashed = marker.exists();
    if crashed {
        let _ = std::fs::remove_file(&marker);
    }
    crashed
}

pub fn start(window: AnyWindowHandle, cx: &mut App) {
    // (lane toggles) the marker goes either way; the notice only when wanted
    if !crashed_last_time() || !crate::desktop::current().crash_notice {
        return;
    }
    // (lane motion) the app's one toast (kit/snackbar.rs)
    let _ = window;
    let notice = crate::ui::kit::snackbar::SnackbarItem::new(t("Something went wrong").into_owned())
        .closeable()
        // (lane features) it goes by itself like the web's other notices
        // (Snackbar.tsx 5000 ms; a little longer here for the Logs button)
        .auto_close(10_000)
        .action(t("Logs").into_owned(), |_, cx| cx.reveal_path(&crate::platform::crash::log_path()));
    crate::ui::kit::snackbar::Snackbars::show(notice, cx);
}

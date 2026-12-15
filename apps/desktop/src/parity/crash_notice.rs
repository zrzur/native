//! After a crash, the next start says so in a small notice with a "Logs"
//! button that opens the folder with the crash log (platform/crash.rs).
//! Nothing is ever sent anywhere: the log stays on this computer, for the
//! person to look at or attach to a report themselves.

use gpui::{AnyWindowHandle, App};
use gpui_component::WindowExt as _;
use gpui_component::button::Button;
use gpui_component::notification::Notification;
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
    let _ = window.update(cx, |_, window, cx| {
        let notice = Notification::new().title(t("Something went wrong").into_owned()).action(|_, _, _| {
            Button::new("crash-logs").label(t("Logs").into_owned()).on_click(|_, _, cx| {
                cx.reveal_path(&crate::platform::crash::log_path());
            })
        });
        window.push_notification(notice, cx);
    });
}

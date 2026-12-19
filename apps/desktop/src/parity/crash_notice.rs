//! After a crash, the next start says so in a small notice with a "Logs"
//! button that opens the folder with the crash log (platform/crash.rs).
//! Nothing is ever sent anywhere: the log stays on this computer, for the
//! person to look at or attach to a report themselves.

use gpui::{AnyWindowHandle, App, IntoElement as _};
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
    // (security L1) the crash files may hold private things from that
    // session: say so before anyone sends them
    let notice = crate::ui::kit::snackbar::SnackbarItem::new(t("Something went wrong").into_owned())
        .content(|| {
            use gpui::{ParentElement as _, Styled as _};
            gpui_component::v_flex()
                .gap(gpui::px(2.))
                .child(crate::ui::dir_text::says(t("Something went wrong")))
                .child(
                    gpui::div()
                        .text_size(gpui::px(12.))
                        .opacity(0.8)
                        .child(crate::ui::dir_text::says(t("The crash files can hold private things from that session. Send them only privately, to people you trust."))),
                )
                .into_any_element()
        })
        .closeable()
        // (lane features) it goes by itself like the web's other notices
        // (Snackbar.tsx 5000 ms; a little longer here for the Logs button)
        .auto_close(10_000)
        .action(t("Logs").into_owned(), |_, cx| cx.reveal_path(&crate::platform::crash::log_path()));
    crate::ui::kit::snackbar::Snackbars::show(notice, cx);
}

//! After a crash, the next start says so in a small notice: "Zrzur closed
//! unexpectedly", with "Send log" and "Show log".
//!
//! (release 27, B8) "Send log" sends the crash log (platform/crash.rs
//! `report`: the end of `crash.log`, the app version and the system) as a
//! bug report through the report form's own channel (`POST /bugs/`), so the
//! team sees it in the bug queue. Nothing is sent without that click; the
//! minidumps never leave the computer. Settings › Advanced has the same
//! "Send crash log" for later.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{AnyWindowHandle, App, Entity, IntoElement as _};
use zrzur_i18n::t;

use crate::state::AppState;

/// Was the last run ended by a crash? (the marker is removed: asked once)
pub fn crashed_last_time() -> bool {
    let marker = crate::platform::crash::marker();
    let crashed = marker.exists();
    if crashed {
        let _ = std::fs::remove_file(&marker);
    }
    crashed
}

pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    // (lane toggles) the marker goes either way; the notice only when wanted
    if !crashed_last_time() || !crate::desktop::current().crash_notice {
        return;
    }
    // (lane motion) the app's one toast (kit/snackbar.rs)
    let _ = window;
    let notice = crate::ui::kit::snackbar::SnackbarItem::new(t("Zrzur closed unexpectedly").into_owned())
        .content(|| {
            use gpui::{InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _};
            gpui_component::v_flex()
                .gap(gpui::px(2.))
                .child(crate::ui::dir_text::says(t("Zrzur closed unexpectedly")))
                .child(gpui::div().text_size(gpui::px(12.)).opacity(0.8).child(crate::ui::dir_text::says(t(
                    "Send the crash log to the Zrzur team? It holds the app version, your system and where in the code it stopped, never your messages.",
                ))))
                // the folder with the log, as before ("Logs")
                .child(
                    gpui::div()
                        .id("crash-show-log")
                        .text_size(gpui::px(12.))
                        .underline()
                        .cursor_pointer()
                        .child(crate::ui::dir_text::says(t("Show log")))
                        .on_click(|_, _, cx| cx.reveal_path(&crate::platform::crash::log_path())),
                )
                .into_any_element()
        })
        .closeable()
        .action(t("Send log").into_owned(), move |_, cx| send(&state, cx));
    crate::ui::kit::snackbar::Snackbars::show(notice, cx);
}

/// One send at a time (a second click while it goes does nothing)
static SENDING: AtomicBool = AtomicBool::new(false);

/// Sends the crash log as a bug report, after the person's click only;
/// says how it went in a notice.
pub fn send(state: &Entity<AppState>, cx: &mut App) {
    use crate::ui::kit::snackbar::notify;
    let Some(api) = state.read(cx).api.clone() else {
        notify(t("Sign in to send the crash log.").into_owned(), cx);
        return;
    };
    let Some(report) = crate::platform::crash::report() else {
        notify(
            t("There is no crash log on this computer.").into_owned(),
            cx,
        );
        return;
    };
    if SENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let sent = matches!(
            crate::runtime::run(async move { api.bug_report(report).await }).await,
            Ok(Ok(_))
        );
        SENDING.store(false, Ordering::SeqCst);
        let _ = cx.update(|cx| {
            let text = if sent {
                t("Crash log sent. Thank you!")
            } else {
                t("The crash log could not be sent. Try again later.")
            };
            notify(text.into_owned(), cx);
        });
    })
    .detach();
}

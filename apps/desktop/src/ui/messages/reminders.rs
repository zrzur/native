//! (G-042) A reminder that comes due while the app is open, as the web's
//! `MentionsPanel.tsx` `onDue` (fed by `savedStore.ts` `attachReminders`):
//! a notice with a way to the message ("Open message", or "Show reminders"
//! when the message is gone), and a system notification when the window is
//! in the background.

use gpui::{App, Entity};
use zrzur_core::models as v0;
use zrzur_core::types::EventV1;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::kit::snackbar::{SnackbarItem, Snackbars};

/// The notice's words: the message's start (80 characters), or the line
/// for a message that is no longer there.
pub fn notice_text(plain: Option<&str>) -> String {
    match plain {
        Some(text) => crate::ui::tf("Reminder: {0}", &[crate::ui::arg(cut(text, 80))]),
        None => t("A reminder is due, but its message is no longer available.").into_owned(),
    }
}

/// `.slice(0, n)` in characters.
pub fn cut(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// `MessageReminderDue`, when saving and reminders are on for this server.
pub fn on_gateway(e: &EventV1, state: &Entity<AppState>, cx: &mut App) {
    let EventV1::MessageReminderDue(due) = e else {
        return;
    };
    let (text, body, target) = {
        let s = state.read(cx);
        if !s
            .config
            .as_ref()
            .is_some_and(|c| c.feature("saved_reminders"))
        {
            return;
        }
        let r = &due.reminder;
        // `messageOf`: the event's message, else the one already loaded
        let message: Option<v0::Message> = due
            .message
            .clone()
            .or_else(|| {
                s.store
                    .messages
                    .get(&r.channel)
                    .and_then(|l| l.by_id.get(&r.message).cloned())
            })
            .filter(|_| r.available);
        let plain = message.as_ref().map(|m| {
            zrzur_core::notify::markdown_to_text(&s.store, m.content.as_deref().unwrap_or_default())
        });
        let text = notice_text(plain.as_deref());
        let body = plain
            .as_deref()
            .map(|p| cut(p, 200))
            .unwrap_or_else(|| text.clone());
        (
            text,
            body,
            message.map(|m| (m.channel.clone(), m.id.clone())),
        )
    };
    // streamer mode: the window with the reminder is hidden from viewers; the
    // system's own notification cannot be, so it does not say what for
    use crate::ui::stream_privacy::{Notice, masked, notice_own, reminder_shown};
    let quiet = notice_own();
    let body = if quiet == Notice::Full {
        body
    } else {
        String::new()
    };
    let text = if masked() {
        t("Reminder").into_owned()
    } else {
        text
    };
    let label = if target.is_some() {
        t("Open message")
    } else {
        t("Show reminders")
    }
    .into_owned();
    let st = state.clone();
    let go = move |window: &mut gpui::Window, cx: &mut App| match &target {
        Some((channel, message)) => crate::ui::jump::jump_to(&st, channel, message, cx),
        None => crate::ui::inbox::open(window, cx, &st, crate::ui::inbox::View::Reminders),
    };
    let shown = Snackbars::show(SnackbarItem::new(text).closeable().action(label, go), cx);
    reminder_shown(shown);
    // `document.hidden`: no window of the app in front
    if cx.active_window().is_none() && crate::notify::enabled() && quiet != Notice::None {
        crate::notify::show(t("Reminder").into_owned(), body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_words() {
        assert_eq!(notice_text(Some("hello")), "Reminder: hello");
        assert_eq!(
            notice_text(None),
            "A reminder is due, but its message is no longer available."
        );
        let long = "ب".repeat(100);
        assert_eq!(
            notice_text(Some(&long)),
            format!("Reminder: {}", "ب".repeat(80))
        );
    }
}

//! The app side of the message notification rules: the decision itself is
//! GPUI-free in the core (`zrzur_core::notify::decide`, lane core step 6,
//! with unit tests there); here the app adds what only it knows (the
//! person's stores, focus), translates the body and plays the sound.

use zrzur_core::Store;
use zrzur_core::models as v0;
use zrzur_core::notify::{Decision, NotifyContext};
use zrzur_i18n::{t, t_args};
use zrzur_logic::client::notifications_controller::NotifyText;
use zrzur_logic::state::sounds::SoundKey;

/// A [`NotifyText`] in the app's language.
pub fn text(body: &NotifyText) -> String {
    match body {
        NotifyText::Plain(s) => s.clone(),
        NotifyText::Msgid { id, args } if args.is_empty() => t(id).into_owned(),
        NotifyText::Msgid { id, args } => {
            let names: Vec<String> = (0..args.len()).map(|i| i.to_string()).collect();
            let pairs: Vec<(&str, zrzur_i18n::Arg<'_>)> = names
                .iter()
                .zip(args)
                .map(|(n, a)| (n.as_str(), a.as_str().into()))
                .collect();
            t_args(id, &pairs)
        }
    }
}

/// The decision for `message`, without drawing or sound: the person's
/// stores and the notifications switch read here, the rules in the core.
pub fn decide(
    store: &Store,
    message: &v0::Message,
    open_channel: Option<&str>,
    focused: bool,
    visible: bool,
) -> Option<Decision> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let stores = super::stores().lock();
    zrzur_core::notify::decide(
        store,
        message,
        &NotifyContext {
            enabled: crate::notify::enabled(),
            open_channel,
            focused,
            visible,
            options: &stores.notifications,
            streamer: stores.settings.streamer_mode(),
            now_ms,
        },
    )
}

/// `(title, body)` to show for `message`, or `None` when it stays quiet.
/// Plays the message sound when the web would.
pub fn for_message(
    store: &Store,
    message: &v0::Message,
    open_channel: Option<&str>,
    focused: bool,
    visible: bool,
    cx: &gpui::App,
) -> Option<(String, String)> {
    let shown = decide(store, message, open_channel, focused, visible)?;
    if shown.sound {
        super::sounds::play(SoundKey::Message, false, cx);
    }
    // streamer mode: the system draws notifications, so viewers see them
    use crate::ui::stream_privacy::Notice;
    match crate::ui::stream_privacy::notice(store, &message.channel) {
        Notice::Full => {}
        Notice::Bare => {
            return Some((
                t("Private conversation").into_owned(),
                t("New message").into_owned(),
            ));
        }
        Notice::None => return None,
    }
    // (privacy lane) "Message content" off: only who wrote, never the text
    if !crate::notify::show_content() {
        return Some((shown.title, t("New message").into_owned()));
    }
    Some((
        shown.title,
        shown.body.as_ref().map(text).unwrap_or_default(),
    ))
}

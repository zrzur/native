//! Message-list and message-box parts of the web's `features/messaging`
//! folder that the chat view (`ui/chat.rs`) draws through small calls:
//!
//! - [`autocomplete`]: `floating/AutoComplete.tsx`
//! - [`bars`]: `bars/FloatingIndicator.tsx`, `bars/JumpToBottom.tsx`,
//!   `bars/NewMessages.tsx`
//! - [`folds`]: `elements/BlockedMessage.tsx`, `elements/IgnoredMessage.tsx`
//! - [`system`]: `elements/SystemMessageIcon.tsx`, `elements/RaidAlert.tsx`,
//!   `elements/PollEnded.tsx`
//! - [`sticker`]: `stickers/MessageStickerView.tsx`
//! - [`media_picker`]: `picker/CompositionMediaPicker.tsx`, `picker/GifPicker.tsx`,
//!   `picker/StickerPicker.tsx`
//! - [`reply_preview`]: `composition/MessageReplyPreview.tsx`
//! - [`media`]: `elements/VoiceMessage.tsx`, `elements/MediaPlayer.tsx`,
//!   `elements/LazyMediaPlayer.tsx`, `elements/PlaybackFailure.tsx`
//! - [`recorder`]: `composition/VoiceRecorder.tsx`
//! - [`shield`]: `elements/Shielded.tsx`, `elements/ShieldedMedia.tsx`
//! - [`drop`]: `utils/files/FileDropAnywhereCollector.tsx`
//! - [`bot_invite`]: `elements/BotInvite.tsx`

pub mod autocomplete;
pub mod bars;
pub mod bot_invite;
/// (lane media) custom emoji shown as pictures in the message box
pub mod composer_emoji;
#[cfg(debug_assertions)]
pub mod dev;
pub mod drop;
pub mod folds;
pub mod hover;
/// (scrolling) row changes told to the list one by one
pub mod list_diff;
pub mod load_failure;
pub mod long_message;
pub mod media;
pub mod media_picker;
pub mod recorder;
pub mod reminders;
pub mod reply_preview;
/// frame timing of the conversation (`ZRZUR_PERF_SCROLL`)
pub mod scroll_perf;
pub mod shield;
pub mod slowmode;
pub mod sticker;
pub mod system;
pub mod unread_callout;
pub mod voice_ogg;

use gpui::{App, Entity};

use crate::state::AppState;

/// Runs a core API call off the UI thread and hands the result (or the
/// error in the person's language) back, outside of any view.
pub fn call<T, Fut>(
    state: &Entity<AppState>,
    cx: &mut App,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(Result<T, String>, &mut App) + 'static,
) where
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn(async move |cx| {
        let result = match crate::runtime::run(fut).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(crate::errors::error_text(&e)),
            Err(e) => Err(e.to_string()),
        };
        cx.update(|cx| {
            done(result, cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

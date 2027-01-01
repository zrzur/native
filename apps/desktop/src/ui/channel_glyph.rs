//! The drawing that stands for a channel, the same one in the channel list,
//! the header, the quick switcher and the suggestions (channelGlyph.ts).

use crate::state::AppState;
use zrzur_core::models as v0;

/// Rules have a drawing of their own (`rules_icon`), a room maker and a
/// locked room theirs (`sidebar.rs`).
pub fn channel_glyph(s: &AppState, channel: &str) -> &'static str {
    let Some(v0::Channel::TextChannel {
        voice,
        forum,
        thread,
        ..
    }) = s.store.channels.get(channel)
    else {
        return "hash";
    };
    if super::voice::stage::is_stage(s, channel) {
        "waveform"
    } else if voice.is_some() {
        "speaker-high"
    } else if forum.is_some() {
        "note-pencil"
    } else if thread.is_some() {
        "chat-circle"
    } else if zrzur_core::thread_extra::of(channel).announcement {
        "megaphone"
    } else {
        "hash"
    }
}

/// The channel a thread or a post belongs to
pub fn parent(s: &AppState, channel: &str) -> Option<String> {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel {
            parent,
            thread: Some(_),
            ..
        }) => parent.clone(),
        _ => None,
    }
}

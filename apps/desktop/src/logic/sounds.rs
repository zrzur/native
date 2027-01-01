//! `components/client/Sounds.tsx` (SoundController): the web's sound files
//! (`public/assets/sounds`), played on the speakers chosen in Voice & Video,
//! following the `sounds` store (a sound switched off never plays, except
//! its preview on the settings page).

use std::sync::Arc;

use gpui::App;
use parking_lot::Mutex;
use zrzur_logic::state::sounds::SoundKey;
use zrzur_voice::sound::{Clip, Sound};

/// `SOUND_ASSETS`: every event and its file.
fn asset(key: SoundKey) -> &'static [u8] {
    match key {
        SoundKey::Deafen => include_bytes!("../../assets/sounds/deafen.wav"),
        SoundKey::Message => include_bytes!("../../assets/sounds/message_sound.ogg"),
        SoundKey::Mute => include_bytes!("../../assets/sounds/mute.wav"),
        SoundKey::RingtoneIncoming => include_bytes!("../../assets/sounds/ringtone_incoming.wav"),
        SoundKey::RingtoneOutgoing => include_bytes!("../../assets/sounds/ringtone_outgoing.wav"),
        SoundKey::StreamEnd => include_bytes!("../../assets/sounds/stream_end.wav"),
        SoundKey::StreamStart => include_bytes!("../../assets/sounds/stream_start.wav"),
        SoundKey::StreamViewerJoin => include_bytes!("../../assets/sounds/stream_viewer_join.wav"),
        SoundKey::StreamViewerLeave => {
            include_bytes!("../../assets/sounds/stream_viewer_leave.wav")
        }
        SoundKey::Undeafen => include_bytes!("../../assets/sounds/undeafen.wav"),
        SoundKey::Unmute => include_bytes!("../../assets/sounds/unmute.wav"),
        SoundKey::UserJoinVoice => include_bytes!("../../assets/sounds/user_join_voice.wav"),
        SoundKey::UserLeaveVoice => include_bytes!("../../assets/sounds/user_leave_voice.wav"),
        SoundKey::UserMoved => include_bytes!("../../assets/sounds/user_moved.wav"),
    }
}

/// Decoded once, kept (small clips).
fn clip(key: SoundKey) -> Option<Arc<Clip>> {
    static CACHE: Mutex<Vec<(SoundKey, Arc<Clip>)>> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock();
    if let Some((_, c)) = cache.iter().find(|(k, _)| *k == key) {
        return Some(c.clone());
    }
    let bytes = asset(key);
    let decoded = zrzur_voice::sound::decode_wav(bytes)
        .or_else(|| zrzur_voice::sound::decode(bytes.to_vec()).ok())?;
    let c = Arc::new(decoded);
    cache.push((key, c.clone()));
    Some(c)
}

/// The speakers chosen in Voice & Video (`preferredAudioOutputDevice`).
fn output(cx: &App) -> String {
    crate::voice::get(cx)
        .map(|v| v.read(cx).settings().output.clone())
        .unwrap_or_default()
}

/// The settings preview playing (`previewNode`).
static PREVIEW: Mutex<Option<Sound>> = Mutex::new(None);

fn start(key: SoundKey, cx: &App, looped: bool) -> Option<Sound> {
    let clip = clip(key)?;
    Some(zrzur_voice::sound::play(clip, &output(cx), 0.5, looped))
}

/// `canPlay`: never a sound switched off.
pub fn can_play(key: SoundKey) -> bool {
    super::stores().lock().sounds.enabled(key)
}

/// `playSound(sound, force)`: whether it was started.
pub fn play(key: SoundKey, force: bool, cx: &App) -> bool {
    if !force && !can_play(key) {
        return false;
    }
    match start(key, cx, false) {
        Some(s) => {
            // a one-shot clip ends by itself; dropping the handle would cut it
            // off, and sounds may overlap as on the web
            std::mem::forget(s);
            true
        }
        None => {
            log::warn!("[sounds] \"{}\" did not play", key.as_str());
            false
        }
    }
}

/// `loop(sound)`: ringtones, until the returned sound is dropped or stopped;
/// `None` when the sound is off.
pub fn looped(key: SoundKey, cx: &App) -> Option<Sound> {
    if !can_play(key) {
        return None;
    }
    start(key, cx, true)
}

/// `preview(sound)`: plays even when the event is off and replaces any
/// preview still playing.
pub fn preview(key: SoundKey, cx: &App) -> bool {
    let mut slot = PREVIEW.lock();
    *slot = None;
    *slot = start(key, cx, false);
    slot.is_some()
}

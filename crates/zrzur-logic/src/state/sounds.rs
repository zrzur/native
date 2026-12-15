//! `components/state/stores/Sounds.ts` (store "sounds").

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, read};

/// `keyof TypeSounds`, in the web's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundKey {
    Deafen,
    Message,
    Mute,
    RingtoneIncoming,
    RingtoneOutgoing,
    StreamEnd,
    StreamStart,
    StreamViewerJoin,
    StreamViewerLeave,
    Undeafen,
    Unmute,
    UserJoinVoice,
    UserLeaveVoice,
    UserMoved,
}

impl SoundKey {
    pub const ALL: [Self; 14] = [
        Self::Deafen,
        Self::Message,
        Self::Mute,
        Self::RingtoneIncoming,
        Self::RingtoneOutgoing,
        Self::StreamEnd,
        Self::StreamStart,
        Self::StreamViewerJoin,
        Self::StreamViewerLeave,
        Self::Undeafen,
        Self::Unmute,
        Self::UserJoinVoice,
        Self::UserLeaveVoice,
        Self::UserMoved,
    ];

    /// The JSON key.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deafen => "deafen",
            Self::Message => "message",
            Self::Mute => "mute",
            Self::RingtoneIncoming => "ringtoneIncoming",
            Self::RingtoneOutgoing => "ringtoneOutgoing",
            Self::StreamEnd => "streamEnd",
            Self::StreamStart => "streamStart",
            Self::StreamViewerJoin => "streamViewerJoin",
            Self::StreamViewerLeave => "streamViewerLeave",
            Self::Undeafen => "undeafen",
            Self::Unmute => "unmute",
            Self::UserJoinVoice => "userJoinVoice",
            Self::UserLeaveVoice => "userLeaveVoice",
            Self::UserMoved => "userMoved",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// `TypeSounds`: every sound on by default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sounds {
    pub deafen: bool,
    pub message: bool,
    pub mute: bool,
    pub ringtone_incoming: bool,
    pub ringtone_outgoing: bool,
    pub stream_end: bool,
    pub stream_start: bool,
    pub stream_viewer_join: bool,
    pub stream_viewer_leave: bool,
    pub undeafen: bool,
    pub unmute: bool,
    pub user_join_voice: bool,
    pub user_leave_voice: bool,
    pub user_moved: bool,
}

impl StoreKind for Sounds {
    const KEY: &'static str = "sounds";

    fn default_value() -> Self {
        Self::clean(&Value::Null)
    }

    fn clean(input: &Value) -> Self {
        let b = |k: SoundKey| read::bool_or(input, k.as_str(), true);
        Self {
            deafen: b(SoundKey::Deafen),
            message: b(SoundKey::Message),
            mute: b(SoundKey::Mute),
            ringtone_incoming: b(SoundKey::RingtoneIncoming),
            ringtone_outgoing: b(SoundKey::RingtoneOutgoing),
            stream_end: b(SoundKey::StreamEnd),
            stream_start: b(SoundKey::StreamStart),
            stream_viewer_join: b(SoundKey::StreamViewerJoin),
            stream_viewer_leave: b(SoundKey::StreamViewerLeave),
            undeafen: b(SoundKey::Undeafen),
            unmute: b(SoundKey::Unmute),
            user_join_voice: b(SoundKey::UserJoinVoice),
            user_leave_voice: b(SoundKey::UserLeaveVoice),
            user_moved: b(SoundKey::UserMoved),
        }
    }
}

impl Sounds {
    fn slot(&mut self, k: SoundKey) -> &mut bool {
        match k {
            SoundKey::Deafen => &mut self.deafen,
            SoundKey::Message => &mut self.message,
            SoundKey::Mute => &mut self.mute,
            SoundKey::RingtoneIncoming => &mut self.ringtone_incoming,
            SoundKey::RingtoneOutgoing => &mut self.ringtone_outgoing,
            SoundKey::StreamEnd => &mut self.stream_end,
            SoundKey::StreamStart => &mut self.stream_start,
            SoundKey::StreamViewerJoin => &mut self.stream_viewer_join,
            SoundKey::StreamViewerLeave => &mut self.stream_viewer_leave,
            SoundKey::Undeafen => &mut self.undeafen,
            SoundKey::Unmute => &mut self.unmute,
            SoundKey::UserJoinVoice => &mut self.user_join_voice,
            SoundKey::UserLeaveVoice => &mut self.user_leave_voice,
            SoundKey::UserMoved => &mut self.user_moved,
        }
    }

    /// `enabled(t)`.
    pub fn enabled(&self, k: SoundKey) -> bool {
        match k {
            SoundKey::Deafen => self.deafen,
            SoundKey::Message => self.message,
            SoundKey::Mute => self.mute,
            SoundKey::RingtoneIncoming => self.ringtone_incoming,
            SoundKey::RingtoneOutgoing => self.ringtone_outgoing,
            SoundKey::StreamEnd => self.stream_end,
            SoundKey::StreamStart => self.stream_start,
            SoundKey::StreamViewerJoin => self.stream_viewer_join,
            SoundKey::StreamViewerLeave => self.stream_viewer_leave,
            SoundKey::Undeafen => self.undeafen,
            SoundKey::Unmute => self.unmute,
            SoundKey::UserJoinVoice => self.user_join_voice,
            SoundKey::UserLeaveVoice => self.user_leave_voice,
            SoundKey::UserMoved => self.user_moved,
        }
    }

    /// Sets one sound on or off.
    pub fn set(&mut self, k: SoundKey, on: bool) {
        *self.slot(k) = on;
    }

    /// `toggle(t)`: returns the new value.
    pub fn toggle(&mut self, k: SoundKey) -> bool {
        let s = self.slot(k);
        *s = !*s;
        *s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::store::to_value;
    use serde_json::json;

    #[test]
    fn all_on_by_default_and_keys_match_web() {
        let v = to_value(&Sounds::default_value());
        let map = v.as_object().unwrap();
        assert_eq!(map.len(), 14);
        for k in SoundKey::ALL {
            assert_eq!(map[k.as_str()], json!(true));
            assert_eq!(SoundKey::parse(k.as_str()), Some(k));
        }
    }

    #[test]
    fn clean_and_toggle() {
        let mut s = Sounds::clean(&json!({"mute": false, "message": "no", "userMoved": false}));
        assert!(!s.enabled(SoundKey::Mute));
        assert!(s.enabled(SoundKey::Message));
        assert!(!s.enabled(SoundKey::UserMoved));
        assert!(s.toggle(SoundKey::Mute));
        assert!(!s.toggle(SoundKey::Deafen));
        assert_eq!(to_value(&s)["deafen"], json!(false));
    }
}

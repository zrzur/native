//! The call as an app sees it, without a UI (lane core, step 10 of
//! `native-test/inv/core-plan.md`): where the call stands, who is in it,
//! mute and deafen with the report to the server, ringing (incoming and
//! outgoing) and the voice settings saved on the device. The desktop's
//! `voice.rs` keeps only what draws (videos as images, focus, sounds,
//! notices on screen) and drives this with the `AppCore`'s `Api`; a phone
//! app drives it the same way.
//!
//! `zrzur-voice` depends on `zrzur-core`, so the session sits here and takes
//! the core's [`zrzur_core::Api`] instead of living inside `AppCore`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use zrzur_core::Api;
use zrzur_core::models as v0;
use zrzur_core::types::EventV1;

use crate::{Bitrate, Call, CallEvent, Joining, Settings, Signal, Voice};

/// Where the call stands
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Connecting,
    Connected,
    Reconnecting,
}

/// Someone else in the call (from the voice server)
#[derive(Clone, Debug, PartialEq)]
pub struct InCall {
    pub id: String,
    pub muted: bool,
}

/// A short line under the call (the web's `voice.notice()`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Reconnected,
    InputFallback,
    InputRestored,
    OutputFallback,
    OutputRestored,
}

/// A direct message or group call ringing this account (rtc/ringing.ts)
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub channel: String,
    pub initiator: String,
    pub at: Instant,
}

/// The caller's side: who is rung, and how it ended for each
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outgoing {
    pub channel: String,
    pub ringing: Vec<String>,
    pub declined: Vec<String>,
    pub missed: Vec<String>,
    pub at: Option<Instant>,
}

/// The server rings for 45 s; a little longer here so its answer wins
pub const RING_TIMEOUT: Duration = Duration::from_millis(47_000);

/// A sound the app plays for a call event (`playSound`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallSound {
    /// You got in, or someone joined
    Join,
    /// Someone left
    Leave,
}

/// What a call event asks of the app beyond the session's own state
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    pub sound: Option<CallSound>,
    pub notice: Option<Notice>,
    /// The call ended (the reason); the app ends its media and calls
    /// [`VoiceSession::detach_call`] and [`VoiceSession::reset_call`]
    pub ended: Option<String>,
}

/// How a join finished
pub enum Joined {
    /// In the call now
    Joined,
    /// A leave or another join came first: the call was left again
    Stale,
    /// It failed (the error is in [`VoiceSession::error`])
    Failed,
}

/// The voice settings file (`voice.json` in the app's data folder)
pub fn load_settings(path: Option<&PathBuf>) -> Settings {
    path.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_settings(path: Option<&PathBuf>, s: &Settings) {
    let Some(path) = path else { return };
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path, text);
    }
}

pub struct VoiceSession {
    /// The audio engine (devices, the call's room); the app's media glue
    /// (videos, share, camera) reads the call through it
    pub voice: Voice,
    settings_path: Option<PathBuf>,
    pub phase: Phase,
    /// The call's channel (joining or joined)
    pub channel: Option<String>,
    /// Your user id in the call
    pub me: Option<String>,
    /// The others in the call, in the order they came
    pub people: Vec<InCall>,
    /// Ids speaking now (yours too)
    pub speaking: BTreeSet<String>,
    pub signal: Option<Signal>,
    /// The voice server lets you speak / hear here
    pub can_speak: bool,
    pub can_hear: bool,
    /// `audio::MIC_DOWN` / `SPEAKERS_DOWN`
    pub device_trouble: u8,
    /// The last join that failed
    pub error: Option<String>,
    /// (security M1) the call's end-to-end encryption
    pub encryption: crate::CallEncryption,
    /// `voiceOnly`: Zrzur sends this listener the voice only (a commentary
    /// room with too many watching)
    pub voice_only: bool,
    /// `shareCap`: a commentator's highest screen share (720 / 1080)
    pub share_cap: Option<u32>,
    /// Calls ringing this account, the newest last
    pub rings: Vec<Ring>,
    pub outgoing: Option<Outgoing>,
    /// Joins started: a join that finishes after a newer one (or a leave)
    /// is dropped
    attempt: u64,
}

impl VoiceSession {
    /// With the settings saved at `settings_path` (none: defaults, unsaved)
    pub fn new(settings_path: Option<PathBuf>) -> Self {
        Self {
            voice: Voice::new(load_settings(settings_path.as_ref())),
            settings_path,
            phase: Phase::Idle,
            channel: None,
            me: None,
            people: Vec::new(),
            speaking: BTreeSet::new(),
            signal: None,
            can_speak: true,
            can_hear: true,
            device_trouble: 0,
            encryption: crate::CallEncryption::Off,
            voice_only: false,
            share_cap: None,
            error: None,
            rings: Vec::new(),
            outgoing: None,
            attempt: 0,
        }
    }

    pub fn settings(&self) -> &Settings {
        self.voice.settings()
    }

    /// Change the sound settings (saved on this device)
    pub fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut s = self.voice.settings().clone();
        change(&mut s);
        save_settings(self.settings_path.as_ref(), &s);
        self.voice.set_settings(s);
    }

    pub fn in_call(&self, channel: &str) -> bool {
        self.channel.as_deref() == Some(channel)
    }

    /// Back to no call (the call itself is taken out with `detach_call`)
    pub fn reset_call(&mut self) {
        self.phase = Phase::Idle;
        self.channel = None;
        self.people.clear();
        self.speaking.clear();
        self.signal = None;
        self.can_speak = true;
        self.can_hear = true;
        self.device_trouble = 0;
        self.encryption = crate::CallEncryption::Off;
        self.voice_only = false;
        self.share_cap = None;
    }

    /// Take the call out to leave it (`Call::leave` on the runtime); a join
    /// still on its way is dropped when it finishes
    pub fn detach_call(&mut self) -> Option<Call> {
        self.attempt += 1;
        self.voice.detach()
    }

    /// Start joining `channel` (the call you were in was detached first):
    /// run the returned [`Joining::connect`] on the runtime, then hand its
    /// result to [`Self::finish_join`] with the attempt number.
    pub fn begin_join(&mut self, channel: &str, me: &str, node: Option<String>, bitrate: Bitrate) -> (u64, Joining) {
        self.voice.stop_mic_test();
        self.phase = Phase::Connecting;
        // `keptVoiceOnly`: a join to the same room (a node move) keeps them
        if self.channel.as_deref() != Some(channel) {
            self.voice_only = false;
            self.share_cap = None;
        }
        self.channel = Some(channel.to_owned());
        self.me = Some(me.to_owned());
        self.error = None;
        (self.attempt, self.voice.joining(channel, node, bitrate))
    }

    /// A join finished: attach the call (a call still attached is left), or
    /// leave it when a newer join or a leave came first
    pub fn finish_join(&mut self, attempt: u64, result: anyhow::Result<Call>) -> Joined {
        match result {
            Ok(call) if self.attempt == attempt => {
                if let Some(old) = self.voice.attach(call) {
                    zrzur_core::runtime().spawn(old.leave());
                }
                self.phase = Phase::Connected;
                if let Some(channel) = self.channel.clone() {
                    self.rings.retain(|r| r.channel != channel);
                }
                Joined::Joined
            }
            Ok(call) => {
                zrzur_core::runtime().spawn(call.leave());
                Joined::Stale
            }
            Err(e) if self.attempt == attempt => {
                log::warn!("voice join: {e:#}");
                self.reset_call();
                self.error = Some(e.to_string());
                Joined::Failed
            }
            Err(_) => Joined::Stale,
        }
    }

    /// The join still running is the newest
    pub fn is_current(&self, attempt: u64) -> bool {
        self.attempt == attempt
    }

    /// One event of the call
    pub fn apply(&mut self, event: &CallEvent) -> Applied {
        let me = self.me.clone().unwrap_or_default();
        let mut out = Applied::default();
        match event {
            CallEvent::Connected(people) => {
                self.phase = Phase::Connected;
                out.sound = Some(CallSound::Join);
                self.people =
                    people.iter().filter(|p| p.id != me).map(|p| InCall { id: p.id.clone(), muted: p.muted }).collect();
            }
            CallEvent::Joined(p) => {
                self.people.retain(|x| x.id != p.id);
                if p.id != me {
                    out.sound = Some(CallSound::Join);
                    self.people.push(InCall { id: p.id.clone(), muted: p.muted });
                }
            }
            CallEvent::Left(id) => {
                if *id != me && self.people.iter().any(|x| x.id == *id) {
                    out.sound = Some(CallSound::Leave);
                }
                self.people.retain(|x| x.id != *id);
                self.speaking.remove(id);
            }
            CallEvent::Muted { id, muted } => {
                if let Some(p) = self.people.iter_mut().find(|p| p.id == *id) {
                    p.muted = *muted;
                }
            }
            CallEvent::Speaking(ids) => self.speaking = ids.iter().cloned().collect(),
            CallEvent::Signal(s) => self.signal = Some(*s),
            CallEvent::Reconnecting => self.phase = Phase::Reconnecting,
            CallEvent::Reconnected => {
                self.phase = Phase::Connected;
                out.notice = Some(Notice::Reconnected);
            }
            CallEvent::Rights { speak, hear } => {
                self.can_speak = *speak;
                self.can_hear = *hear;
                self.voice.set_rights(*speak);
            }
            CallEvent::Devices(bits) => {
                let (was, bits) = (self.device_trouble, *bits);
                self.device_trouble = bits;
                let (mic, spk) = (crate::audio::MIC_DOWN, crate::audio::SPEAKERS_DOWN);
                let changed = |bit: u8| (was & bit != 0) != (bits & bit != 0);
                if changed(mic) {
                    out.notice = Some(if bits & mic != 0 { Notice::InputFallback } else { Notice::InputRestored });
                } else if changed(spk) {
                    out.notice = Some(if bits & spk != 0 { Notice::OutputFallback } else { Notice::OutputRestored });
                }
            }
            CallEvent::Ended(reason) => {
                log::info!("voice call ended: {reason}");
                out.ended = Some(reason.clone());
            }
            CallEvent::Encryption(e) => self.encryption = *e,
            // each answer says it again; one silent about it keeps the room's
            CallEvent::Answer { video, screen_cap } => {
                if let Some(v) = video {
                    self.voice_only = !v;
                }
                if screen_cap.is_some() {
                    self.share_cap = *screen_cap;
                }
            }
            CallEvent::Media { .. } | CallEvent::Quality { .. } => {}
        }
        out
    }

    /// Mute or unmute (unmuting also undeafens); true when muted now
    pub fn toggle_mute(&mut self) -> bool {
        let m = !(self.voice.muted() || self.voice.deafened());
        self.voice.set_muted(m);
        self.voice.muted()
    }

    /// Deafen or undeafen; true when deafened now
    pub fn toggle_deafen(&mut self) -> bool {
        let d = !self.voice.deafened();
        self.voice.set_deafened(d);
        self.voice.deafened()
    }

    /// Tell the server your mute and deafen (other people's lists show it);
    /// run the future on the runtime. Right after joining the server may not
    /// have the call yet: tried four times.
    pub fn state_report(&self, api: Api) -> Option<impl std::future::Future<Output = ()> + Send + 'static + use<>> {
        let channel = self.channel.clone()?;
        let data = v0::DataUpdateOwnVoiceState {
            muted: Some(self.voice.muted() || self.voice.deafened()),
            deafened: Some(self.voice.deafened()),
        };
        Some(async move {
            for wait in [0u64, 1, 2, 4] {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                match api.update_voice_state(&channel, &data).await {
                    Ok(()) => return,
                    Err(e) => log::debug!("voice state: {e}"),
                }
            }
        })
    }

    // ------------------------------------------------------------ ringing

    /// Ringing events from the socket (rtc/ringing.ts `applyRingEvent`);
    /// true when the rings changed
    pub fn on_gateway(&mut self, event: &EventV1, me: Option<&str>) -> bool {
        match event {
            EventV1::VoiceCallUpdate { initiator_id, channel_id, ended, .. } => {
                let c = channel_id.as_str();
                if *ended {
                    self.rings.retain(|r| r.channel != c);
                    if self.outgoing.as_ref().is_some_and(|o| o.channel == c) {
                        self.outgoing = None;
                    }
                    return true;
                }
                // the start only reaches the people it rings; never ring oneself
                if me.is_none() || me == Some(initiator_id.as_str()) {
                    return true;
                }
                // ringing for a call this device is already in is not shown
                if self.channel.as_deref() == Some(c) && self.phase != Phase::Idle {
                    return true;
                }
                self.rings.retain(|r| r.channel != c);
                self.rings.push(Ring { channel: c.to_owned(), initiator: initiator_id.clone(), at: Instant::now() });
                true
            }
            EventV1::VoiceRingEnd { channel_id, user, reason } => {
                let c = channel_id.as_str();
                let reason = format!("{reason:?}");
                if me == Some(user.as_str()) {
                    self.rings.retain(|r| r.channel != c);
                }
                if let Some(out) = self.outgoing.as_mut()
                    && out.channel == c
                    && out.ringing.contains(user)
                {
                    out.ringing.retain(|u| u != user);
                    match reason.as_str() {
                        "Declined" => out.declined.push(user.clone()),
                        "Missed" => out.missed.push(user.clone()),
                        _ => {}
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Rings older than the timeout go (a lost end event); true when any went
    pub fn expire_rings(&mut self) -> bool {
        let before = self.rings.len();
        self.rings.retain(|r| r.at.elapsed() < RING_TIMEOUT);
        self.rings.len() != before
    }

    /// Answering a ring: it stops here (join the call next)
    pub fn accept_ring(&mut self, channel: &str) {
        self.rings.retain(|r| r.channel != channel);
    }

    /// Decline a ringing call: it stops ringing here at once; run the
    /// returned future to tell the server (`PUT /channels/:id/end_ring/:me`)
    pub fn decline_ring(
        &mut self,
        channel: &str,
        api: Option<Api>,
        me: Option<String>,
    ) -> Option<impl std::future::Future<Output = ()> + Send + 'static + use<>> {
        self.rings.retain(|r| r.channel != channel);
        let (api, me) = (api?, me?);
        let channel = channel.to_owned();
        Some(async move {
            if let Err(e) = api.end_ring(&channel, &me).await {
                log::warn!("[calls] decline did not reach the server: {e}");
            }
        })
    }

    /// You start a call in a direct message or group: the others are rung
    /// (join the call next; the server rings them)
    pub fn ring_out(&mut self, channel: &str, others: Vec<String>) {
        self.outgoing =
            Some(Outgoing { channel: channel.to_owned(), ringing: others, at: Some(Instant::now()), ..Default::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> VoiceSession {
        VoiceSession::new(None)
    }

    #[test]
    fn people_join_and_leave() {
        let mut s = session();
        s.me = Some("me".into());
        let a = s.apply(&CallEvent::Connected(vec![
            crate::call::Person { id: "me".into(), muted: false },
            crate::call::Person { id: "b".into(), muted: true },
        ]));
        assert_eq!(a.sound, Some(CallSound::Join));
        assert_eq!(s.phase, Phase::Connected);
        assert_eq!(s.people, vec![InCall { id: "b".into(), muted: true }]);
        s.apply(&CallEvent::Muted { id: "b".into(), muted: false });
        assert!(!s.people[0].muted);
        assert_eq!(s.apply(&CallEvent::Left("b".into())).sound, Some(CallSound::Leave));
        assert!(s.people.is_empty());
        assert_eq!(s.apply(&CallEvent::Left("b".into())).sound, None);
        assert_eq!(s.apply(&CallEvent::Devices(crate::audio::MIC_DOWN)).notice, Some(Notice::InputFallback));
        assert_eq!(s.apply(&CallEvent::Ended("x".into())).ended.as_deref(), Some("x"));
    }

    #[test]
    fn a_stale_join_is_dropped() {
        let mut s = session();
        let (attempt, _) = s.begin_join("c", "me", None, Bitrate::default());
        assert_eq!(s.phase, Phase::Connecting);
        s.detach_call();
        assert!(!s.is_current(attempt));
        assert!(matches!(s.finish_join(attempt, Err(anyhow::anyhow!("late"))), Joined::Stale));
        let (attempt, _) = s.begin_join("c", "me", None, Bitrate::default());
        assert!(matches!(s.finish_join(attempt, Err(anyhow::anyhow!("no"))), Joined::Failed));
        assert_eq!(s.phase, Phase::Idle);
        assert_eq!(s.error.as_deref(), Some("no"));
    }

    /// `keptVoiceOnly`: a join to the same room keeps "voice only" and the
    /// share cap unless the answer says otherwise; another room or a leave
    /// forgets them
    #[test]
    fn voice_only_follows_the_answer() {
        let mut s = session();
        s.begin_join("c", "me", None, Bitrate::default());
        s.apply(&CallEvent::Answer { video: Some(false), screen_cap: Some(720) });
        assert!(s.voice_only);
        assert_eq!(s.share_cap, Some(720));
        s.begin_join("c", "me", None, Bitrate::default());
        s.apply(&CallEvent::Answer { video: None, screen_cap: None });
        assert!(s.voice_only);
        s.apply(&CallEvent::Answer { video: Some(true), screen_cap: None });
        assert!(!s.voice_only);
        s.apply(&CallEvent::Answer { video: Some(false), screen_cap: None });
        s.begin_join("other", "me", None, Bitrate::default());
        assert!(!s.voice_only);
        assert_eq!(s.share_cap, None);
        s.apply(&CallEvent::Answer { video: Some(false), screen_cap: None });
        s.reset_call();
        assert!(!s.voice_only);
    }

    #[test]
    fn mute_and_deafen() {
        let mut s = session();
        assert!(s.toggle_mute());
        assert!(!s.toggle_mute());
        assert!(s.toggle_deafen());
        // unmuting while deafened undeafens too
        assert!(!s.toggle_mute());
        assert!(!s.voice.deafened());
    }

    #[test]
    fn settings_are_saved() {
        let path = std::env::temp_dir().join(format!("zrzur-voice-session-{}.json", std::process::id()));
        let mut s = VoiceSession::new(Some(path.clone()));
        s.update_settings(|st| st.input = "Mic X".into());
        assert_eq!(VoiceSession::new(Some(path.clone())).settings().input, "Mic X");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rings_expire_and_decline() {
        let mut s = session();
        s.rings.push(Ring { channel: "c".into(), initiator: "x".into(), at: Instant::now() - RING_TIMEOUT });
        s.rings.push(Ring { channel: "d".into(), initiator: "x".into(), at: Instant::now() });
        assert!(s.expire_rings());
        assert_eq!(s.rings.len(), 1);
        assert!(s.decline_ring("d", None, None).is_none());
        assert!(s.rings.is_empty());
        s.ring_out("e", vec!["b".into()]);
        assert_eq!(s.outgoing.as_ref().unwrap().ringing, vec!["b".to_owned()]);
    }
}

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
    /// (fixU) the call ended without you leaving it (reconnecting gave up,
    /// the room closed, a failed join): the channel stays, with Rejoin when
    /// [`VoiceSession::can_rejoin`] (the web's `DISCONNECTED`)
    Disconnected,
}

/// (fixU) A call whose connection dropped, trying to get back in
#[derive(Clone, Debug, PartialEq)]
pub struct Dropped {
    /// When it dropped (it tries for `rejoin::REJOIN_GIVE_UP`)
    pub since: Instant,
    /// Failed attempts so far
    pub retry: u32,
    /// The LiveKit session this device had (`previous_session`)
    pub session: String,
}

/// (fixU) What the app does when the call's room ended
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndAction {
    /// A moderator removed you (a move may follow): end the call
    Removed,
    /// The connection was lost: join the same room again with the session
    Rejoin(String),
    /// The call is over without a rejoin on its own (Rejoin may be offered)
    Disconnected,
}

/// (fixU) What comes after a rejoin attempt failed
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RejoinNext {
    /// Wait this long, then try again with the session
    Retry(Duration, String),
    /// Stop trying: the call shows Disconnected (and Rejoin if allowed)
    GiveUp,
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
    /// (fixU) A rejoin after a drop failed: hand the error's type to
    /// [`VoiceSession::rejoin_failed`]
    Dropped(String),
}

/// The voice settings file (`voice.json` in the app's data folder)
pub fn load_settings(path: Option<&PathBuf>) -> Settings {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(path: Option<&PathBuf>, s: &Settings) {
    let Some(path) = path else { return };
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path, text);
    }
}

/// Beside the voice settings: how loud you hear whom (`voice-people.json`)
fn people_path(settings: Option<&PathBuf>) -> Option<PathBuf> {
    settings.map(|p| p.with_file_name("voice-people.json"))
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
    /// (fixU) the connection dropped and the call is getting back in
    pub dropped: Option<Dropped>,
    /// (fixU) Rejoin makes sense after the call ended: not when this seat
    /// was taken by another device, or the server refused the rejoin
    pub can_rejoin: bool,
    /// (fixU) reconnecting gave up while offline: the network coming back
    /// still takes the call back in with this session
    pub lost_session: Option<String>,
    /// (fixU) LiveKit removed you from this room just now: a move event for
    /// it may still come (`#recentRemoval`)
    recent_removal: Option<(String, Instant)>,
}

impl VoiceSession {
    /// With the settings saved at `settings_path` (none: defaults, unsaved)
    pub fn new(settings_path: Option<PathBuf>) -> Self {
        let mut voice = Voice::new(load_settings(settings_path.as_ref()));
        let people =
            people_path(settings_path.as_ref()).and_then(|p| std::fs::read_to_string(p).ok());
        let people: std::collections::BTreeMap<String, f32> = people
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        for (user, volume) in people {
            voice.set_volume(&user, volume);
        }
        Self {
            voice,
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
            dropped: None,
            can_rejoin: true,
            lost_session: None,
            recent_removal: None,
        }
    }

    pub fn settings(&self) -> &Settings {
        self.voice.settings()
    }

    /// Change the sound settings (saved on this device)
    /// Keep the volumes chosen for people for the next start of the app
    pub fn save_people_volumes(&self) {
        if let Some(path) = people_path(self.settings_path.as_ref())
            && let Ok(text) = serde_json::to_string(&self.voice.people_volumes())
        {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut s = self.voice.settings().clone();
        change(&mut s);
        save_settings(self.settings_path.as_ref(), &s);
        self.voice.set_settings(s);
    }

    pub fn in_call(&self, channel: &str) -> bool {
        self.channel.as_deref() == Some(channel)
    }

    /// (fixU) Joining, in or getting back into a call (not idle, not
    /// disconnected)
    pub fn active(&self) -> bool {
        matches!(
            self.phase,
            Phase::Connecting | Phase::Connected | Phase::Reconnecting
        )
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
        self.dropped = None;
        self.can_rejoin = true;
        self.lost_session = None;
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
    pub fn begin_join(
        &mut self,
        channel: &str,
        me: &str,
        node: Option<String>,
        bitrate: Bitrate,
    ) -> (u64, Joining) {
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
                self.dropped = None;
                self.lost_session = None;
                self.can_rejoin = true;
                if let Some(channel) = self.channel.clone() {
                    self.rings.retain(|r| r.channel != channel);
                }
                Joined::Joined
            }
            Ok(call) => {
                zrzur_core::runtime().spawn(call.leave());
                Joined::Stale
            }
            // (fixU) a rejoin after a drop: the app asks `rejoin_failed`
            Err(e) if self.attempt == attempt && self.dropped.is_some() => {
                log::warn!("voice rejoin: {e:#}");
                Joined::Dropped(crate::rejoin::error_kind(&e.to_string()))
            }
            Err(e) if self.attempt == attempt => {
                log::warn!("voice join: {e:#}");
                // (fixU) as the web: the channel stays, Disconnected with
                // the error (translated by the app) and Rejoin
                let channel = self.channel.take();
                self.reset_call();
                self.channel = channel;
                self.phase = Phase::Disconnected;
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
                self.people = people
                    .iter()
                    .filter(|p| p.id != me)
                    .map(|p| InCall {
                        id: p.id.clone(),
                        muted: p.muted,
                    })
                    .collect();
            }
            CallEvent::Joined(p) => {
                self.people.retain(|x| x.id != p.id);
                if p.id != me {
                    out.sound = Some(CallSound::Join);
                    self.people.push(InCall {
                        id: p.id.clone(),
                        muted: p.muted,
                    });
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
                    out.notice = Some(if bits & mic != 0 {
                        Notice::InputFallback
                    } else {
                        Notice::InputRestored
                    });
                } else if changed(spk) {
                    out.notice = Some(if bits & spk != 0 {
                        Notice::OutputFallback
                    } else {
                        Notice::OutputRestored
                    });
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
    pub fn state_report(
        &self,
        api: Api,
    ) -> Option<impl std::future::Future<Output = ()> + Send + 'static + use<>> {
        let channel = self.channel.clone()?;
        let data = v0::DataUpdateOwnVoiceState {
            muted: Some(self.voice.muted() || self.voice.deafened()),
            deafened: Some(self.voice.deafened()),
            watching: None,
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

    /// Tell the server whose shared screens are open here (the whole list),
    /// so the person sharing sees who is watching; run it on the runtime.
    pub fn watching_report(
        &self,
        api: Api,
        watching: Vec<String>,
    ) -> Option<impl std::future::Future<Output = ()> + Send + 'static + use<>> {
        let channel = self.channel.clone()?;
        let data = v0::DataUpdateOwnVoiceState {
            muted: None,
            deafened: None,
            watching: Some(watching),
        };
        Some(async move {
            if let Err(e) = api.update_voice_state(&channel, &data).await {
                log::debug!("watching: {e}");
            }
        })
    }

    // ------------------------------------------- dropped calls and moves

    /// (fixU) The call's room ended with LiveKit's `reason` (`CallEvent::Ended`);
    /// `session` is this device's LiveKit session in it. The app ends the
    /// call's media, then follows the answer.
    pub fn on_ended(&mut self, reason: &str, session: Option<String>, now: Instant) -> EndAction {
        if reason == "ParticipantRemoved" {
            if let Some(c) = self.channel.clone() {
                self.recent_removal = Some((c, now));
            }
            return EndAction::Removed;
        }
        if crate::rejoin::lost_connection(reason)
            && let Some(session) = session
        {
            let since = self.dropped.as_ref().map_or(now, |d| d.since);
            self.dropped = Some(Dropped {
                since,
                retry: 0,
                session: session.clone(),
            });
            self.phase = Phase::Reconnecting;
            return EndAction::Rejoin(session);
        }
        // the same account joined from another device: that one has the
        // seat now, a Rejoin here would only push it out
        self.dropped = None;
        self.can_rejoin = reason != "DuplicateIdentity";
        self.phase = Phase::Disconnected;
        EndAction::Disconnected
    }

    /// (fixU) A rejoin attempt failed with an error of type `kind`: wait and
    /// try again while the network may still come back (ten minutes); a
    /// refusal from the server is final
    pub fn rejoin_failed(&mut self, kind: &str, now: Instant) -> RejoinNext {
        let refused = crate::rejoin::refused(kind);
        match self.dropped.as_mut() {
            Some(d) if !refused && crate::rejoin::keeps_trying(d.since, now) => {
                let wait = crate::rejoin::rejoin_delay(d.retry);
                d.retry += 1;
                self.phase = Phase::Reconnecting;
                RejoinNext::Retry(wait, d.session.clone())
            }
            _ => {
                let session = self.dropped.take().map(|d| d.session);
                self.can_rejoin = !refused;
                self.lost_session = if refused { None } else { session };
                self.phase = Phase::Disconnected;
                self.error = Some(if refused {
                    kind.to_owned()
                } else {
                    "VoiceConnectionFailed".to_owned()
                });
                RejoinNext::GiveUp
            }
        }
    }

    /// (fixU) The network is back: a call that gave up while offline goes
    /// back into its room with its session (`networkBack`): it counts as
    /// dropped again from `now`
    pub fn take_lost_session(&mut self, now: Instant) -> Option<String> {
        if self.phase != Phase::Disconnected || !self.can_rejoin || self.channel.is_none() {
            return None;
        }
        let session = self.lost_session.take()?;
        self.dropped = Some(Dropped {
            since: now,
            retry: 0,
            session: session.clone(),
        });
        self.phase = Phase::Reconnecting;
        self.error = None;
        Some(session)
    }

    /// (fixU) Whether a move out of `from` is for this device: the call is
    /// there, or LiveKit removed you from it a moment ago (`acceptsMoveFrom`)
    pub fn accepts_move_from(&self, from: &str, now: Instant) -> bool {
        (self.channel.as_deref() == Some(from) && self.phase != Phase::Idle)
            || self.recent_removal.as_ref().is_some_and(|(c, at)| {
                c == from && now.saturating_duration_since(*at) < crate::rejoin::MOVE_AFTER_REMOVAL
            })
    }

    /// (fixU) A move was followed: the removal it answered is used up
    pub fn moved(&mut self) {
        self.recent_removal = None;
    }

    // ------------------------------------------------------------ ringing

    /// Ringing events from the socket (rtc/ringing.ts `applyRingEvent`);
    /// true when the rings changed
    pub fn on_gateway(&mut self, event: &EventV1, me: Option<&str>) -> bool {
        match event {
            EventV1::VoiceCallUpdate {
                initiator_id,
                channel_id,
                ended,
                ..
            } => {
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
                if self.channel.as_deref() == Some(c) && self.active() {
                    return true;
                }
                self.rings.retain(|r| r.channel != c);
                self.rings.push(Ring {
                    channel: c.to_owned(),
                    initiator: initiator_id.clone(),
                    at: Instant::now(),
                });
                true
            }
            EventV1::VoiceRingEnd {
                channel_id,
                user,
                reason,
            } => {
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
        self.outgoing = Some(Outgoing {
            channel: channel.to_owned(),
            ringing: others,
            at: Some(Instant::now()),
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> VoiceSession {
        VoiceSession::new(None)
    }

    #[test]
    fn a_silenced_person_stays_silenced() {
        let folder = std::env::temp_dir().join(format!("zrzur-volumes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let settings = Some(folder.join("voice.json"));
        let mut s = VoiceSession::new(settings.clone());
        s.voice.set_volume("loud", 0.);
        s.voice.set_volume("quiet", 2.);
        s.voice.set_volume("same", 1.);
        s.voice.set_volume("streamer#screen", 0.);
        // gone and back in the same call
        assert_eq!(s.voice.shared().chosen_gain("loud"), Some(0.));
        s.save_people_volumes();
        // the next start of the app
        let s = VoiceSession::new(settings);
        assert_eq!(
            (
                s.voice.volume("loud"),
                s.voice.volume("quiet"),
                s.voice.volume("same")
            ),
            (0., 2., 1.)
        );
        assert_eq!(s.voice.shared().chosen_gain("loud"), Some(0.));
        // whether you watch a stream is asked anew
        assert_eq!(s.voice.volume("streamer#screen"), 1.);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn people_join_and_leave() {
        let mut s = session();
        s.me = Some("me".into());
        let a = s.apply(&CallEvent::Connected(vec![
            crate::call::Person {
                id: "me".into(),
                muted: false,
            },
            crate::call::Person {
                id: "b".into(),
                muted: true,
            },
        ]));
        assert_eq!(a.sound, Some(CallSound::Join));
        assert_eq!(s.phase, Phase::Connected);
        assert_eq!(
            s.people,
            vec![InCall {
                id: "b".into(),
                muted: true
            }]
        );
        s.apply(&CallEvent::Muted {
            id: "b".into(),
            muted: false,
        });
        assert!(!s.people[0].muted);
        assert_eq!(
            s.apply(&CallEvent::Left("b".into())).sound,
            Some(CallSound::Leave)
        );
        assert!(s.people.is_empty());
        assert_eq!(s.apply(&CallEvent::Left("b".into())).sound, None);
        assert_eq!(
            s.apply(&CallEvent::Devices(crate::audio::MIC_DOWN)).notice,
            Some(Notice::InputFallback)
        );
        assert_eq!(
            s.apply(&CallEvent::Ended("x".into())).ended.as_deref(),
            Some("x")
        );
    }

    #[test]
    fn a_stale_join_is_dropped() {
        let mut s = session();
        let (attempt, _) = s.begin_join("c", "me", None, Bitrate::default());
        assert_eq!(s.phase, Phase::Connecting);
        s.detach_call();
        assert!(!s.is_current(attempt));
        assert!(matches!(
            s.finish_join(attempt, Err(anyhow::anyhow!("late"))),
            Joined::Stale
        ));
        let (attempt, _) = s.begin_join("c", "me", None, Bitrate::default());
        assert!(matches!(
            s.finish_join(attempt, Err(anyhow::anyhow!("no"))),
            Joined::Failed
        ));
        // (fixU) the channel stays, Disconnected with the error and Rejoin
        assert_eq!(s.phase, Phase::Disconnected);
        assert_eq!(s.channel.as_deref(), Some("c"));
        assert!(s.can_rejoin);
        assert_eq!(s.error.as_deref(), Some("no"));
    }

    /// `keptVoiceOnly`: a join to the same room keeps "voice only" and the
    /// share cap unless the answer says otherwise; another room or a leave
    /// forgets them
    #[test]
    fn voice_only_follows_the_answer() {
        let mut s = session();
        s.begin_join("c", "me", None, Bitrate::default());
        s.apply(&CallEvent::Answer {
            video: Some(false),
            screen_cap: Some(720),
        });
        assert!(s.voice_only);
        assert_eq!(s.share_cap, Some(720));
        s.begin_join("c", "me", None, Bitrate::default());
        s.apply(&CallEvent::Answer {
            video: None,
            screen_cap: None,
        });
        assert!(s.voice_only);
        s.apply(&CallEvent::Answer {
            video: Some(true),
            screen_cap: None,
        });
        assert!(!s.voice_only);
        s.apply(&CallEvent::Answer {
            video: Some(false),
            screen_cap: None,
        });
        s.begin_join("other", "me", None, Bitrate::default());
        assert!(!s.voice_only);
        assert_eq!(s.share_cap, None);
        s.apply(&CallEvent::Answer {
            video: Some(false),
            screen_cap: None,
        });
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
        let path =
            std::env::temp_dir().join(format!("zrzur-voice-session-{}.json", std::process::id()));
        let mut s = VoiceSession::new(Some(path.clone()));
        s.update_settings(|st| st.input = "Mic X".into());
        assert_eq!(
            VoiceSession::new(Some(path.clone())).settings().input,
            "Mic X"
        );
        let _ = std::fs::remove_file(path);
    }

    /// (fixU) a lost connection rejoins with the session and backs off; a
    /// refusal or ten minutes stop it; the network coming back retries
    #[test]
    fn a_dropped_call_rejoins_with_backoff() {
        let mut s = session();
        let t0 = Instant::now();
        let (a, _) = s.begin_join("c", "me", None, Bitrate::default());
        s.phase = Phase::Connected;
        assert_eq!(
            s.on_ended("SignalClose", Some("PA_1".into()), t0),
            EndAction::Rejoin("PA_1".into())
        );
        assert_eq!(s.phase, Phase::Reconnecting);
        assert_eq!(s.channel.as_deref(), Some("c"));
        // a failed rejoin is handed back, not a reset
        assert!(
            matches!(s.finish_join(a, Err(anyhow::anyhow!("network: offline"))), Joined::Dropped(k) if k == "Network")
        );
        assert_eq!(
            s.rejoin_failed("Network", t0),
            RejoinNext::Retry(Duration::from_secs(1), "PA_1".into())
        );
        assert_eq!(
            s.rejoin_failed("Network", t0),
            RejoinNext::Retry(Duration::from_secs(2), "PA_1".into())
        );
        assert_eq!(
            s.rejoin_failed("RateLimited", t0),
            RejoinNext::Retry(Duration::from_secs(4), "PA_1".into())
        );
        // past ten minutes: Disconnected, Rejoin offered, and the session
        // kept for when the network is back
        let late = t0 + crate::rejoin::REJOIN_GIVE_UP;
        assert_eq!(s.rejoin_failed("Network", late), RejoinNext::GiveUp);
        assert_eq!(s.phase, Phase::Disconnected);
        assert!(s.can_rejoin);
        assert_eq!(s.take_lost_session(late).as_deref(), Some("PA_1"));
        assert_eq!(s.phase, Phase::Reconnecting);
        assert_eq!(s.dropped.as_ref().map(|d| d.since), Some(late));
        assert_eq!(s.take_lost_session(late), None);
        // a drop while still getting back in counts from the first drop
        s.on_ended(
            "SignalClose",
            Some("PA_2".into()),
            late + Duration::from_secs(5),
        );
        assert_eq!(s.dropped.as_ref().map(|d| d.since), Some(late));
        // after a reset, a new drop counts from its own time
        s.reset_call();
        s.begin_join("c", "me", None, Bitrate::default());
        s.on_ended(
            "SignalClose",
            Some("PA_2".into()),
            t0 + Duration::from_secs(30),
        );
        assert_eq!(
            s.dropped.as_ref().map(|d| d.since),
            Some(t0 + Duration::from_secs(30))
        );
        assert_eq!(
            s.rejoin_failed("Network", t0 + Duration::from_secs(31)),
            RejoinNext::Retry(Duration::from_secs(1), "PA_2".into())
        );
        let attempt = s.attempt;
        assert!(s.active());
        assert!(
            matches!(s.finish_join(attempt, Err(anyhow::anyhow!("CannotJoinCall (403)"))), Joined::Dropped(k) if k == "CannotJoinCall")
        );
        s.dropped = None;
        s.phase = Phase::Connecting;
        assert!(s.active());
    }

    #[test]
    fn a_refused_rejoin_is_final() {
        let mut s = session();
        let t0 = Instant::now();
        s.begin_join("c", "me", None, Bitrate::default());
        s.on_ended("ConnectionTimeout", Some("PA_1".into()), t0);
        assert_eq!(
            s.rejoin_failed("VoiceRejoinRefused", t0),
            RejoinNext::GiveUp
        );
        assert_eq!(s.phase, Phase::Disconnected);
        assert!(!s.can_rejoin);
        assert_eq!(s.error.as_deref(), Some("VoiceRejoinRefused"));
        assert_eq!(s.take_lost_session(t0), None);
    }

    #[test]
    fn other_ends_do_not_rejoin_by_themselves() {
        let mut s = session();
        let t0 = Instant::now();
        s.begin_join("c", "me", None, Bitrate::default());
        // another device took the seat: no Rejoin
        assert_eq!(
            s.on_ended("DuplicateIdentity", Some("PA_1".into()), t0),
            EndAction::Disconnected
        );
        assert!(!s.can_rejoin);
        assert_eq!(s.phase, Phase::Disconnected);
        // the room closed: Rejoin offered
        s.begin_join("c", "me", None, Bitrate::default());
        s.can_rejoin = true;
        assert_eq!(s.on_ended("RoomDeleted", None, t0), EndAction::Disconnected);
        assert!(s.can_rejoin);
        // a lost connection without a session cannot rejoin on its own
        s.begin_join("c", "me", None, Bitrate::default());
        assert_eq!(s.on_ended("SignalClose", None, t0), EndAction::Disconnected);
        // reset forgets it all
        s.reset_call();
        assert!(s.dropped.is_none() && s.can_rejoin && s.lost_session.is_none());
    }

    /// (fixU) a move is followed from the call's room, or just after
    /// LiveKit removed you from it; not from elsewhere, not later
    #[test]
    fn moves_follow_the_call() {
        let mut s = session();
        let t0 = Instant::now();
        assert!(!s.accepts_move_from("a", t0));
        s.begin_join("a", "me", None, Bitrate::default());
        assert!(s.accepts_move_from("a", t0));
        assert!(!s.accepts_move_from("b", t0));
        assert_eq!(
            s.on_ended("ParticipantRemoved", Some("PA_1".into()), t0),
            EndAction::Removed
        );
        s.reset_call();
        assert!(s.accepts_move_from("a", t0 + Duration::from_secs(5)));
        assert!(!s.accepts_move_from("a", t0 + Duration::from_secs(16)));
        s.moved();
        assert!(!s.accepts_move_from("a", t0));
    }

    /// a ring for the chat of a call that ended (Disconnected) still rings
    #[test]
    fn a_disconnected_call_still_rings() {
        let mut s = session();
        s.begin_join("dm", "me", None, Bitrate::default());
        s.phase = Phase::Disconnected;
        let ring = EventV1::VoiceCallUpdate {
            initiator_id: "x".into(),
            channel_id: "dm".into(),
            started_at: None,
            ended: false,
        };
        s.on_gateway(&ring, Some("me"));
        assert_eq!(s.rings.len(), 1);
        // while in that call it does not
        s.rings.clear();
        s.phase = Phase::Connected;
        s.on_gateway(&ring, Some("me"));
        assert!(s.rings.is_empty());
    }

    #[test]
    fn rings_expire_and_decline() {
        let mut s = session();
        s.rings.push(Ring {
            channel: "c".into(),
            initiator: "x".into(),
            at: Instant::now() - RING_TIMEOUT,
        });
        s.rings.push(Ring {
            channel: "d".into(),
            initiator: "x".into(),
            at: Instant::now(),
        });
        assert!(s.expire_rings());
        assert_eq!(s.rings.len(), 1);
        assert!(s.decline_ring("d", None, None).is_none());
        assert!(s.rings.is_empty());
        s.ring_out("e", vec!["b".into()]);
        assert_eq!(s.outgoing.as_ref().unwrap().ringing, vec!["b".to_owned()]);
    }
}

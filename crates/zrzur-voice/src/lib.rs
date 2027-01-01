//! Voice calls for the Zrzur apps, without a UI: the LiveKit room, the
//! microphone and speakers, per-person volume, mute and deafen, speaking
//! detection and the noise suppression levels (off, standard, RNNoise,
//! DeepFilterNet 3).
//!
//! Ported from Zrzur Voice (`repos/voice`, AGPL, same project): `audio.rs`
//! is its `src/audio.rs` (the tests that need recorded sound files are left
//! there), `call.rs` its `src/voice.rs` with participant events added.
//!
//! The parts:
//! - [`Voice`]: the controller an app keeps for its whole run (one
//!   [`audio::Shared`], the settings, mute and deafen, the call if any).
//! - [`Joining`]: what a join needs, taken from the controller and run on
//!   the app's tokio runtime ([`Joining::connect`]); the [`Call`] it gives
//!   back is handed to [`Voice::attach`].
//! - [`CallEvent`]: what happens in the call (people, speaking, mute,
//!   connection), sent on a channel.
//!
//! Nothing runs while idle: the devices are opened only in a call or a
//! microphone test, and DeepFilterNet's model is loaded only when chosen.

pub mod audio;
mod call;
#[cfg(feature = "camera")]
pub mod camera;
pub mod colour;
// (lane e2ee) end-to-end encrypted calls (0029)
pub mod e2ee;
#[cfg(windows)]
pub mod gpu_encode;
#[cfg(all(windows, feature = "screen"))]
pub mod gpu_share;
pub mod keys;
pub mod loopback;
// (fixU) rejoining a dropped call, and what a failed join says
pub mod rejoin;
#[cfg(feature = "screen")]
pub mod screen;
pub mod session;
pub mod sound;
pub mod stats;
pub mod video;
pub mod watching;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use audio::Shared;
pub use call::{
    Bitrate, Call, CallEncryption, CallEvent, Person, Signal, encryption_of, screen_audio_key,
};
pub use colour::Matrix;
pub use video::{Picture, VideoSource, Videos};

/// Audio engines running now (a call or a microphone test)
pub static AUDIO_RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Noise suppression, as Zrzur Voice and the web app offer it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Suppression {
    /// Sent as it is
    Off,
    /// WebRTC's own noise suppression (steady noise such as fans)
    #[default]
    Standard,
    /// RNNoise and the voice gate (keyboard, fan and steady noise)
    Rnnoise,
    /// DeepFilterNet 3 (noise, music and street sounds); its model is
    /// loaded only while this is chosen
    Deep,
}

impl Suppression {
    pub const ALL: [Suppression; 4] = [
        Suppression::Off,
        Suppression::Standard,
        Suppression::Rnnoise,
        Suppression::Deep,
    ];
}

/// The person's sound settings. Device names are cpal's; empty is the
/// system default.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub input: String,
    pub output: String,
    /// 0..2, 1 is as is
    pub input_volume: f32,
    pub output_volume: f32,
    pub suppression: Suppression,
    pub echo_cancellation: bool,
    pub auto_gain: bool,
    /// Everybody in a call about equally loud
    pub even_voices: bool,
    /// A shared screen's sound steps back while somebody talks
    pub voices_over_streams: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: String::new(),
            output: String::new(),
            input_volume: 1.0,
            output_volume: 1.0,
            suppression: Suppression::Standard,
            echo_cancellation: true,
            auto_gain: true,
            even_voices: false,
            voices_over_streams: false,
        }
    }
}

/// Microphones and speakers present now (names to put in [`Settings`]).
pub fn input_devices() -> Vec<String> {
    audio::input_names()
}

pub fn output_devices() -> Vec<String> {
    audio::output_names()
}

/// The voice controller of an app: one per run.
pub struct Voice {
    shared: Arc<Shared>,
    settings: Settings,
    muted: bool,
    deafened: bool,
    /// What the voice server lets you do in the call now
    can_speak: bool,
    /// Per-person volume, 0..3 (the web's 300%), kept across calls for this run
    volumes: HashMap<String, f32>,
    call: Option<Call>,
    /// The microphone test of the settings (outside a call)
    test: Option<audio::Engine>,
}

impl Voice {
    pub fn new(settings: Settings) -> Self {
        let mut v = Self {
            shared: Shared::new(),
            settings,
            muted: false,
            deafened: false,
            can_speak: true,
            volumes: HashMap::new(),
            call: None,
            test: None,
        };
        v.apply_processing();
        v
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn in_call(&self) -> bool {
        self.call.is_some()
    }

    pub fn call(&self) -> Option<&Call> {
        self.call.as_ref()
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn deafened(&self) -> bool {
        self.deafened
    }

    /// The microphone's last level, 0..1 (the test meter)
    pub fn level(&self) -> f32 {
        self.shared.level()
    }

    /// `audio::MIC_DOWN` / `audio::SPEAKERS_DOWN` while a device is not working
    pub fn device_trouble(&self) -> u8 {
        self.shared.device_trouble()
    }

    /// What a join needs; run [`Joining::connect`] on the tokio runtime.
    pub fn joining(&self, channel: &str, node: Option<String>, bitrate: Bitrate) -> Joining {
        Joining {
            channel: channel.to_owned(),
            node,
            shared: self.shared.clone(),
            input: self.settings.input.clone(),
            output: self.settings.output.clone(),
            volumes: self.volumes.clone(),
            bitrate,
            headless: false,
            e2ee: None,
            previous_session: None,
            given: None,
        }
    }

    /// Take the connected call. A call already there is returned so the
    /// caller can leave it (`Call::leave` on the runtime).
    pub fn attach(&mut self, call: Call) -> Option<Call> {
        self.stop_mic_test();
        let old = self.call.replace(call);
        self.can_speak = true;
        self.sync_flags();
        old
    }

    /// Take the call out (to leave it: `Call::leave` on the runtime). Its
    /// devices stop at once.
    pub fn detach(&mut self) -> Option<Call> {
        let mut call = self.call.take()?;
        call.stop_audio();
        Some(call)
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        // unmuting while deafened undeafens too, as in the web app
        if !muted && self.deafened {
            self.deafened = false;
        }
        self.sync_flags();
    }

    pub fn set_deafened(&mut self, deafened: bool) {
        self.deafened = deafened;
        self.sync_flags();
    }

    /// The voice server's rights for this call (from `CallEvent::Rights`)
    pub fn set_rights(&mut self, speak: bool) {
        self.can_speak = speak;
        self.sync_flags();
    }

    /// One person's volume for you, 0..3 (1 is as sent; the web's user menu goes to 300%)
    pub fn set_volume(&mut self, user: &str, volume: f32) {
        let v = volume.clamp(0.0, 3.0);
        self.volumes.insert(user.to_owned(), v);
        self.shared.set_gain(user, v);
    }

    /// The volumes changed for people, without the sounds of shared screens
    /// (those are turned off and on by watching)
    pub fn people_volumes(&self) -> std::collections::BTreeMap<&str, f32> {
        self.volumes
            .iter()
            .filter(|(id, v)| **v != 1. && !id.contains('#'))
            .map(|(id, v)| (id.as_str(), *v))
            .collect()
    }

    pub fn volume(&self, user: &str) -> f32 {
        self.volumes.get(user).copied().unwrap_or(1.0)
    }

    /// New settings; devices are reopened only when they changed.
    pub fn set_settings(&mut self, settings: Settings) {
        let devices =
            settings.input != self.settings.input || settings.output != self.settings.output;
        let processing = settings.suppression != self.settings.suppression
            || settings.echo_cancellation != self.settings.echo_cancellation
            || settings.auto_gain != self.settings.auto_gain;
        self.settings = settings;
        if processing {
            self.apply_processing();
        } else {
            self.sync_flags();
        }
        if devices {
            if let Some(call) = self.call.as_mut() {
                call.set_devices(&self.settings.input, &self.settings.output);
            }
            if self.test.is_some() {
                self.stop_mic_test();
                self.start_mic_test();
            }
        }
        if self.settings.suppression == Suppression::Deep
            && (self.call.is_some() || self.test.is_some())
        {
            self.shared.load_deep();
        }
    }

    /// The settings' microphone test: opens the devices (outside a call)
    /// so [`Voice::level`] moves. `hear`: play your cleaned voice back.
    pub fn start_mic_test(&mut self) {
        if self.call.is_some() || self.test.is_some() {
            return;
        }
        // the frames are not sent anywhere: the receiver is dropped
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        self.test = Some(audio::start(
            self.shared.clone(),
            self.settings.input.clone(),
            self.settings.output.clone(),
            tx,
        ));
        self.sync_flags();
    }

    pub fn stop_mic_test(&mut self) {
        self.shared.set_loopback(false);
        self.test = None;
    }

    pub fn mic_test_running(&self) -> bool {
        self.test.is_some()
    }

    /// Hear yourself in the microphone test
    pub fn set_hear_yourself(&mut self, on: bool) {
        self.shared.set_loopback(on);
    }

    /// WebRTC's echo canceller and noise suppression, RNNoise, the gate and
    /// DeepFilterNet as Zrzur Voice sets them for each level.
    fn apply_processing(&mut self) {
        let s = &self.settings;
        let webrtc_noise = matches!(s.suppression, Suppression::Standard | Suppression::Rnnoise);
        self.shared
            .set_processing(s.echo_cancellation, webrtc_noise, s.auto_gain);
        self.sync_flags();
    }

    fn sync_flags(&mut self) {
        let s = &self.settings;
        self.shared.set_volumes(s.input_volume, s.output_volume);
        self.shared
            .set_listening(s.even_voices, s.voices_over_streams);
        let in_test = self.test.is_some() && self.call.is_none();
        let send = in_test || (!self.muted && !self.deafened && self.can_speak);
        self.shared.transmit.store(send, Ordering::Relaxed);
        self.shared
            .deafened
            .store(self.deafened && !in_test, Ordering::Relaxed);
        let strong = matches!(s.suppression, Suppression::Rnnoise | Suppression::Deep);
        self.shared.rnnoise.store(strong, Ordering::Relaxed);
        self.shared.gate.store(strong, Ordering::Relaxed);
        self.shared.set_ai(s.suppression == Suppression::Deep);
        if let Some(call) = &self.call {
            call.set_muted(self.muted || self.deafened || !self.can_speak);
        }
    }
}

/// Everything a join needs, `Send`, to run on the tokio runtime.
pub struct Joining {
    channel: String,
    node: Option<String>,
    shared: Arc<Shared>,
    input: String,
    output: String,
    volumes: HashMap<String, f32>,
    bitrate: Bitrate,
    headless: bool,
    /// (lane e2ee) Where the first call key comes from when the server
    /// says the call is end-to-end encrypted
    e2ee: Option<crate::e2ee::KeySource>,
    /// (fixU) a rejoin after a dropped connection: the LiveKit session this
    /// device had (the server refuses when the seat moved on meanwhile)
    previous_session: Option<String>,
    /// (fixU) a moderator's move: the new room's address and token came
    /// with the event, no `join_call`
    given: Option<(String, String)>,
}

impl Joining {
    /// (fixU) Rejoin with the session of the call that dropped
    pub fn rejoining(mut self, previous_session: String) -> Self {
        self.previous_session = Some(previous_session);
        self
    }

    /// (fixU) Join the room a move event names, with its token
    pub fn moved(mut self, url: String, token: String) -> Self {
        self.given = Some((url, token));
        self
    }

    /// (lane e2ee) An encrypted chat's call takes its first key from `source`
    pub fn with_e2ee(mut self, source: crate::e2ee::KeySource) -> Self {
        self.e2ee = Some(source);
        self
    }

    /// Join without opening the microphone and speakers (tests, bots):
    /// send with `Call::frames`, read what is heard with
    /// `Shared::heard_level`.
    pub fn headless(mut self) -> Self {
        self.headless = true;
        self
    }

    /// Ask the API for the voice token (`POST /channels/:id/join_call`),
    /// then join the LiveKit room. `me` is your user id (the room's
    /// identity for you).
    pub async fn connect(
        mut self,
        api: zrzur_core::Api,
        me: String,
        events: tokio::sync::mpsc::UnboundedSender<CallEvent>,
    ) -> anyhow::Result<Call> {
        let answer = match self.given.take() {
            // (fixU) a move: the event's room and token (`voice.connect(channel,
            // { url, token })`), never an encrypted chat's call
            Some((url, token)) => serde_json::from_value::<
                zrzur_core::models::CreateVoiceUserResponse,
            >(serde_json::json!({ "token": token, "url": url }))?,
            None => {
                let data = zrzur_core::models::DataJoinCall {
                    node: self.node.clone(),
                    force_disconnect: Some(true),
                    recipients: None,
                    previous_session: self.previous_session.clone(),
                };
                match api.join_call(&self.channel, &data).await {
                    Ok(a) => a,
                    // (fixU) `rejoinCall`: for a rejoin, a refusal from the
                    // server is final; no answer and rate limits are tried again
                    Err(e)
                        if self.previous_session.is_some()
                            && !e.is_network()
                            && !matches!(
                                e.kind().as_deref(),
                                Some("RateLimited" | "AlreadyConnected")
                            ) =>
                    {
                        anyhow::bail!("VoiceRejoinRefused")
                    }
                    Err(e) => return Err(anyhow::anyhow!("{e}")),
                }
            }
        };
        // (lane e2ee) an encrypted chat's call: never a plain call instead,
        // no key, no join
        let keys = if crate::e2ee::join_says_encrypted(&answer) {
            let Some(source) = self.e2ee else {
                anyhow::bail!("E2eeCallNotReady")
            };
            let first = source().await.map_err(|e| anyhow::anyhow!("{e}"))?;
            Some(crate::e2ee::CallKeys::new(first))
        } else if zrzur_core::known_encrypted::has(&self.channel) {
            // (security M1) a chat known to be encrypted: no plain call when
            // the server answers without encryption
            anyhow::bail!("{}", zrzur_core::known_encrypted::REQUIRED);
        } else {
            None
        };
        // the call server's address comes from the API: only TLS (or this
        // computer), so the join token and the call keys never go in clear
        if !call_url_allowed(&answer.url) {
            anyhow::bail!("CallServerNotSecure");
        }
        let _ = events.send(CallEvent::Answer {
            video: answer.video,
            screen_cap: answer.screen_quality,
        });
        let connecting = Call::connect(
            self.channel,
            me,
            &answer.url,
            &answer.token,
            self.shared,
            (!self.headless).then_some((self.input, self.output)),
            self.volumes,
            self.bitrate,
            events,
            keys,
        );
        tokio::time::timeout(std::time::Duration::from_secs(20), connecting)
            .await
            .map_err(|_| anyhow::anyhow!("the voice server did not answer"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_set_the_chain_like_voice() {
        let mut v = Voice::new(Settings::default());
        let flags = |v: &Voice| {
            let s = v.shared();
            (
                s.rnnoise.load(Ordering::Relaxed),
                s.gate.load(Ordering::Relaxed),
                s.deep.load(Ordering::Relaxed),
            )
        };
        assert_eq!(flags(&v), (false, false, false));
        v.set_settings(Settings {
            suppression: Suppression::Rnnoise,
            ..Settings::default()
        });
        assert_eq!(flags(&v), (true, true, false));
        v.set_settings(Settings {
            suppression: Suppression::Deep,
            ..Settings::default()
        });
        assert_eq!(flags(&v), (true, true, true));
        v.set_settings(Settings {
            suppression: Suppression::Off,
            ..Settings::default()
        });
        assert_eq!(flags(&v), (false, false, false));
    }

    #[test]
    fn mute_and_deafen_stop_sending() {
        let mut v = Voice::new(Settings::default());
        let send = |v: &Voice| v.shared().transmit.load(Ordering::Relaxed);
        assert!(send(&v));
        v.set_muted(true);
        assert!(!send(&v));
        v.set_muted(false);
        v.set_deafened(true);
        assert!(!send(&v) && v.shared().deafened.load(Ordering::Relaxed));
        // unmute undeafens
        v.set_muted(false);
        assert!(send(&v) && !v.deafened());
        v.set_rights(false);
        assert!(!send(&v));
    }

    #[test]
    fn volumes_are_kept_and_clamped() {
        let mut v = Voice::new(Settings::default());
        v.set_volume("a", 4.0);
        assert_eq!(v.volume("a"), 3.0);
        assert_eq!(v.volume("b"), 1.0);
    }
}

/// A LiveKit address the client may use: `wss`/`https`, or `ws`/`http` on
/// this computer only
pub fn call_url_allowed(url: &str) -> bool {
    let as_ws = if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        url.to_owned()
    };
    zrzur_core::net_policy::ws_url_allowed(&as_ws)
}

#[cfg(test)]
mod call_url_tests {
    #[test]
    fn only_tls_or_this_computer() {
        use super::call_url_allowed as ok;
        assert!(ok("wss://voice.zrzur.com"));
        assert!(ok("https://voice.zrzur.com"));
        assert!(ok("ws://127.0.0.1:7880"));
        assert!(ok("http://localhost:7880"));
        assert!(!ok("ws://voice.example.com"));
        assert!(!ok("http://voice.example.com"));
        assert!(!ok("ftp://x"));
    }
}

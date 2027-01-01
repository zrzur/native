//! One voice call: the LiveKit room, the microphone track, and the people
//! we hear. Microphones (and the sound of a shared screen) are always
//! subscribed; cameras and shared screens only while the app shows the call
//! ([`Call::set_video`]), into [`crate::video::Videos`].
//!
//! Ported from Zrzur Voice's `src/voice.rs`; the people in the call (who
//! came, who left, who is muted, who speaks) and the connection quality are
//! sent as [`CallEvent`]s for the app's call view.

use crate::audio::{self, FRAME, RATE, Shared};
#[cfg(feature = "screen")]
use crate::screen;
use crate::video::{self, VideoSource, Videos};
use futures_util::StreamExt;
use livekit::options::{AudioEncoding, TrackPublishOptions};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use livekit::webrtc::native::frame_cryptor::EncryptionState;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// Connection quality, LiveKit's four steps
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Excellent,
    Good,
    Poor,
    Lost,
}

impl From<ConnectionQuality> for Signal {
    fn from(q: ConnectionQuality) -> Self {
        match q {
            ConnectionQuality::Excellent => Signal::Excellent,
            ConnectionQuality::Good => Signal::Good,
            ConnectionQuality::Poor => Signal::Poor,
            ConnectionQuality::Lost => Signal::Lost,
        }
    }
}

/// Someone else in the call, as first seen
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Zrzur user id (the room's identity)
    pub id: String,
    /// Their microphone is muted (or not published)
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CallEvent {
    /// In the room (sent once, after joining), with the people already there
    Connected(Vec<Person>),
    Joined(Person),
    Left(String),
    /// Someone's microphone was muted or unmuted (your own too)
    Muted {
        id: String,
        muted: bool,
    },
    /// Ids of the people speaking now, yours included: measured on what the
    /// speakers play and on your own microphone, so the ring lights up the
    /// moment a voice is heard
    Speaking(Vec<String>),
    /// Your connection to the voice server
    Signal(Signal),
    Reconnecting,
    Reconnected,
    Ended(String),
    /// What the voice server lets you do here: speak (Speak permission, no
    /// server mute, a speaker on a stage) and hear (Listen, no server deafen)
    Rights {
        speak: bool,
        hear: bool,
    },
    /// A device stopped or came back (`audio::MIC_DOWN` / `SPEAKERS_DOWN` bits)
    Devices(u8),
    /// Someone's camera and shared screen are on or off (yours too);
    /// `playing`: the screen is a streamed activity, not their computer's
    Media {
        id: String,
        camera: bool,
        screen: bool,
        screen_audio: bool,
        playing: bool,
    },
    /// Someone else's connection quality
    Quality {
        id: String,
        signal: Signal,
    },
    /// (security M1) How the call's end-to-end encryption stands
    Encryption(CallEncryption),
    /// What the API said to the join, sent first (`joinCall`'s answer):
    /// `video` false = the voice only (a commentary room with too many
    /// watching), `screen_cap` a commentator's highest share (720 / 1080)
    Answer {
        video: Option<bool>,
        screen_cap: Option<u32>,
    },
}

/// An end-to-end encrypted call (0029), as the web's `callEncryption()`:
/// `Off` for a plain call; `On` while everyone else's tracks arrive
/// encrypted; `Partial` while someone sends without it; `Failing` while
/// someone's frames keep failing to decrypt
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CallEncryption {
    #[default]
    Off,
    On,
    Partial,
    Failing,
}

/// How long frames must keep failing to decrypt before the call says so
pub const DECRYPT_FAILING: Duration = Duration::from_secs(3);

/// `callEncryptionOf`: `others` are (publishes a track, is encrypted)
pub fn encryption_of(encrypting: bool, others: &[(bool, bool)], failing: bool) -> CallEncryption {
    if !encrypting {
        CallEncryption::Off
    } else if failing {
        CallEncryption::Failing
    } else if others
        .iter()
        .any(|(tracks, encrypted)| *tracks && !*encrypted)
    {
        CallEncryption::Partial
    } else {
        CallEncryption::On
    }
}

/// Failed decryptions seen lately: failing once they last [`DECRYPT_FAILING`]
#[derive(Default)]
struct DecryptWatch {
    since: Option<Instant>,
    last: Option<Instant>,
}

impl DecryptWatch {
    fn failed(&mut self, now: Instant) {
        self.since.get_or_insert(now);
        self.last = Some(now);
    }

    /// Failing now; a quiet spell of [`DECRYPT_FAILING`] clears it (a key
    /// change makes a moment of failures: only lasting ones count)
    fn failing(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|l| now.duration_since(l) > DECRYPT_FAILING)
        {
            *self = Self::default();
        }
        self.since
            .is_some_and(|s| now.duration_since(s) > DECRYPT_FAILING)
    }
}

/// Who has a camera or a screen on now, and the screen's sound
fn media_of(pubs: &HashMap<TrackSid, RemoteTrackPublication>) -> (bool, bool, bool, bool) {
    let on = |src: TrackSource| pubs.values().any(|t| t.source() == src && !t.is_muted());
    (
        on(TrackSource::Camera),
        on(TrackSource::Screenshare),
        on(TrackSource::ScreenshareAudio),
        pubs.values()
            .any(|t| t.source() == TrackSource::Screenshare && t.name() == "activity"),
    )
}

fn media_event(p: &RemoteParticipant) -> CallEvent {
    let (camera, screen, screen_audio, playing) = media_of(&p.track_publications());
    CallEvent::Media {
        id: p.identity().as_str().to_owned(),
        camera,
        screen,
        screen_audio,
        playing,
    }
}

/// The peer key of a person's shared screen sound in the mixer
pub fn screen_audio_key(id: &str) -> String {
    format!("{id}#screen")
}

/// May our microphone be heard? From the voice token / live permission.
fn may_speak(p: &Option<livekit_protocol::ParticipantPermission>) -> bool {
    let mic = livekit_protocol::TrackSource::Microphone as i32;
    match p {
        None => true,
        Some(p) => {
            p.can_publish
                && (p.can_publish_sources.is_empty() || p.can_publish_sources.contains(&mic))
        }
    }
}

fn may_hear(p: &Option<livekit_protocol::ParticipantPermission>) -> bool {
    p.as_ref().map(|p| p.can_subscribe).unwrap_or(true)
}

fn mic_published(room: &Room) -> Option<TrackSid> {
    room.local_participant()
        .track_publications()
        .into_values()
        .find(|p| p.source() == TrackSource::Microphone)
        .map(|p| p.sid())
}

/// Put the microphone in the call, or take it out, as the server allows.
/// `open`: frames go into the track. In an encrypted call it opens only once
/// the server has taken the track encrypted: a server that answers "not
/// encrypted" gets no microphone.
async fn follow_rights(
    room: &Room,
    mic: &LocalAudioTrack,
    bitrate: Bitrate,
    speak: bool,
    open: &AtomicBool,
) {
    let published = mic_published(room);
    if speak && published.is_none() {
        open.store(false, Ordering::Release);
        match room
            .local_participant()
            .publish_track(LocalTrack::Audio(mic.clone()), publish_options(bitrate))
            .await
        {
            Ok(p)
                if room.e2ee_manager().enabled()
                    && p.encryption_type() == livekit::e2ee::EncryptionType::None =>
            {
                log::error!("the microphone could not be encrypted: it stays out of this call");
                let _ = room.local_participant().unpublish_track(&p.sid()).await;
            }
            Ok(_) => open.store(true, Ordering::Release),
            Err(e) => log::warn!("microphone not allowed in this call: {e}"),
        }
    } else if !speak && let Some(sid) = published {
        let _ = room.local_participant().unpublish_track(&sid).await;
    }
}

/// Is this remote person's microphone muted (or not there)?
fn remote_muted(p: &RemoteParticipant) -> bool {
    p.track_publications()
        .into_values()
        .find(|t| t.source() == TrackSource::Microphone)
        .map(|t| t.is_muted())
        .unwrap_or(true)
}

/// Whose microphone was last said to be muted or open
#[derive(Default)]
struct Mics(std::collections::HashMap<String, bool>);

impl Mics {
    /// Notes how it is now; true when that was not said yet
    fn differs(&mut self, id: &str, muted: bool) -> bool {
        self.0.insert(id.to_owned(), muted) != Some(muted)
    }
}

pub struct Call {
    pub channel: String,
    /// The voice server's address (its node: "Voice server" in the
    /// connection details)
    pub url: String,
    room: Arc<Room>,
    mic: LocalAudioTrack,
    engine: Option<audio::Engine>,
    /// Where the microphone's frames go (for a new engine on a device change)
    frames: mpsc::Sender<Vec<i16>>,
    /// This call's number among the people heard (see `audio::Peer`)
    tag: u64,
    tasks: Vec<JoinHandle<()>>,
    shared: Arc<Shared>,
    /// The runtime the call was made on: LiveKit's calls spawn on it, so
    /// methods called from another thread (an app's UI thread) enter it
    rt: tokio::runtime::Handle,
    /// The pictures of the cameras and screens received (and your own share)
    videos: Arc<Videos>,
    /// Cameras and screens are received (the call is on screen)
    want_video: Arc<AtomicBool>,
    me: String,
    /// (lane callvideo) What each received video was last told, by track:
    /// on screen at a layer step ([`layer_step`]) or hidden (None)
    views: parking_lot::Mutex<HashMap<TrackSid, Option<u8>>>,
    /// (lane e2ee) The keys of an end-to-end encrypted call (0029)
    keys: Option<Arc<crate::e2ee::CallKeys>>,
}

/// (lane callvideo) The simulcast layer a tile of `w` × `h` device px
/// needs: 0 the 180p layer, 1 the 360p one, 2 the full picture (the web's
/// layers for a 720p camera); 3: on, size not known
pub fn layer_step(w: u32, h: u32) -> u8 {
    match w.max(h * 16 / 9) {
        0..=320 => 0,
        321..=640 => 1,
        _ => 2,
    }
}

/// Numbers the calls of this run (0 is "no call")
static NEXT_TAG: AtomicU64 = AtomicU64::new(1);

/// Opus rate of what we send: the server's voice rate (64 kbps, more on
/// supercharged servers). No DTX: its own silence detection clips the soft
/// start and the fading end of words. RED always: a lost packet is covered
/// by the next one.
#[derive(Clone, Copy, Debug)]
pub struct Bitrate(pub u64);

impl Default for Bitrate {
    fn default() -> Self {
        Bitrate(64_000)
    }
}

fn publish_options(q: Bitrate) -> TrackPublishOptions {
    TrackPublishOptions {
        source: TrackSource::Microphone,
        dtx: false,
        red: true,
        audio_encoding: Some(AudioEncoding { max_bitrate: q.0 }),
        ..Default::default()
    }
}

fn subscribe_if_voice(publication: &RemoteTrackPublication) {
    if publication.kind() == TrackKind::Audio
        && matches!(
            publication.source(),
            TrackSource::Microphone | TrackSource::ScreenshareAudio
        )
    {
        publication.set_subscribed(true);
    }
}

/// Cameras and screens: only while the call is shown
fn subscribe_if_video(publication: &RemoteTrackPublication, wanted: bool) {
    if publication.kind() == TrackKind::Video && VideoSource::of(publication.source()).is_some() {
        publication.set_subscribed(wanted);
    }
}

impl Call {
    #[allow(clippy::too_many_arguments)]
    pub async fn connect(
        channel: String,
        me: String,
        url: &str,
        token: &str,
        shared: Arc<Shared>,
        devices: Option<(String, String)>,
        volumes: HashMap<String, f32>,
        bitrate: Bitrate,
        events: mpsc::UnboundedSender<CallEvent>,
        keys: Option<Arc<crate::e2ee::CallKeys>>,
    ) -> anyhow::Result<Self> {
        // (secfix) the join token goes to this address and the signalling
        // carries the DTLS fingerprints: TLS only (plain ws/http only on
        // this machine, for local development)
        if !(zrzur_core::net_policy::ws_url_allowed(url)
            || zrzur_core::net_policy::api_url_allowed(url))
        {
            anyhow::bail!("the voice server address is not secure (wss/https)");
        }
        let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 100);
        let mic = LocalAudioTrack::create_audio_track(
            "microphone",
            RtcAudioSource::Native(source.clone()),
        );

        let mut options = RoomOptions::default();
        options.auto_subscribe = false;
        options.adaptive_stream = false;
        // (lane callvideo) as the web (rtc/state.tsx): the sender stops
        // coding a camera layer nobody watches
        options.dynacast = true;
        // two connections (send / receive), as the web app: on one shared
        // connection, other people's stereo Opus clashes with ours
        options.single_peer_connection = false;
        // (lane e2ee) an encrypted chat's call: frames encrypted here,
        // decrypted on the listener's device (0029)
        if let Some(keys) = &keys {
            #[allow(deprecated)]
            {
                options.e2ee = Some(keys.options());
            }
        }

        // join first, then add the microphone only if this room lets you
        // speak: in a listen-only room the call still works
        let tag = NEXT_TAG.fetch_add(1, Ordering::Relaxed);
        let (room, mut room_events) = Room::connect(url, token, options).await?;
        let room = Arc::new(room);
        if let Some(keys) = &keys {
            room.e2ee_manager().set_enabled(true);
            keys.send_with_current(&room);
        }
        let rights = room.local_participant().permission();
        let (speak, hear) = (may_speak(&rights), may_hear(&rights));
        let open = Arc::new(AtomicBool::new(false));
        follow_rights(&room, &mic, bitrate, speak, &open).await;
        let speak = speak && mic_published(&room).is_some();
        let _ = events.send(CallEvent::Rights { speak, hear });

        // microphone frames -> the call
        let (frame_tx, mut frame_rx) = mpsc::channel::<Vec<i16>>(32);
        let may_leave = open.clone();
        let feeder = tokio::spawn(async move {
            while let Some(samples) = frame_rx.recv().await {
                if !may_leave.load(Ordering::Acquire) {
                    continue;
                }
                let frame = AudioFrame {
                    data: samples.into(),
                    sample_rate: RATE,
                    num_channels: 1,
                    samples_per_channel: FRAME as u32,
                };
                if let Err(e) = source.capture_frame(&frame).await {
                    log::debug!("capture: {e}");
                }
            }
        });

        // no devices: headless (tests feed `frames()` themselves)
        let engine = devices
            .map(|(input, output)| audio::start(shared.clone(), input, output, frame_tx.clone()));

        // people already in the room
        let mut present = Vec::new();
        for (_, p) in room.remote_participants() {
            for (_, publication) in p.track_publications() {
                subscribe_if_voice(&publication);
            }
            present.push(Person {
                id: p.identity().as_str().to_owned(),
                muted: remote_muted(&p),
            });
        }
        let _ = events.send(CallEvent::Connected(present));
        for (_, p) in room.remote_participants() {
            let _ = events.send(media_event(&p));
        }
        let videos = Videos::new();
        let want_video = Arc::new(AtomicBool::new(false));

        // who speaks, every 100 ms: what the speakers play, your own
        // microphone, and the server's list for anyone not heard (yet)
        let ticker = {
            let (shared, room, events, me) =
                (shared.clone(), room.clone(), events.clone(), me.clone());
            tokio::spawn(async move {
                let mut last: Vec<String> = Vec::new();
                let mut trouble = 0u8;
                let mut tick = tokio::time::interval(Duration::from_millis(100));
                loop {
                    tick.tick().await;
                    let voices = shared.call_voices();
                    let mut now: BTreeSet<String> = voices
                        .iter()
                        .filter(|(_, s)| *s)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for p in room.remote_participants().into_values() {
                        let id = p.identity().as_str().to_owned();
                        if p.is_speaking() && !voices.iter().any(|(v, _)| *v == id) {
                            now.insert(id);
                        }
                    }
                    if shared.speaking.load(Ordering::Relaxed) {
                        now.insert(me.clone());
                    }
                    let now: Vec<String> = now.into_iter().collect();
                    if now != last {
                        last = now.clone();
                        if events.send(CallEvent::Speaking(now)).is_err() {
                            break;
                        }
                    }
                    let t = shared.device_trouble();
                    if t != trouble {
                        trouble = t;
                        let _ = events.send(CallEvent::Devices(t));
                    }
                }
            })
        };

        let watcher = {
            let shared = shared.clone();
            let keys = keys.clone();
            let (room, mic) = (room.clone(), mic.clone());
            let (videos, want_video) = (videos.clone(), want_video.clone());
            tokio::spawn(async move {
                let mut readers = Readers::default();
                let encrypting = keys.is_some();
                let mut decrypt = DecryptWatch::default();
                let mut told = CallEncryption::Off;
                // who was last said to be muted, and when all of them were last checked
                let mut mics = Mics::default();
                let mut checked = Instant::now();
                loop {
                    // (security M1) a tick a second keeps the decryption
                    // warning current when no event comes
                    let event = match tokio::time::timeout(
                        Duration::from_secs(1),
                        room_events.recv(),
                    )
                    .await
                    {
                        Ok(Some(event)) => Some(event),
                        Ok(None) => break,
                        Err(_) => None,
                    };
                    if encrypting {
                        if let Some(RoomEvent::E2eeStateChanged {
                            participant: Participant::Remote(_),
                            state,
                        }) = &event
                            && matches!(
                                state,
                                EncryptionState::DecryptionFailed
                                    | EncryptionState::MissingKey
                                    | EncryptionState::InternalError
                            )
                        {
                            decrypt.failed(Instant::now());
                        }
                        // your own tracks count too: the server names their encryption
                        let own = room.local_participant().track_publications();
                        let own = (
                            !own.is_empty(),
                            own.values().all(|t| {
                                t.encryption_type() != livekit::e2ee::EncryptionType::None
                            }),
                        );
                        let mut others: Vec<(bool, bool)> = room
                            .remote_participants()
                            .values()
                            .map(|p| (!p.track_publications().is_empty(), p.is_encrypted()))
                            .collect();
                        others.push(own);
                        let now = encryption_of(true, &others, decrypt.failing(Instant::now()));
                        if now != told {
                            told = now;
                            let _ = events.send(CallEvent::Encryption(now));
                        }
                    }
                    // a mute that came while a microphone was only just being
                    // published can pass without an event of its own, and then
                    // the mark was missing for the whole call: once a second
                    // everybody's is compared with what was said last
                    if checked.elapsed() >= Duration::from_secs(1) {
                        checked = Instant::now();
                        for p in room.remote_participants().values() {
                            let id = p.identity().as_str().to_owned();
                            let muted = remote_muted(p);
                            if mics.differs(&id, muted) {
                                let _ = events.send(CallEvent::Muted { id, muted });
                            }
                        }
                    }
                    let Some(event) = event else { continue };
                    match event {
                        RoomEvent::Connected {
                            participants_with_tracks,
                        } => {
                            for (_, pubs) in participants_with_tracks {
                                pubs.iter().for_each(subscribe_if_voice);
                            }
                        }
                        RoomEvent::ParticipantConnected(p) => {
                            let (id, muted) = (p.identity().as_str().to_owned(), remote_muted(&p));
                            mics.differs(&id, muted);
                            let _ = events.send(CallEvent::Joined(Person { id, muted }));
                            let _ = events.send(media_event(&p));
                        }
                        RoomEvent::TrackPublished {
                            publication,
                            participant,
                        } => {
                            subscribe_if_voice(&publication);
                            // (lane callvideo) a new video: received when the call
                            // is on screen, else asked for when it comes back
                            if want_video.load(Ordering::Relaxed) {
                                subscribe_if_video(&publication, true);
                            }
                            if publication.source() == TrackSource::Microphone {
                                let id = participant.identity().as_str().to_owned();
                                let muted = publication.is_muted();
                                mics.differs(&id, muted);
                                let _ = events.send(CallEvent::Muted { id, muted });
                            } else {
                                let _ = events.send(media_event(&participant));
                            }
                        }
                        RoomEvent::TrackUnpublished {
                            publication,
                            participant,
                        } => {
                            if publication.source() == TrackSource::Microphone {
                                let id = participant.identity().as_str().to_owned();
                                mics.differs(&id, true);
                                let _ = events.send(CallEvent::Muted { id, muted: true });
                            } else {
                                let _ = events.send(media_event(&participant));
                            }
                        }
                        RoomEvent::TrackMuted {
                            participant,
                            publication,
                        }
                        | RoomEvent::TrackUnmuted {
                            participant,
                            publication,
                        } => {
                            let id = participant.identity().as_str().to_owned();
                            if publication.source() == TrackSource::Microphone {
                                let muted = publication.is_muted();
                                mics.differs(&id, muted);
                                let _ = events.send(CallEvent::Muted { id, muted });
                            } else if let Participant::Remote(p) = &participant {
                                let _ = events.send(media_event(p));
                            } else if let Participant::Local(p) = &participant {
                                let pubs = p.track_publications();
                                let on =
                                    |src| pubs.values().any(|t| t.source() == src && !t.is_muted());
                                let _ = events.send(CallEvent::Media {
                                    id,
                                    camera: on(TrackSource::Camera),
                                    screen: on(TrackSource::Screenshare),
                                    screen_audio: false,
                                    playing: false,
                                });
                            }
                        }
                        RoomEvent::ConnectionQualityChanged {
                            quality,
                            participant: Participant::Remote(p),
                        } => {
                            let _ = events.send(CallEvent::Quality {
                                id: p.identity().as_str().to_owned(),
                                signal: quality.into(),
                            });
                        }
                        RoomEvent::TrackSubscribed {
                            track: RemoteTrack::Video(track),
                            participant,
                            publication,
                        } => {
                            let Some(src) = VideoSource::of(publication.source()) else {
                                continue;
                            };
                            let id = participant.identity().as_str().to_string();
                            log::info!("video subscribed: {id} {src:?}");
                            // (lane callvideo) arrived while the call is off screen: paused
                            if !want_video.load(Ordering::Relaxed) {
                                publication.set_enabled(false);
                            }
                            let key = format!("{id}#{src:?}");
                            let reader = video::spawn_reader(
                                track,
                                id,
                                src,
                                videos.clone(),
                                publication.mime_type(),
                            );
                            if let Some(old) = readers.insert(key, reader) {
                                old.abort();
                            }
                        }
                        RoomEvent::TrackSubscribed {
                            track: RemoteTrack::Audio(track),
                            participant,
                            publication,
                        } => {
                            let id = match publication.source() {
                                TrackSource::Microphone => {
                                    participant.identity().as_str().to_string()
                                }
                                // the sound of a shared screen: a person of its own in the mixer
                                TrackSource::ScreenshareAudio => {
                                    screen_audio_key(participant.identity().as_str())
                                }
                                _ => continue,
                            };
                            // chosen now, not when this call began
                            let gain = shared
                                .chosen_gain(&id)
                                .or_else(|| volumes.get(&id).copied())
                                .unwrap_or(1.0);
                            shared.add_call_peer(tag, &id, gain);
                            let s = shared.clone();
                            let who = id.clone();
                            // a game or a film has two sides, a voice one
                            let stereo = publication.source() == TrackSource::ScreenshareAudio;
                            let reader = tokio::spawn(async move {
                                let mut stream = NativeAudioStream::new(
                                    track.rtc_track(),
                                    RATE as i32,
                                    if stereo { 2 } else { 1 },
                                );
                                while let Some(frame) = stream.next().await {
                                    if stereo {
                                        s.push_peer_stereo(&who, &frame.data);
                                    } else {
                                        s.push_peer(&who, &frame.data);
                                    }
                                }
                            });
                            if let Some(old) = readers.insert(id, reader) {
                                old.abort();
                            }
                        }
                        RoomEvent::TrackUnsubscribed {
                            participant,
                            publication,
                            ..
                        } => {
                            let who = participant.identity().as_str().to_string();
                            log::info!("unsubscribed: {who} {:?}", publication.source());
                            let id = match publication.source() {
                                TrackSource::Microphone => who,
                                TrackSource::ScreenshareAudio => screen_audio_key(&who),
                                source => {
                                    if let Some(src) = VideoSource::of(source) {
                                        if let Some(r) = readers.remove(&format!("{who}#{src:?}")) {
                                            r.abort();
                                        }
                                        videos.remove(&who, src);
                                    }
                                    continue;
                                }
                            };
                            if let Some(r) = readers.remove(&id) {
                                r.abort();
                            }
                            shared.remove_call_peer(tag, &id);
                        }
                        RoomEvent::ParticipantDisconnected(participant) => {
                            let id = participant.identity().as_str().to_string();
                            let mine: Vec<String> = readers
                                .keys()
                                .filter(|k| *k == &id || k.starts_with(&format!("{id}#")))
                                .cloned()
                                .collect();
                            for k in mine {
                                if let Some(r) = readers.remove(&k) {
                                    r.abort();
                                }
                            }
                            shared.remove_call_peer(tag, &id);
                            shared.remove_call_peer(tag, &screen_audio_key(&id));
                            videos.remove(&id, VideoSource::Camera);
                            videos.remove(&id, VideoSource::Screen);
                            mics.0.remove(&id);
                            let _ = events.send(CallEvent::Left(id));
                        }
                        RoomEvent::ConnectionQualityChanged {
                            quality,
                            participant: Participant::Local(_),
                        } => {
                            let _ = events.send(CallEvent::Signal(quality.into()));
                        }
                        // a moderator changed what you may do (server mute,
                        // a role, made you a stage speaker): follow it live
                        RoomEvent::ParticipantPermissionChanged {
                            participant: Participant::Local(_),
                            permission,
                        } => {
                            let speak = may_speak(&permission);
                            follow_rights(&room, &mic, bitrate, speak, &open).await;
                            let speak = speak && mic_published(&room).is_some();
                            let _ = events.send(CallEvent::Rights {
                                speak,
                                hear: may_hear(&permission),
                            });
                        }
                        RoomEvent::Reconnecting => {
                            let _ = events.send(CallEvent::Reconnecting);
                        }
                        RoomEvent::Reconnected => {
                            let _ = events.send(CallEvent::Reconnected);
                        }
                        RoomEvent::Disconnected { reason } => {
                            let _ = events.send(CallEvent::Ended(format!("{reason:?}")));
                            break;
                        }
                        RoomEvent::TrackSubscriptionFailed {
                            participant,
                            track_sid,
                            error,
                        } => {
                            log::warn!(
                                "track {track_sid} of {}: {error:?}",
                                participant.identity().as_str()
                            );
                        }
                        // (lane e2ee) a new track of ours starts at key slot 0
                        RoomEvent::LocalTrackPublished { .. } => {
                            if let Some(keys) = &keys {
                                keys.send_with_current(&room);
                            }
                        }
                        _ => {}
                    }
                }
                for (_, r) in readers.drain() {
                    r.abort();
                }
            })
        };

        Ok(Self {
            channel,
            url: url.to_owned(),
            room,
            mic,
            engine,
            frames: frame_tx,
            tag,
            tasks: vec![feeder, ticker, watcher],
            shared,
            rt: tokio::runtime::Handle::current(),
            videos,
            want_video,
            me,
            views: Default::default(),
            keys,
        })
    }

    /// (lane e2ee) Whether this call is end-to-end encrypted
    pub fn encrypted(&self) -> bool {
        self.keys.is_some()
    }

    /// (lane e2ee) The chat moved to a new epoch: its call key changes (0029)
    pub fn set_call_key(&self, key: Vec<u8>, epoch: u64) {
        if let Some(keys) = &self.keys {
            let _guard = self.rt.enter();
            keys.use_key(&self.room, key, epoch);
        }
    }

    /// (lane e2ee) The epoch of the key this call uses
    pub fn call_key_epoch(&self) -> Option<u64> {
        self.keys.as_ref().map(|k| k.epoch())
    }

    /// Stop the microphone and speakers and forget this call's people now
    /// (the room may take a moment longer to close).
    pub fn stop_audio(&mut self) {
        self.engine = None;
        self.shared.clear_call_peers(self.tag);
    }

    /// Another microphone or speakers, in the call: only the devices are
    /// opened again (the call, and what others see, stays as it is).
    pub fn set_devices(&mut self, input: &str, output: &str) {
        if self.engine.is_none() {
            return;
        }
        // the old streams close before the new ones open
        self.engine = None;
        self.engine = Some(audio::start(
            self.shared.clone(),
            input.to_owned(),
            output.to_owned(),
            self.frames.clone(),
        ));
    }

    /// Where microphone frames go (10 ms, mono, 48 kHz): for a headless
    /// call that sends sound of its own (tests)
    pub fn frames(&self) -> mpsc::Sender<Vec<i16>> {
        self.frames.clone()
    }

    /// Mute shows as muted to everyone (the track stops sending).
    pub fn set_muted(&self, muted: bool) {
        let _rt = self.rt.enter();
        if muted {
            self.mic.mute();
        } else {
            self.mic.unmute();
        }
    }

    /// The room (to share a screen in it)
    pub fn room(&self) -> Arc<Room> {
        self.room.clone()
    }

    /// The pictures of the cameras and screens in the call
    pub fn videos(&self) -> Arc<Videos> {
        self.videos.clone()
    }

    /// Receive the cameras and screens (the call is on screen) or stop
    /// (nothing of them is downloaded then).
    pub fn set_video(&self, on: bool) {
        if self.want_video.swap(on, Ordering::Relaxed) == on {
            return;
        }
        log::info!("video: receiving {}", if on { "on" } else { "off" });
        let _rt = self.rt.enter();
        for p in self.room.remote_participants().into_values() {
            for publication in p.track_publications().into_values() {
                if publication.kind() != TrackKind::Video
                    || VideoSource::of(publication.source()).is_none()
                {
                    continue;
                }
                // (lane callvideo) a video asked for once stays subscribed
                // and is paused while the call is off screen (the voice
                // server stops sending it), as the web's adaptiveStream: one
                // unsubscribed and subscribed again never came back
                // (livekit 0.12.2, two connections)
                if publication.is_desired() {
                    publication.set_enabled(on);
                } else if on {
                    publication.set_subscribed(true);
                }
            }
        }
        if !on {
            self.videos.clear_remote(&self.me);
        }
        self.views.lock().clear();
    }

    /// (lane callvideo) The web's `adaptiveStream`: each received video
    /// that is on screen (`shown`: by person and source, its size in device
    /// px) is received, a camera at the layer that fits its tile; one not
    /// drawn is paused (the voice server stops sending it, nothing is
    /// decoded). A shared screen keeps the one layer its sharer chose
    /// (`shareWatch.ts`: never smaller for a small tile). `None`: every
    /// video on, at full size.
    pub fn set_views(&self, shown: Option<&HashMap<(String, VideoSource), (u32, u32)>>) {
        if !self.want_video.load(Ordering::Relaxed) {
            return;
        }
        let _rt = self.rt.enter();
        let mut told = self.views.lock();
        for p in self.room.remote_participants().into_values() {
            let id = p.identity().as_str().to_owned();
            for publication in p.track_publications().into_values() {
                let Some(src) = VideoSource::of(publication.source()) else {
                    continue;
                };
                if publication.kind() != TrackKind::Video || !publication.is_subscribed() {
                    continue;
                }
                let size = match shown {
                    None => Some(None),
                    Some(map) => map.get(&(id.clone(), src)).map(|s| Some(*s)),
                };
                let step = size.map(|s| s.map(|(w, h)| layer_step(w, h)).unwrap_or(3));
                let sid = publication.sid();
                if told.get(&sid) == Some(&step) && publication.is_enabled() == step.is_some() {
                    continue;
                }
                match size {
                    None => publication.set_enabled(false),
                    Some(size) => {
                        if src == VideoSource::Camera && publication.simulcasted() {
                            let full = publication.dimension();
                            let (w, h) = size.unwrap_or((full.0, full.1));
                            publication.update_video_dimensions(TrackDimension(w, h));
                        }
                        publication.set_enabled(true);
                    }
                }
                log::info!(
                    "video view: {id} {src:?} {}",
                    match step {
                        None => "hidden (paused)".to_owned(),
                        Some(s) => format!("on, layer step {s} for {size:?}"),
                    }
                );
                told.insert(sid, step);
            }
        }
    }

    /// Share a screen or window in this call. Run on the call's runtime.
    #[cfg(feature = "screen")]
    pub async fn share_screen(
        &self,
        kind: screen::Kind,
        id: Option<u64>,
        limit: screen::Limit,
        content: screen::Content,
    ) -> anyhow::Result<screen::Share> {
        screen::start(
            &self.room,
            screen::What::Screen(kind, id),
            limit,
            content,
            Some((self.videos.clone(), self.me.clone())),
        )
        .await
    }

    /// Put the camera in the call (`device`: its name; empty: the first)
    #[cfg(feature = "camera")]
    pub async fn start_camera(&self, device: &str) -> anyhow::Result<crate::camera::Camera> {
        crate::camera::start(
            &self.room,
            device,
            Some((self.videos.clone(), self.me.clone())),
        )
        .await
    }

    /// The runtime the call runs on
    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.rt.clone()
    }

    /// One reading of the call's statistics and what each track is, for
    /// the connection details (`own`: the quality our screen is shared at).
    /// Run it on the call's runtime.
    pub fn read_stats(
        &self,
        own: Option<crate::stats::Target>,
    ) -> impl std::future::Future<
        Output = Option<(crate::stats::Snapshot, HashMap<String, crate::stats::Label>)>,
    >
    + Send
    + 'static
    + use<> {
        let room = self.room.clone();
        async move {
            let snapshot = crate::stats::snapshot(&room).await?;
            let labels = crate::stats::labels(&room, own);
            Some((snapshot, labels))
        }
    }

    /// Your own connection quality now
    pub fn signal(&self) -> Signal {
        let _rt = self.rt.enter();
        self.room.local_participant().connection_quality().into()
    }

    pub async fn leave(self) {
        let _ = self.room.close().await;
        // the rest happens in drop
    }
}

/// Who is heard: one reading task per voice track. When the watcher is
/// stopped (the call ends), its readers stop with it, never left running.
#[derive(Default)]
struct Readers(HashMap<String, JoinHandle<()>>);

impl std::ops::Deref for Readers {
    type Target = HashMap<String, JoinHandle<()>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Readers {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for Readers {
    fn drop(&mut self) {
        for (_, t) in self.0.drain() {
            t.abort();
        }
    }
}

/// A call that ends in any way stops its tasks and devices and forgets
/// only its own people.
impl Drop for Call {
    fn drop(&mut self) {
        let _rt = self.rt.enter();
        for t in &self.tasks {
            t.abort();
        }
        self.stop_audio();
    }
}

#[cfg(test)]
mod layer_tests {
    use super::layer_step;

    #[test]
    fn a_tile_gets_the_layer_that_fits() {
        // the web's camera layers: 320x180, 640x360, 1280x720
        assert_eq!(layer_step(268, 151), 0);
        assert_eq!(layer_step(584, 329), 1);
        assert_eq!(layer_step(1184, 666), 2);
        // a tall tile is measured by its height
        assert_eq!(layer_step(300, 600), 2);
    }
}

#[cfg(test)]
mod encryption_tests {
    use super::*;

    #[test]
    fn as_the_web_says_it() {
        assert_eq!(
            encryption_of(false, &[(true, false)], true),
            CallEncryption::Off
        );
        assert_eq!(
            encryption_of(true, &[(true, true), (false, false)], false),
            CallEncryption::On
        );
        assert_eq!(
            encryption_of(true, &[(true, true), (true, false)], false),
            CallEncryption::Partial
        );
        assert_eq!(
            encryption_of(true, &[(true, false)], true),
            CallEncryption::Failing
        );
    }

    #[test]
    fn only_lasting_failures_count() {
        let t0 = Instant::now();
        let mut w = DecryptWatch::default();
        w.failed(t0);
        assert!(!w.failing(t0 + Duration::from_secs(1)));
        w.failed(t0 + Duration::from_secs(3));
        assert!(w.failing(t0 + Duration::from_millis(3500)));
        // quiet for longer than the window: cleared
        assert!(!w.failing(t0 + Duration::from_secs(7)));
    }
}

#[cfg(test)]
mod mics_tests {
    use super::Mics;

    #[test]
    fn a_mute_mark_is_said_once_and_again_when_it_changes() {
        let mut m = Mics::default();
        assert!(m.differs("a", false));
        assert!(!m.differs("a", false));
        // the mute that had no event of its own
        assert!(m.differs("a", true));
        assert!(!m.differs("a", true));
        assert!(m.differs("b", true));
    }
}

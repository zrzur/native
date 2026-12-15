//! Voice calls in the app: the glue between `zrzur-voice` (UI-free, on the
//! core's tokio runtime) and the views. One [`VoiceState`] entity for the
//! whole run, kept as a global; views observe it.
//!
//! - [`join`] / [`leave`]: start or end the call of a channel
//! - [`toggle_mute`] / [`toggle_deafen`] / [`set_volume`]
//! - the views: `ui::voice_panel` (above the user panel), `ui::voice_channel`
//!   (the call grid and the people under a voice channel in the sidebar),
//!   `ui::voice_settings` (devices, volumes, noise suppression, mic test)

use zrzur_logic::state::sounds::SoundKey;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Entity, Global, RenderImage, Task};
use zrzur_core::models as v0;
use zrzur_voice::{Bitrate, CallEvent, Settings, Signal, VideoSource, Voice, screen};

use crate::state::AppState;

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

/// Someone's camera, shared screen and the screen's sound
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Media {
    pub camera: bool,
    pub screen: bool,
    pub screen_audio: bool,
}

/// A tile of the call: a person (`Camera`) or their shared screen
pub type VideoKey = (String, VideoSource);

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

pub struct VoiceState {
    voice: Voice,
    /// Cameras and screens of the others (and yours)
    pub media: HashMap<String, Media>,
    /// The others' connection quality
    pub quality: HashMap<String, Signal>,
    /// The tile shown large (`voice.focusId()`)
    pub focus: Option<VideoKey>,
    /// The strip of the others under the focused tile
    pub show_bar: bool,
    /// The call fills the window (`voice.layout() === "fullscreen"`)
    pub fullscreen: bool,
    /// A shared screen alone on the whole window
    pub screen_full: Option<VideoKey>,
    /// Your screen share, and a start or stop on its way
    share: Option<screen::Share>,
    /// The computer's sound sent with the share ("Share audio")
    share_audio: Option<zrzur_voice::loopback::SystemAudio>,
    pub share_busy: bool,
    /// Your camera in the call, and a start or stop on its way
    camera: Option<zrzur_voice::camera::Camera>,
    pub camera_busy: bool,
    /// "Join with video": the camera starts once the call is up
    video_on_join: bool,
    /// Shared screens whose sound you turned off
    pub stream_muted: HashSet<String>,
    pub notice: Option<Notice>,
    /// When you joined this call (the call time of a DM call)
    pub joined_at: Option<Instant>,
    /// The videos as images to draw, by tile
    pub images: HashMap<VideoKey, Arc<RenderImage>>,
    video_serial: u64,
    /// The call view was drawn (videos are received only while it is)
    seen: Option<Instant>,
    /// The soundboard card is open
    pub soundboard_open: bool,
    /// Calls ringing this account, the newest last
    pub rings: Vec<Ring>,
    pub outgoing: Option<Outgoing>,
    /// The ringtone playing
    ringer: Option<zrzur_voice::sound::Sound>,
    _video: Option<Task<()>>,
    _notice: Option<Task<()>>,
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
    /// `zrzur_voice::audio::MIC_DOWN` / `SPEAKERS_DOWN`
    pub device_trouble: u8,
    /// The last join that failed (shown in the panel)
    pub error: Option<String>,
    /// Device names, read when the settings page opens
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    /// The mic test plays your voice back
    pub hear_yourself: bool,
    /// Joins started: a join that finishes after a newer one (or a leave)
    /// is dropped
    attempt: u64,
    _events: Option<Task<()>>,
    _join: Option<Task<()>>,
    _meter: Option<Task<()>>,
}

struct VoiceGlobal(Entity<VoiceState>);
impl Global for VoiceGlobal {}

/// The voice state, made on first use.
pub fn entity(cx: &mut App) -> Entity<VoiceState> {
    if let Some(g) = cx.try_global::<VoiceGlobal>() {
        return g.0.clone();
    }
    let e = cx.new(|_| VoiceState::new());
    cx.set_global(VoiceGlobal(e.clone()));
    e
}

/// The voice state if any voice feature was used yet (for render fns that
/// only have `&App`).
pub fn get(cx: &App) -> Option<Entity<VoiceState>> {
    cx.try_global::<VoiceGlobal>().map(|g| g.0.clone())
}

/// The channel of the call you are in or joining, if any
pub fn current_channel(cx: &App) -> Option<String> {
    get(cx).and_then(|v| v.read(cx).channel.clone())
}

fn settings_file() -> std::path::PathBuf {
    crate::session::data_dir().join("voice.json")
}

fn load_settings() -> Settings {
    std::fs::read_to_string(settings_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_settings(s: &Settings) {
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(settings_file(), text);
    }
}

impl VoiceState {
    fn new() -> Self {
        Self {
            voice: Voice::new(load_settings()),
            phase: Phase::Idle,
            channel: None,
            me: None,
            people: Vec::new(),
            speaking: BTreeSet::new(),
            signal: None,
            can_speak: true,
            can_hear: true,
            device_trouble: 0,
            error: None,
            inputs: Vec::new(),
            outputs: Vec::new(),
            hear_yourself: false,
            attempt: 0,
            _events: None,
            _join: None,
            _meter: None,
            media: HashMap::new(),
            quality: HashMap::new(),
            focus: None,
            show_bar: true,
            fullscreen: false,
            screen_full: None,
            share: None,
            share_audio: None,
            share_busy: false,
            camera: None,
            camera_busy: false,
            video_on_join: false,
            stream_muted: HashSet::new(),
            notice: None,
            joined_at: None,
            images: HashMap::new(),
            video_serial: 0,
            seen: None,
            soundboard_open: false,
            rings: Vec::new(),
            outgoing: None,
            ringer: None,
            _video: None,
            _notice: None,
        }
    }

    /// You are sharing your screen now
    pub fn sharing(&self) -> bool {
        self.share.is_some()
    }

    /// Your camera is in the call
    pub fn camera_on(&self) -> bool {
        self.camera.is_some()
    }

    /// The size your share is sent at, and its limit
    pub fn share_info(&self) -> Option<((u32, u32), screen::Limit)> {
        self.share.as_ref().map(|s| (s.sent_size(), s.limit))
    }

    /// The address of the voice server the call is on
    pub fn call_url(&self) -> Option<String> {
        self.voice.call().map(|c| c.url.clone())
    }

    /// One reading of the call's statistics (`ui::voice::connection`)
    pub fn read_stats(
        &self,
    ) -> Option<
        impl std::future::Future<
            Output = Option<(zrzur_voice::stats::Snapshot, HashMap<String, zrzur_voice::stats::Label>)>,
        > + Send
        + 'static
        + use<>,
    > {
        let own = self.share.as_ref().map(|s| zrzur_voice::stats::Target {
            width: s.limit.width,
            height: s.limit.height,
            fps: Some(s.limit.fps as f64),
        });
        self.voice.call().map(|c| c.read_stats(own))
    }

    /// The people's media, yours included
    pub fn media_of(&self, user: &str) -> Media {
        if self.me.as_deref() == Some(user) {
            return Media { camera: false, screen: self.share.is_some(), screen_audio: self.share_audio.is_some() };
        }
        self.media.get(user).copied().unwrap_or_default()
    }

    /// The call view was drawn now: keep receiving the videos. Called from
    /// the view's render (no re-render).
    pub fn mark_seen(&mut self) {
        self.seen = Some(Instant::now());
    }

    /// Show a tile large, or back in the grid (`voice.toggleFocus`)
    pub fn toggle_focus(&mut self, key: VideoKey) {
        self.focus = if self.focus.as_ref() == Some(&key) { None } else { Some(key) };
        self.show_bar = true;
    }

    /// Turn the videos received into images to draw; drops the old ones
    /// from the GPU. False when the call is over.
    fn pump_video(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(call) = self.voice.call() else { return false };
        let shown = self.seen.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        call.set_video(shown);
        let videos = call.videos();
        let serial = videos.serial();
        if serial == self.video_serial {
            return true;
        }
        let (new, present) = videos.take_new(self.video_serial);
        self.video_serial = serial;
        let gone: Vec<VideoKey> = self.images.keys().filter(|k| !present.contains(k)).cloned().collect();
        for k in gone {
            if let Some(old) = self.images.remove(&k) {
                cx.drop_image(old, None);
            }
        }
        for (key, pic) in new {
            let Some(buf) = image::RgbaImage::from_raw(pic.width, pic.height, pic.bgra) else { continue };
            let img = Arc::new(RenderImage::new(smallvec_frame(buf)));
            if let Some(old) = self.images.insert(key, img) {
                cx.drop_image(old, None);
            }
        }
        // a focus whose video left ends by itself (rtc/state.tsx: focusId)
        if let Some((id, VideoSource::Screen)) = &self.focus
            && !self.media_of(id).screen
        {
            self.focus = None;
        }
        cx.notify();
        true
    }

    fn drop_images(&mut self, cx: &mut App) {
        for (_, img) in self.images.drain() {
            cx.drop_image(img, None);
        }
        self.video_serial = 0;
    }

    fn run_video(&mut self, cx: &mut Context<Self>) {
        self._video = Some(cx.spawn(async move |this, cx| {
            // 30 a second while a tile is drawn; twice a second while no
            // video is on screen (minimised, another page, a game in front)
            let mut wait = 33;
            loop {
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                let go = this.update(cx, |vs, cx| {
                    let go = vs.pump_video(cx);
                    let shown = vs.seen.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
                    (go, shown)
                });
                let Ok((true, shown)) = go else { break };
                wait = if shown { 33 } else { 500 };
            }
        }));
    }

    fn show_notice(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.notice = Some(notice);
        self._notice = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |vs, cx| {
                vs.notice = None;
                cx.notify();
            });
        }));
    }

    /// Start or stop the ringtone as calls ring (one for however many)
    fn sync_ringer(&mut self) {
        let ring = !self.rings.is_empty();
        if ring && self.ringer.is_none() {
            // not when the ringtone is switched off (`sounds` store, `canPlay`)
            self.ringer = crate::logic::sounds::can_play(SoundKey::RingtoneIncoming)
                .then(|| play_sound(RINGTONE_IN, &self.voice.settings().output, true))
                .flatten();
        } else if !ring {
            self.ringer = None;
        }
    }

    pub fn muted(&self) -> bool {
        self.voice.muted()
    }

    pub fn deafened(&self) -> bool {
        self.voice.deafened()
    }

    pub fn settings(&self) -> &Settings {
        self.voice.settings()
    }

    pub fn volume(&self, user: &str) -> f32 {
        self.voice.volume(user)
    }

    /// Microphone level 0..1 (test meter, and in a call)
    pub fn level(&self) -> f32 {
        self.voice.level()
    }

    pub fn mic_test_running(&self) -> bool {
        self.voice.mic_test_running()
    }

    /// (lane setx) The audio state the microphone thread reads: push to
    /// talk, push to mute and the manual threshold are set on it
    /// (`ui::settings::voice_live`).
    pub fn shared(&self) -> std::sync::Arc<zrzur_voice::Shared> {
        self.voice.shared().clone()
    }

    pub fn in_call(&self, channel: &str) -> bool {
        self.channel.as_deref() == Some(channel)
    }

    pub fn is_speaking(&self, user: &str) -> bool {
        self.speaking.contains(user)
    }

    fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.channel = None;
        self.people.clear();
        self.speaking.clear();
        self.signal = None;
        self.can_speak = true;
        self.can_hear = true;
        self.device_trouble = 0;
        self._events = None;
        self._join = None;
        self.media.clear();
        self.quality.clear();
        self.focus = None;
        self.show_bar = true;
        self.fullscreen = false;
        self.screen_full = None;
        self.share = None;
        self.share_busy = false;
        self.camera = None;
        self.camera_busy = false;
        self.video_on_join = false;
        self.notice = None;
        self.joined_at = None;
        self.soundboard_open = false;
        self.seen = None;
        self._video = None;
    }

    fn end_call(&mut self, cx: &mut App) {
        self.attempt += 1;
        let share = self.share.take();
        let share_audio = self.share_audio.take();
        let camera = self.camera.take();
        if let Some(call) = self.voice.detach() {
            let room = call.room();
            crate::runtime::runtime().spawn(async move {
                if let Some(share) = share {
                    share.end(&room).await;
                }
                if let Some(audio) = share_audio {
                    audio.end(&room).await;
                }
                if let Some(camera) = camera {
                    camera.end(&room).await;
                }
                call.leave().await;
            });
        }
        self.drop_images(cx);
        self.reset();
    }

    fn on_event(&mut self, event: CallEvent, app: &Entity<AppState>, cx: &mut Context<Self>) {
        let me = self.me.clone().unwrap_or_default();
        match event {
            CallEvent::Connected(people) => {
                self.phase = Phase::Connected;
                // `playSound("userJoinVoice")` once you are in (deferred:
                // the sound reads the speakers from this entity)
                cx.defer(|cx| {
                    crate::logic::sounds::play(SoundKey::UserJoinVoice, false, cx);
                });
                self.people = people.into_iter().filter(|p| p.id != me).map(|p| InCall { id: p.id, muted: p.muted }).collect();
            }
            CallEvent::Joined(p) => {
                self.people.retain(|x| x.id != p.id);
                if p.id != me {
                    // `participantConnected`
                    cx.defer(|cx| {
                        crate::logic::sounds::play(SoundKey::UserJoinVoice, false, cx);
                    });
                    self.people.push(InCall { id: p.id, muted: p.muted });
                }
            }
            CallEvent::Left(id) => {
                // `participantDisconnected`
                if id != me && self.people.iter().any(|x| x.id == id) {
                    cx.defer(|cx| {
                        crate::logic::sounds::play(SoundKey::UserLeaveVoice, false, cx);
                    });
                }
                self.people.retain(|x| x.id != id);
                self.speaking.remove(&id);
                self.media.remove(&id);
                self.quality.remove(&id);
                if self.focus.as_ref().is_some_and(|(f, _)| *f == id) {
                    self.focus = None;
                }
            }
            CallEvent::Muted { id, muted } => {
                if let Some(p) = self.people.iter_mut().find(|p| p.id == id) {
                    p.muted = muted;
                }
            }
            CallEvent::Speaking(ids) => self.speaking = ids.into_iter().collect(),
            CallEvent::Signal(s) => self.signal = Some(s),
            CallEvent::Reconnecting => self.phase = Phase::Reconnecting,
            CallEvent::Reconnected => {
                self.phase = Phase::Connected;
                self.show_notice(Notice::Reconnected, cx);
            }
            CallEvent::Rights { speak, hear } => {
                self.can_speak = speak;
                self.can_hear = hear;
                self.voice.set_rights(speak);
            }
            CallEvent::Devices(bits) => {
                let was = self.device_trouble;
                self.device_trouble = bits;
                let (mic, spk) = (zrzur_voice::audio::MIC_DOWN, zrzur_voice::audio::SPEAKERS_DOWN);
                let changed = |bit: u8| (was & bit != 0) != (bits & bit != 0);
                if changed(mic) {
                    self.show_notice(if bits & mic != 0 { Notice::InputFallback } else { Notice::InputRestored }, cx);
                } else if changed(spk) {
                    self.show_notice(if bits & spk != 0 { Notice::OutputFallback } else { Notice::OutputRestored }, cx);
                }
            }
            CallEvent::Ended(reason) => {
                log::info!("voice call ended: {reason}");
                self.end_call(cx);
            }
            CallEvent::Media { id, camera, screen, screen_audio } => {
                if Some(&id) != self.me.as_ref() {
                    // (lane voicex) a screen that starts takes the big tile
                    // when nothing has it (the web's and Discord's focus)
                    let started = screen && !self.media.get(&id).is_some_and(|m| m.screen);
                    if started && self.focus.is_none() {
                        self.focus = Some((id.clone(), VideoSource::Screen));
                        self.show_bar = true;
                    }
                    self.media.insert(id, Media { camera, screen, screen_audio });
                }
            }
            CallEvent::Quality { id, signal } => {
                self.quality.insert(id, signal);
            }
        }
        let _ = app;
        cx.notify();
    }

    /// Tell the server your mute and deafen (other people's lists show it).
    fn report_state(&self, app: &Entity<AppState>, cx: &App) {
        let Some(channel) = self.channel.clone() else { return };
        let Some(api) = app.read(cx).api.clone() else { return };
        let data = v0::DataUpdateOwnVoiceState { muted: Some(self.voice.muted() || self.voice.deafened()), deafened: Some(self.voice.deafened()) };
        crate::runtime::runtime().spawn(async move {
            // right after joining the server may not have the call yet
            for wait in [0u64, 1, 2, 4] {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                match api.update_voice_state(&channel, &data).await {
                    Ok(()) => return,
                    Err(e) => log::debug!("voice state: {e}"),
                }
            }
        });
    }

    /// Keep re-rendering while the mic test meter moves.
    fn run_meter(&mut self, cx: &mut Context<Self>) {
        self._meter = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let running = this.update(cx, |v, cx| {
                    cx.notify();
                    v.voice.mic_test_running()
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

/// Join the call of `channel` (leaves the one you are in first).
pub fn join(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let v = entity(cx);
    if v.read(cx).channel.as_deref() == Some(channel) {
        return;
    }
    // a new call starts with the connection details closed
    crate::ui::voice::connection::close(cx);
    // while you share in it, stills of your screen for the channel list
    crate::ui::voice::still::watch(state, channel, cx);
    // a sound someone plays in the call must be known: its server's list
    crate::ui::voice::soundboard::preload(state, channel, cx);
    let s = state.read(cx);
    let Some(api) = s.api.clone() else { return };
    let Some(me) = s.store.me.clone() else { return };
    let node = s.config.as_ref().and_then(|c| c.voice_nodes().into_iter().next()).map(|n| n.name);
    let channel = channel.to_owned();
    let channel_id = channel.clone();
    let app = state.clone();
    v.update(cx, |vs, cx| {
        vs.end_call(cx);
        vs.voice.stop_mic_test();
        vs._meter = None;
        vs.phase = Phase::Connecting;
        vs.channel = Some(channel.clone());
        vs.me = Some(me.clone());
        vs.error = None;
        let attempt = vs.attempt;
        let joining = vs.voice.joining(&channel, node, Bitrate::default());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        vs._join = Some(cx.spawn(async move |this, cx| {
            let result = crate::runtime::run(joining.connect(api, me, tx)).await;
            let result = match result {
                Ok(r) => r,
                Err(e) => Err(e),
            };
            let ok = this.update(cx, |vs, cx| {
                match result {
                    Ok(call) if vs.attempt == attempt => {
                        if let Some(old) = vs.voice.attach(call) {
                            crate::runtime::runtime().spawn(old.leave());
                        }
                        vs.phase = Phase::Connected;
                        vs.joined_at = Some(Instant::now());
                        vs.rings.retain(|r| r.channel != channel_id);
                        vs.sync_ringer();
                        vs.run_video(cx);
                        vs.report_state(&app, cx);
                        if std::mem::take(&mut vs.video_on_join) {
                            cx.defer(toggle_camera);
                        }
                        cx.notify();
                        true
                    }
                    // a leave or another join came first
                    Ok(call) => {
                        crate::runtime::runtime().spawn(call.leave());
                        false
                    }
                    Err(e) if vs.attempt == attempt => {
                        log::warn!("voice join: {e:#}");
                        vs.reset();
                        vs.error = Some(e.to_string());
                        cx.notify();
                        false
                    }
                    Err(_) => false,
                }
            });
            if !matches!(ok, Ok(true)) {
                return;
            }
            let events = cx.spawn({
                let this = this.clone();
                let app = app.clone();
                async move |cx: &mut gpui::AsyncApp| {
                    while let Some(ev) = rx.recv().await {
                        if this.update(cx, |vs, cx| vs.on_event(ev, &app, cx)).is_err() {
                            break;
                        }
                    }
                }
            });
            let _ = this.update(cx, |vs, _| vs._events = Some(events));
        }));
        cx.notify();
    });
}

/// Leave the call (if any).
pub fn leave(cx: &mut App) {
    crate::ui::voice::connection::close(cx);
    let Some(v) = get(cx) else { return };
    let in_call = v.read(cx).channel.is_some();
    v.update(cx, |vs, cx| {
        vs.end_call(cx);
        cx.notify();
    });
    // `disconnect()`: `playSound("userLeaveVoice")` when you leave a call
    if in_call {
        crate::logic::sounds::play(SoundKey::UserLeaveVoice, false, cx);
    }
}

pub fn toggle_mute(state: &Entity<AppState>, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        let m = !(vs.voice.muted() || vs.voice.deafened());
        vs.voice.set_muted(m);
        vs.report_state(state, cx);
        cx.notify();
    });
    // `playSound("mute" | "unmute")` (logic/sounds.rs, after the update:
    // it reads the chosen speakers from this entity)
    let muted = v.read(cx).voice.muted();
    let key = if muted { SoundKey::Mute } else { SoundKey::Unmute };
    crate::logic::sounds::play(key, false, cx);
}

pub fn toggle_deafen(state: &Entity<AppState>, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        let d = !vs.voice.deafened();
        vs.voice.set_deafened(d);
        vs.report_state(state, cx);
        cx.notify();
    });
    // `playSound("deafen" | "undeafen")`
    let key = if v.read(cx).voice.deafened() { SoundKey::Deafen } else { SoundKey::Undeafen };
    crate::logic::sounds::play(key, false, cx);
}

/// One person's volume for you, 0..2
pub fn set_volume(user: &str, volume: f32, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.voice.set_volume(user, volume);
        cx.notify();
    });
}

/// Change the sound settings (saved on this device).
pub fn update_settings(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        let mut s = vs.voice.settings().clone();
        change(&mut s);
        save_settings(&s);
        vs.voice.set_settings(s);
        cx.notify();
    });
}

/// Read the device lists again (the settings page calls this when opened).
pub fn refresh_devices(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.inputs = zrzur_voice::input_devices();
        vs.outputs = zrzur_voice::output_devices();
        cx.notify();
    });
}

/// Start or stop the settings' microphone test (only outside a call).
pub fn toggle_mic_test(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        if vs.voice.mic_test_running() {
            vs.voice.stop_mic_test();
            vs.hear_yourself = false;
            vs._meter = None;
        } else if vs.phase == Phase::Idle {
            vs.voice.start_mic_test();
            vs.run_meter(cx);
        }
        cx.notify();
    });
}

pub fn set_hear_yourself(on: bool, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.hear_yourself = on && vs.voice.mic_test_running();
        vs.voice.set_hear_yourself(vs.hear_yourself);
        cx.notify();
    });
}

// ---------------------------------------------------------------- media

fn smallvec_frame(buf: image::RgbaImage) -> Vec<image::Frame> {
    vec![image::Frame::new(buf)]
}

/// The web app's sounds (`Sounds` store): the same files
pub const RINGTONE_IN: &[u8] = include_bytes!("../assets/sounds/ringtone_incoming.wav");
pub const RINGTONE_OUT: &[u8] = include_bytes!("../assets/sounds/ringtone_outgoing.wav");
pub const STREAM_START: &[u8] = include_bytes!("../assets/sounds/stream_start.wav");
pub const STREAM_END: &[u8] = include_bytes!("../assets/sounds/stream_end.wav");

/// Play one of the app's sounds on the chosen speakers
pub fn play_sound(wav: &'static [u8], output: &str, looped: bool) -> Option<zrzur_voice::sound::Sound> {
    let clip = zrzur_voice::sound::decode_wav(wav)?;
    Some(zrzur_voice::sound::play(Arc::new(clip), output, 0.5, looped))
}

/// Mark the call view as drawn (videos keep coming while it is)
pub fn mark_seen(cx: &mut App) {
    if let Some(v) = get(cx) {
        v.update(cx, |vs, _| vs.mark_seen());
    }
}

pub fn toggle_focus(key: VideoKey, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.toggle_focus(key);
        cx.notify();
    });
}

pub fn toggle_show_bar(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.show_bar = !vs.show_bar;
        cx.notify();
    });
}

pub fn toggle_fullscreen(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.fullscreen = !vs.fullscreen;
        cx.notify();
    });
}

/// A shared screen alone on the whole window, or back (Escape too)
pub fn toggle_screen_full(key: Option<VideoKey>, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.screen_full = if vs.screen_full == key { None } else { key };
        cx.notify();
    });
}

/// The sound of someone's shared screen, on or off for you
pub fn toggle_stream_sound(user: &str, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        let off = !vs.stream_muted.remove(user);
        if off {
            vs.stream_muted.insert(user.to_owned());
        }
        vs.voice.set_volume(&zrzur_voice::screen_audio_key(user), if off { 0.0 } else { 1.0 });
        cx.notify();
    });
}

pub fn set_soundboard_open(open: bool, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.soundboard_open = open;
        cx.notify();
    });
}

/// The largest share your account or the server allows
/// (`GET /billing/entitlements`); the basic one when unknown.
pub async fn share_limit(api: Option<zrzur_core::Api>) -> screen::Limit {
    let Some(api) = api else { return screen::Limit::BASIC };
    match crate::runtime::run(async move { api.billing_entitlements::<serde_json::Value>(None).await }).await {
        Ok(Ok(v)) => screen::Limit::from_entitlements(&v),
        _ => screen::Limit::BASIC,
    }
}

/// Start sharing a screen or window in the call
pub fn start_share(kind: screen::Kind, id: Option<u64>, limit: screen::Limit, content: screen::Content, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        let Some(call) = vs.voice.call() else { return };
        if vs.share.is_some() || vs.share_busy {
            return;
        }
        vs.share_busy = true;
        let room = call.room();
        let videos = call.videos();
        let me = vs.me.clone().unwrap_or_default();
        let output = vs.voice.settings().output.clone();
        let channel = vs.channel.clone();
        cx.spawn(async move |this, cx| {
            let started = crate::runtime::run(async move { screen::start(&room, kind, id, limit, content, Some((videos, me))).await }).await;
            let _ = this.update(cx, |vs, cx| {
                vs.share_busy = false;
                match started {
                    Ok(Ok(share)) if vs.channel == channel && vs.voice.in_call() => {
                        vs.share = Some(share);
                        // "Share audio": what the computer plays goes with it
                        if crate::ui::modals::voice_dialogs::screen_share_saved().audio && zrzur_voice::loopback::supported() {
                            vs.start_share_audio(cx);
                        }
                        // played and dropped at its end
                        if let Some(s) = crate::logic::sounds::can_play(SoundKey::StreamStart)
                            .then(|| play_sound(STREAM_START, &output, false))
                            .flatten()
                        {
                            std::mem::forget(s);
                        }
                        vs.watch_share(cx);
                    }
                    Ok(Ok(share)) => {
                        drop(share);
                    }
                    Ok(Err(e)) | Err(e) => {
                        log::warn!("screen share: {e:#}");
                        vs.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    });
}

/// Join with the camera on ("Join with video", "Accept with video")
pub fn join_with_video(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    join(state, channel, cx);
    want_video(channel, cx);
}

/// The call being joined in `channel` starts with the camera on
pub fn want_video(channel: &str, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, _| vs.video_on_join = vs.channel.as_deref() == Some(channel));
}

/// Turn your camera on or off (the call's camera button)
pub fn toggle_camera(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        if vs.camera_busy {
            return;
        }
        if let Some(camera) = vs.camera.take() {
            if let Some(call) = vs.voice.call() {
                let room = call.room();
                crate::runtime::runtime().spawn(async move { camera.end(&room).await });
            }
            if vs.focus.as_ref().is_some_and(|(id, src)| Some(id) == vs.me.as_ref() && *src == VideoSource::Camera) {
                vs.focus = None;
            }
            cx.notify();
            return;
        }
        let Some(call) = vs.voice.call() else { return };
        vs.camera_busy = true;
        let room = call.room();
        let videos = call.videos();
        let me = vs.me.clone().unwrap_or_default();
        let channel = vs.channel.clone();
        // (lane setx) the camera chosen in Settings › Camera (empty: the first)
        let device = crate::ui::settings::voice_prefs::get().preferred_video_device;
        cx.spawn(async move |this, cx| {
            let started = crate::runtime::run(async move { zrzur_voice::camera::start(&room, &device, Some((videos, me))).await }).await;
            let _ = this.update(cx, |vs, cx| {
                vs.camera_busy = false;
                match started {
                    Ok(Ok(camera)) if vs.channel == channel && vs.voice.in_call() => {
                        vs.camera = Some(camera);
                        vs.watch_camera(cx);
                    }
                    Ok(Ok(camera)) => drop(camera),
                    Ok(Err(e)) | Err(e) => {
                        log::warn!("camera: {e:#}");
                        vs.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    });
}

/// Stop sharing your screen
pub fn stop_share(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| vs.end_share(cx));
}

impl VoiceState {
    fn start_share_audio(&mut self, cx: &mut Context<Self>) {
        let Some(call) = self.voice.call() else { return };
        let room = call.room();
        cx.spawn(async move |this, cx| {
            let started = crate::runtime::run(async move { zrzur_voice::loopback::start(&room).await }).await;
            let _ = this.update(cx, |vs, cx| match started {
                // still sharing: keep it; else it ends with the drop
                Ok(Ok(audio)) if vs.share.is_some() => {
                    vs.share_audio = Some(audio);
                    cx.notify();
                }
                Ok(Ok(audio)) => {
                    if let Some(call) = vs.voice.call() {
                        let room = call.room();
                        crate::runtime::runtime().spawn(async move { audio.end(&room).await });
                    }
                }
                Ok(Err(e)) | Err(e) => log::warn!("share audio: {e:#}"),
            });
        })
        .detach();
    }

    /// The computer's sound goes with your share now
    pub fn sharing_audio(&self) -> bool {
        self.share_audio.is_some()
    }

    fn end_share(&mut self, cx: &mut Context<Self>) {
        let Some(share) = self.share.take() else { return };
        let audio = self.share_audio.take();
        if let Some(call) = self.voice.call() {
            let room = call.room();
            crate::runtime::runtime().spawn(async move {
                share.end(&room).await;
                if let Some(audio) = audio {
                    audio.end(&room).await;
                }
            });
        }
        if let Some(s) = crate::logic::sounds::can_play(SoundKey::StreamEnd)
            .then(|| play_sound(STREAM_END, &self.voice.settings().output, false))
            .flatten()
        {
            std::mem::forget(s);
        }
        if self.focus.as_ref().is_some_and(|(id, src)| Some(id) == self.me.as_ref() && *src == VideoSource::Screen) {
            self.focus = None;
        }
        cx.notify();
    }

    /// An unplugged camera ends here too
    fn watch_camera(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let go = this.update(cx, |vs, cx| match &vs.camera {
                    Some(c) if c.ended() => {
                        vs.camera = None;
                        cx.notify();
                        false
                    }
                    Some(_) => true,
                    None => false,
                });
                if !matches!(go, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// A shared window that closed ends the share here too
    fn watch_share(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let go = this.update(cx, |vs, cx| match &vs.share {
                    Some(s) if s.ended() => {
                        vs.end_share(cx);
                        false
                    }
                    Some(_) => true,
                    None => false,
                });
                if !matches!(go, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

// --------------------------------------------------------------- ringing

/// Ringing events from the socket (rtc/ringing.ts `applyRingEvent`); the
/// app state calls this for every event.
pub fn on_gateway(event: &zrzur_core::types::EventV1, me: Option<&str>, cx: &mut App) {
    use zrzur_core::types::EventV1;
    let (channel, change): (String, Box<dyn FnOnce(&mut VoiceState)>) = match event {
        EventV1::VoiceCallUpdate { initiator_id, channel_id, ended, .. } => {
            let (initiator, channel, ended) = (initiator_id.clone(), channel_id.clone(), *ended);
            let me = me.map(str::to_owned);
            let c = channel.clone();
            (
                channel,
                Box::new(move |vs: &mut VoiceState| {
                    if ended {
                        vs.rings.retain(|r| r.channel != c);
                        if vs.outgoing.as_ref().is_some_and(|o| o.channel == c) {
                            vs.outgoing = None;
                        }
                        return;
                    }
                    // the start only reaches the people it rings; never ring oneself
                    if me.is_none() || me.as_deref() == Some(initiator.as_str()) {
                        return;
                    }
                    // ringing for a call this device is already in is not shown
                    if vs.channel.as_deref() == Some(c.as_str()) && vs.phase != Phase::Idle {
                        return;
                    }
                    vs.rings.retain(|r| r.channel != c);
                    vs.rings.push(Ring { channel: c, initiator, at: Instant::now() });
                }),
            )
        }
        EventV1::VoiceRingEnd { channel_id, user, reason } => {
            let (c, user) = (channel_id.clone(), user.clone());
            let reason = format!("{reason:?}");
            let me = me.map(str::to_owned);
            (
                channel_id.clone(),
                Box::new(move |vs: &mut VoiceState| {
                    if me.as_deref() == Some(user.as_str()) {
                        vs.rings.retain(|r| r.channel != c);
                    }
                    if let Some(out) = vs.outgoing.as_mut()
                        && out.channel == c
                        && out.ringing.contains(&user)
                    {
                        out.ringing.retain(|u| *u != user);
                        match reason.as_str() {
                            "Declined" => out.declined.push(user),
                            "Missed" => out.missed.push(user),
                            _ => {}
                        }
                    }
                }),
            )
        }
        _ => return,
    };
    let _ = channel;
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        change(vs);
        vs.sync_ringer();
        vs.run_ring_timer(cx);
        cx.notify();
    });
}

impl VoiceState {
    /// Rings older than the timeout go (a lost end event)
    fn run_ring_timer(&mut self, cx: &mut Context<Self>) {
        if self.rings.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RING_TIMEOUT + Duration::from_millis(100)).await;
            let _ = this.update(cx, |vs, cx| {
                let before = vs.rings.len();
                vs.rings.retain(|r| r.at.elapsed() < RING_TIMEOUT);
                if vs.rings.len() != before {
                    vs.sync_ringer();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Answer a ringing call: join it (the call you are in ends)
pub fn accept_ring(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, _| {
        vs.rings.retain(|r| r.channel != channel);
        vs.sync_ringer();
    });
    join(state, channel, cx);
}

/// Decline a ringing call (`PUT /channels/:id/end_ring/:me`); this device
/// stops ringing even when the server is not reached
pub fn decline_ring(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.rings.retain(|r| r.channel != channel);
        vs.sync_ringer();
        cx.notify();
    });
    let s = state.read(cx);
    let (Some(api), Some(me)) = (s.api.clone(), s.store.me.clone()) else { return };
    let path = format!("/channels/{channel}/end_ring/{me}");
    crate::runtime::runtime().spawn(async move {
        if let Err(e) = api.send_empty(reqwest::Method::PUT, &path, None).await {
            log::warn!("[calls] decline did not reach the server: {e}");
        }
    });
}

/// Start a call in a direct message or group and ring the others (the
/// web's StartCall: join, and the server rings them)
pub fn start_call(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let others: Vec<String> = {
        let s = state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        match s.store.channels.get(channel) {
            Some(v0::Channel::DirectMessage { recipients, .. }) | Some(v0::Channel::Group { recipients, .. }) => {
                recipients.iter().filter(|r| **r != me).cloned().collect()
            }
            _ => Vec::new(),
        }
    };
    let v = entity(cx);
    v.update(cx, |vs, _| {
        vs.outgoing = Some(Outgoing { channel: channel.to_owned(), ringing: others, at: Some(Instant::now()), ..Default::default() });
    });
    join(state, channel, cx);
}

/// Dev builds: `voice-go <name> [join]` opens the first channel called
/// `name` (in any server) and, with `join`, joins its call: the lanes have
/// no channel ids at hand.
pub fn dev_go(state: &Entity<AppState>, rest: &str, cx: &mut App) {
    let mut it = rest.split_whitespace();
    let name = it.next().unwrap_or_default().to_owned();
    let join_too = it.next() == Some("join");
    let found = state.read(cx).store.channels.iter().find_map(|(id, c)| match c {
        v0::Channel::TextChannel { name: n, server, .. } if *n == name => Some((server.clone(), id.clone())),
        _ => None,
    });
    let Some((server, channel)) = found else {
        log::warn!("voice-go: no channel named {name}");
        return;
    };
    state.update(cx, |s, cx| s.navigate(crate::state::Route::Channel { server, channel: channel.clone() }, cx));
    if join_too {
        join(state, &channel, cx);
    }
}

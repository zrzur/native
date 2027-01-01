//! Voice calls in the app: the glue between `zrzur-voice` (UI-free, on the
//! core's tokio runtime) and the views. One [`VoiceState`] entity for the
//! whole run, kept as a global; views observe it.
//!
//! - [`join`] / [`leave`]: start or end the call of a channel
//! - [`toggle_mute`] / [`toggle_deafen`] / [`set_volume`]
//! - the views: `ui::voice_panel` (above the user panel), `ui::voice_channel`
//!   (the call grid and the people under a voice channel in the sidebar),
//!   `ui::voice_settings` (devices, volumes, noise suppression, mic test)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zrzur_logic::state::sounds::SoundKey;

use gpui::{App, AppContext, Context, Entity, Global, RenderImage, Task};
use zrzur_core::models as v0;
use zrzur_voice::session::{CallSound, EndAction, Joined, RejoinNext, VoiceSession};
use zrzur_voice::{CallEvent, Settings, Signal, VideoSource, screen};

/// The call's state without a UI lives in `zrzur_voice::session` (lane
/// core, step 10); these names stay here for the views
pub use zrzur_voice::session::{Notice, Phase, RING_TIMEOUT, Ring};

use crate::state::AppState;

/// Someone's camera, shared screen and the screen's sound
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Media {
    pub camera: bool,
    pub screen: bool,
    pub screen_audio: bool,
    /// the screen is a streamed activity
    pub playing: bool,
}

/// A tile of the call: a person (`Camera`) or their shared screen
pub type VideoKey = (String, VideoSource);

pub struct VoiceState {
    /// Where the call stands, who is in it, mute, ringing, saved settings
    /// (`zrzur_voice::session`); its fields read through `Deref`
    pub session: VoiceSession,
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
    /// The volumes of people, about to be written
    volumes_saved: Option<gpui::Task<()>>,
    /// Your share is the activity you are in, and the process it sounds from
    activity_share: Option<u32>,
    /// What is heard with your share: the shared window's app alone, or all
    share_hear: zrzur_voice::loopback::Hear,
    /// Whose streamed activity you watch: its picture and sound come only then
    watching: std::collections::HashSet<String>,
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
    /// Whose shared screens are open here, as the server was told
    told: zrzur_voice::watching::Watching,
    /// The call view was drawn (videos are received only while it is)
    seen: Option<Instant>,
    /// The soundboard card is open
    pub soundboard_open: bool,
    /// The call's "More" menu (Discord's): your own camera hidden from you,
    /// people without a camera or a share left out of the tiles
    pub hide_own_camera: bool,
    pub hide_without_video: bool,
    /// The ringtone playing
    ringer: Option<zrzur_voice::sound::Sound>,
    /// (fixU) the taskbar flashes for a ringing call
    ringer_flash: bool,
    _video: Option<Task<()>>,
    _notice: Option<Task<()>>,
    /// Device names, read when the settings page opens
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    /// The mic test plays your voice back
    pub hear_yourself: bool,
    _events: Option<Task<()>>,
    _join: Option<Task<()>>,
    _meter: Option<Task<()>>,
    /// (fixU) the wait before the next rejoin of a dropped call
    _rejoin: Option<Task<()>>,
}

struct VoiceGlobal(Entity<VoiceState>);
impl Global for VoiceGlobal {}

/// The voice state, made on first use.
pub fn entity(cx: &mut App) -> Entity<VoiceState> {
    if let Some(g) = cx.try_global::<VoiceGlobal>() {
        return g.0.clone();
    }
    let e = cx.new(|_| VoiceState::new());
    crate::startup::watch("voice notify", &e, cx);
    cx.set_global(VoiceGlobal(e.clone()));
    crate::controls::voice_made(&e, cx);
    // Zrzur closes: the others see it at once. Without a word the voice
    // server kept the person, and what they streamed, for half a minute.
    cx.on_app_quit(|cx| {
        let call = get(cx).and_then(|v| v.update(cx, |vs, _| vs.session.detach_call()));
        let left = call.map(|call| crate::runtime::run(call.leave()));
        async move {
            if let Some(left) = left {
                let _ = left.await;
            }
        }
    })
    .detach();
    e
}

/// The voice state if any voice feature was used yet (for render fns that
/// only have `&App`).
pub fn get(cx: &App) -> Option<Entity<VoiceState>> {
    cx.try_global::<VoiceGlobal>().map(|g| g.0.clone())
}

/// `shareCap`: a commentator's highest screen share in this call
pub fn share_cap(cx: &App) -> Option<u32> {
    get(cx).and_then(|v| v.read(cx).share_cap)
}

/// The channel of the call you are in or joining, if any
pub fn current_channel(cx: &App) -> Option<String> {
    get(cx).and_then(|v| v.read(cx).channel.clone())
}

fn settings_file() -> std::path::PathBuf {
    crate::session::data_dir().join("voice.json")
}

impl std::ops::Deref for VoiceState {
    type Target = VoiceSession;
    fn deref(&self) -> &VoiceSession {
        &self.session
    }
}

impl std::ops::DerefMut for VoiceState {
    fn deref_mut(&mut self) -> &mut VoiceSession {
        &mut self.session
    }
}

impl VoiceState {
    fn new() -> Self {
        Self {
            session: VoiceSession::new(Some(settings_file())),
            inputs: Vec::new(),
            outputs: Vec::new(),
            hear_yourself: false,
            _events: None,
            _join: None,
            _meter: None,
            _rejoin: None,
            media: HashMap::new(),
            quality: HashMap::new(),
            focus: None,
            show_bar: true,
            fullscreen: false,
            screen_full: None,
            share: None,
            share_audio: None,
            share_busy: false,
            activity_share: None,
            volumes_saved: None,
            share_hear: zrzur_voice::loopback::Hear::AllButUs,
            watching: Default::default(),
            camera: None,
            camera_busy: false,
            video_on_join: false,
            stream_muted: HashSet::new(),
            notice: None,
            joined_at: None,
            images: HashMap::new(),
            video_serial: 0,
            told: Default::default(),
            seen: None,
            soundboard_open: false,
            hide_own_camera: false,
            hide_without_video: false,
            ringer: None,
            ringer_flash: false,
            _video: None,
            _notice: None,
        }
    }

    /// You are sharing your screen now
    pub fn sharing(&self) -> bool {
        self.share.is_some()
    }

    /// Your share is the activity you are in
    pub fn streaming(&self) -> bool {
        self.share.is_some() && self.activity_share.is_some()
    }

    /// Someone streams an activity and you have not pressed "Watch": neither
    /// picture nor sound is asked for
    pub fn unwatched(&self, user: &str) -> bool {
        self.session.me.as_deref() != Some(user)
            && self.media.get(user).is_some_and(|m| m.screen && m.playing)
            && !self.watching.contains(user)
    }

    pub fn watch(&mut self, user: &str) {
        self.watching.insert(user.to_owned());
        self.stream_volume(user);
        if self.focus.is_none() {
            self.focus = Some((user.to_owned(), VideoSource::Screen));
            self.show_bar = true;
        }
    }

    /// The sound of someone's stream as it should be now
    fn stream_volume(&mut self, user: &str) {
        let off = self.unwatched(user) || self.stream_muted.contains(user);
        self.session.voice.set_volume(
            &zrzur_voice::screen_audio_key(user),
            if off { 0.0 } else { 1.0 },
        );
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
        self.session.voice.call().map(|c| c.url.clone())
    }

    /// One reading of the call's statistics (`ui::voice::connection`)
    pub fn read_stats(
        &self,
    ) -> Option<
        impl std::future::Future<
            Output = Option<(
                zrzur_voice::stats::Snapshot,
                HashMap<String, zrzur_voice::stats::Label>,
            )>,
        >
        + Send
        + 'static
        + use<>,
    > {
        let own = self.share.as_ref().map(|s| zrzur_voice::stats::Target {
            width: s.limit.width,
            height: s.limit.height,
            fps: Some(s.limit.fps as f64),
        });
        self.session.voice.call().map(|c| c.read_stats(own))
    }

    /// The people's media, yours included
    pub fn media_of(&self, user: &str) -> Media {
        if self.session.me.as_deref() == Some(user) {
            return Media {
                camera: false,
                screen: self.share.is_some(),
                screen_audio: self.share_audio.is_some(),
                playing: self.streaming(),
            };
        }
        self.media.get(user).copied().unwrap_or_default()
    }

    /// The call view was drawn now: keep receiving the videos. Called from
    /// the view's render (no re-render).
    pub fn mark_seen(&mut self) {
        self.seen = Some(Instant::now());
    }

    /// Show a tile large, or back in the grid (`voice.toggleFocus`)
    /// A screen someone else shares, as a tile to focus
    pub fn first_screen(&self) -> Option<VideoKey> {
        self.media
            .iter()
            .filter(|(_, m)| m.screen)
            .map(|(id, _)| id)
            .min()
            .map(|id| (id.clone(), VideoSource::Screen))
    }

    pub fn toggle_focus(&mut self, key: VideoKey) {
        self.focus = if self.focus.as_ref() == Some(&key) {
            None
        } else {
            Some(key)
        };
        self.show_bar = true;
    }

    /// Turn the videos received into images to draw; drops the old ones
    /// from the GPU. False when the call is over.
    fn pump_video(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(call) = self.session.voice.call() else {
            return false;
        };
        let shown = self
            .seen
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        call.set_video(shown);
        // (lane callvideo) a call on screen whose videos are quiet (none
        // yet, or just asked for again after a minimised window) is drawn
        // again before `seen` runs out, so it stays on and the videos can
        // arrive; one not drawn (another page, minimised) still goes off
        if self
            .seen
            .is_some_and(|t| (600..1500).contains(&t.elapsed().as_millis()))
        {
            cx.notify();
        }
        // (lane callvideo) each video at the size it is drawn, none hidden
        if !shown {
            // your own share's preview slows to a small still (zrzur-voice)
            call.videos().set_nothing_drawn();
        }
        if shown {
            let on = crate::ui::voice::views::on_screen(crate::ui::voice::views::scale(cx));
            if let Some(call) = self.session.voice.call() {
                call.set_views(on.as_ref());
                // each picture made at the width it is drawn (not shrunk by the GPU)
                call.videos().set_drawn(
                    on.iter()
                        .flatten()
                        .map(|(k, (w, _))| (k.clone(), *w))
                        .collect(),
                );
            }
        }
        let Some(call) = self.session.voice.call() else {
            return false;
        };
        let videos = call.videos();
        let serial = videos.serial();
        if serial == self.video_serial {
            return true;
        }
        let (new, present) = videos.take_new(self.video_serial);
        self.video_serial = serial;
        let gone: Vec<VideoKey> = self
            .images
            .keys()
            .filter(|k| !present.contains(k))
            .cloned()
            .collect();
        #[cfg(debug_assertions)]
        let gone = gone.into_iter().filter(|k| !k.0.starts_with("crowd-"));
        for k in gone {
            if let Some(old) = self.images.remove(&k) {
                cx.drop_image(old, None);
            }
        }
        for (key, pic) in new {
            let Some(buf) = image::RgbaImage::from_raw(pic.width, pic.height, pic.bgra) else {
                continue;
            };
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

    /// The shared screens drawn here now, told to the server when they change
    fn report_watching(&mut self, app: &Entity<AppState>, shown: bool, cx: &mut Context<Self>) {
        let mut open = Vec::new();
        if shown {
            let on = crate::ui::voice::views::on_screen(1.).unwrap_or_default();
            open.extend(
                self.images
                    .keys()
                    .filter(|k| {
                        k.1 == VideoSource::Screen
                            && on.contains_key(*k)
                            && self.me.as_ref() != Some(&k.0)
                    })
                    .map(|k| k.0.clone()),
            );
        }
        let Some(list) = self.told.step(open, Instant::now()) else {
            return;
        };
        let Some(api) = app.read(cx).api.clone() else {
            return;
        };
        if let Some(report) = self.session.watching_report(api, list) {
            crate::runtime::runtime().spawn(report);
        }
    }

    fn run_video(&mut self, app: Entity<AppState>, cx: &mut Context<Self>) {
        // a new seat in the call: the server knows of nothing open
        self.told = Default::default();
        self._video = Some(cx.spawn(async move |this, cx| {
            // 30 a second while a tile is drawn; twice a second while no
            // video is on screen (minimised, another page, a game in front)
            let mut wait = 33;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                let go = this.update(cx, |vs, cx| {
                    let go = vs.pump_video(cx);
                    let shown = vs
                        .seen
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
                    vs.report_watching(&app, shown, cx);
                    // a shared screen on screen: up to 60 a second (a "1080p
                    // 60" share was drawn at 30)
                    let screen = vs.images.keys().any(|(_, src)| *src == VideoSource::Screen);
                    (go, shown, screen)
                });
                let Ok((true, shown, screen)) = go else { break };
                wait = match (shown, screen) {
                    (true, true) => 16,
                    (true, false) => 33,
                    _ => 500,
                };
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
        let ring = !self.session.rings.is_empty();
        if ring && self.ringer.is_none() {
            // not when the ringtone is switched off (`sounds` store, `canPlay`)
            self.ringer = crate::logic::sounds::can_play(SoundKey::RingtoneIncoming)
                .then(|| play_sound(RINGTONE_IN, &self.session.voice.settings().output, true))
                .flatten();
        } else if !ring {
            self.ringer = None;
        }
        // (fixU) a call toast whose ring ended goes too; no ring: the
        // taskbar stops asking for attention (`callAttention(false)`)
        let ringing: Vec<String> = self
            .session
            .rings
            .iter()
            .map(|r| r.channel.clone())
            .collect();
        crate::parity::toast::keep_call_toasts(&ringing);
        if !ring && self.ringer_flash {
            self.ringer_flash = false;
            crate::parity::taskbar::stop_flash();
        }
    }

    pub fn muted(&self) -> bool {
        self.session.voice.muted()
    }

    pub fn deafened(&self) -> bool {
        self.session.voice.deafened()
    }

    pub fn settings(&self) -> &Settings {
        self.session.voice.settings()
    }

    pub fn volume(&self, user: &str) -> f32 {
        self.session.voice.volume(user)
    }

    /// Microphone level 0..1 (test meter, and in a call)
    pub fn level(&self) -> f32 {
        self.session.voice.level()
    }

    pub fn mic_test_running(&self) -> bool {
        self.session.voice.mic_test_running()
    }

    /// (lane setx) The audio state the microphone thread reads: push to
    /// talk, push to mute and the manual threshold are set on it
    /// (`ui::settings::voice_live`).
    pub fn shared(&self) -> std::sync::Arc<zrzur_voice::Shared> {
        self.session.voice.shared().clone()
    }

    pub fn in_call(&self, channel: &str) -> bool {
        self.session.channel.as_deref() == Some(channel)
    }

    pub fn is_speaking(&self, user: &str) -> bool {
        self.session.speaking.contains(user)
    }

    /// (fixK, development builds) A made-up call, connected in `channel`
    /// with `others`, that nothing joins or sends: the call view drawn from
    /// it can be looked at without being in a call (`voice-fake`)
    #[cfg(debug_assertions)]
    pub fn dev_fake(channel: &str, me: &str, others: &[String], speaking: Option<&str>) -> Self {
        let mut v = Self::new();
        v.session.phase = Phase::Connected;
        v.session.channel = Some(channel.to_owned());
        v.session.me = Some(me.to_owned());
        v.session.people = others
            .iter()
            .map(|id| zrzur_voice::session::InCall {
                id: id.clone(),
                muted: false,
            })
            .collect();
        v.session.signal = Some(Signal::Excellent);
        if let Some(who) = speaking {
            v.session.speaking.insert(who.to_owned());
        }
        v.joined_at = Some(Instant::now());
        v
    }

    /// (development builds) Somebody made up comes into the call or leaves
    /// it; nothing of it reaches the others
    #[cfg(debug_assertions)]
    pub fn dev_person(&mut self, id: &str, there: bool, camera: bool, speaking: bool) {
        self.session.people.retain(|p| p.id != id);
        self.session.speaking.remove(id);
        self.media.remove(id);
        if there {
            self.session.people.push(zrzur_voice::session::InCall {
                id: id.to_owned(),
                muted: !speaking && !camera,
            });
            self.media.insert(
                id.to_owned(),
                Media {
                    camera,
                    ..Media::default()
                },
            );
            if speaking {
                self.session.speaking.insert(id.to_owned());
            }
        }
    }

    #[cfg(debug_assertions)]
    pub fn dev_speaks(&mut self, id: &str, on: bool) {
        if on {
            self.session.speaking.insert(id.to_owned());
        } else {
            self.session.speaking.remove(id);
        }
    }

    /// (development builds) The next picture of a made-up camera
    #[cfg(debug_assertions)]
    pub fn dev_picture(&mut self, id: &str, n: u32, cx: &mut App) {
        let buf = image::RgbaImage::from_fn(256, 144, |x, y| {
            if (x + n * 4) % 64 < 32 {
                image::Rgba([90, 140, 60, 255])
            } else {
                image::Rgba([(y + 40) as u8, 70, 120, 255])
            }
        });
        if let Some(old) = self.images.insert(
            (id.to_owned(), VideoSource::Camera),
            Arc::new(RenderImage::new(smallvec_frame(buf))),
        ) {
            cx.drop_image(old, None);
        }
    }

    /// (development builds) The media of a made-up call, with still pictures
    #[cfg(debug_assertions)]
    fn dev_media(&mut self) {
        let picture = |w: u32, h: u32, tint: [u8; 3]| {
            let buf = image::RgbaImage::from_fn(w, h, |x, y| {
                let k = 0.35 + 0.65 * ((x * 8 / w + y * 5 / h) % 2) as f32;
                image::Rgba([
                    (tint[0] as f32 * k) as u8,
                    (tint[1] as f32 * k) as u8,
                    (tint[2] as f32 * k) as u8,
                    255,
                ])
            });
            Arc::new(RenderImage::new(smallvec_frame(buf)))
        };
        let ids: Vec<String> = self.session.people.iter().map(|p| p.id.clone()).collect();
        if let Some(id) = ids.first() {
            self.media.insert(
                id.clone(),
                Media {
                    camera: true,
                    ..Media::default()
                },
            );
            self.images.insert(
                (id.clone(), VideoSource::Camera),
                picture(640, 360, [200, 120, 60]),
            );
        }
        if let Some(id) = ids.get(1) {
            self.media.insert(
                id.clone(),
                Media {
                    screen: true,
                    screen_audio: true,
                    ..Media::default()
                },
            );
            self.images.insert(
                (id.clone(), VideoSource::Screen),
                picture(1280, 720, [70, 170, 90]),
            );
        }
        if let Some(p) = self.session.people.get_mut(2) {
            p.muted = true;
        }
    }

    fn reset(&mut self) {
        self.session.reset_call();
        self._events = None;
        self._join = None;
        self.media.clear();
        self.quality.clear();
        self.focus = None;
        self.show_bar = true;
        self.fullscreen = false;
        self.screen_full = None;
        self.share = None;
        self.activity_share = None;
        self.watching.clear();
        self.share_busy = false;
        self.camera = None;
        self.camera_busy = false;
        self.video_on_join = false;
        self.notice = None;
        self.joined_at = None;
        self.soundboard_open = false;
        self.seen = None;
        self._video = None;
        self.told = Default::default();
        self._rejoin = None;
    }

    /// (fixU) The call's media ends but the call stays on screen: getting
    /// back in after a drop, or Disconnected with Rejoin. The channel, the
    /// drop and when the call started are kept.
    fn end_call_keep_channel(&mut self, cx: &mut Context<Self>) {
        let s = &self.session;
        let kept = (
            s.channel.clone(),
            s.me.clone(),
            s.phase,
            s.dropped.clone(),
            s.can_rejoin,
            s.lost_session.clone(),
            s.error.clone(),
        );
        let joined_at = self.joined_at;
        self.end_call(cx);
        let (channel, me, phase, dropped, can_rejoin, lost, error) = kept;
        let s = &mut self.session;
        (
            s.channel,
            s.me,
            s.phase,
            s.dropped,
            s.can_rejoin,
            s.lost_session,
            s.error,
        ) = (channel, me, phase, dropped, can_rejoin, lost, error);
        self.joined_at = joined_at;
    }

    /// (fixU) The room ended without you leaving it: a removal ends the
    /// call (a move may follow), a lost connection joins the same room
    /// again with this device's session, anything else stays Disconnected
    fn on_room_ended(&mut self, reason: &str, app: &Entity<AppState>, cx: &mut Context<Self>) {
        let session = self
            .session
            .voice
            .call()
            .map(|c| c.room().local_participant().sid().to_string());
        match self.session.on_ended(reason, session, Instant::now()) {
            EndAction::Removed => self.end_call(cx),
            EndAction::Rejoin(sid) => {
                log::info!("voice: connection lost ({reason}), joining again");
                self.end_call_keep_channel(cx);
                if let Some(channel) = self.session.channel.clone() {
                    let app = app.clone();
                    cx.defer(move |cx| join_with(&app, &channel, How::Rejoin(sid), cx));
                }
            }
            EndAction::Disconnected => self.end_call_keep_channel(cx),
        }
    }

    /// (fixU) A rejoin failed: try again after the wait, or give up
    fn after_failed_rejoin(&mut self, kind: &str, app: &Entity<AppState>, cx: &mut Context<Self>) {
        match self.session.rejoin_failed(kind, Instant::now()) {
            RejoinNext::Retry(wait, sid) => {
                log::info!(
                    "voice: rejoin failed ({kind}), again in {} ms",
                    wait.as_millis()
                );
                let Some(channel) = self.session.channel.clone() else {
                    return;
                };
                let app = app.clone();
                self._rejoin = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |vs, _| vs._rejoin = None);
                    let _ = cx.update(|cx| join_with(&app, &channel, How::Rejoin(sid), cx));
                }));
            }
            RejoinNext::GiveUp => {
                log::warn!("voice: rejoin gave up ({kind})");
                self.end_call_keep_channel(cx);
            }
        }
        cx.notify();
    }

    fn end_call(&mut self, cx: &mut App) {
        // the room's panel above the card goes with the call (after this
        // update: it redraws the voice state)
        cx.defer(crate::ui::modals::voice_dialogs::close_room_panel);
        // (lane e2ee) no call here any more: its chat's keys need not stay open
        if let (Some(ch), Some(e2ee)) = (self.channel.clone(), crate::e2ee::e2ee(cx)) {
            e2ee.unwatch_call_key(&ch);
        }
        let share = self.share.take();
        let share_audio = self.share_audio.take();
        let camera = self.camera.take();
        if let Some(call) = self.session.detach_call() {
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
        crate::ui::voice::views::clear();
        self.reset();
    }

    fn on_event(&mut self, event: CallEvent, app: &Entity<AppState>, cx: &mut Context<Self>) {
        crate::startup::count("voice call events");
        let applied = self.session.apply(&event);
        // (0058) when this call began for us: the tab bar's call time read it,
        // but only made-up calls set it, so a real call's tab showed no time
        if self.joined_at.is_none() && self.session.phase == Phase::Connected {
            self.joined_at = Some(Instant::now());
        }
        // `playSound("userJoinVoice")` once you are in or someone joins,
        // `participantDisconnected` (deferred: the sound reads the speakers
        // from this entity)
        match applied.sound {
            Some(CallSound::Join) => cx.defer(|cx| {
                crate::logic::sounds::play(SoundKey::UserJoinVoice, false, cx);
            }),
            Some(CallSound::Leave) => cx.defer(|cx| {
                crate::logic::sounds::play(SoundKey::UserLeaveVoice, false, cx);
            }),
            None => {}
        }
        if let Some(notice) = applied.notice {
            self.show_notice(notice, cx);
        }
        match event {
            CallEvent::Left(id) => {
                self.media.remove(&id);
                self.quality.remove(&id);
                if self.focus.as_ref().is_some_and(|(f, _)| *f == id) {
                    self.focus = None;
                }
            }
            CallEvent::Media {
                id,
                camera,
                screen,
                screen_audio,
                playing,
            } => {
                if Some(&id) != self.session.me.as_ref() {
                    // (lane voicex) a screen that starts takes the big tile
                    // when nothing has it (the web's and Discord's focus)
                    let started = screen && !self.media.get(&id).is_some_and(|m| m.screen);
                    if started && !playing && self.focus.is_none() {
                        self.focus = Some((id.clone(), VideoSource::Screen));
                        self.show_bar = true;
                    }
                    if !screen {
                        self.watching.remove(&id);
                    }
                    self.media.insert(
                        id.clone(),
                        Media {
                            camera,
                            screen,
                            screen_audio,
                            playing,
                        },
                    );
                    // not watched: not heard either
                    self.stream_volume(&id);
                }
            }
            CallEvent::Quality { id, signal } => {
                self.quality.insert(id, signal);
            }
            _ => {}
        }
        if let Some(reason) = &applied.ended {
            self.on_room_ended(reason, app, cx);
        }
        cx.notify();
    }

    /// Tell the server your mute and deafen (other people's lists show it).
    fn report_state(&self, app: &Entity<AppState>, cx: &App) {
        let Some(api) = app.read(cx).api.clone() else {
            return;
        };
        if let Some(report) = self.session.state_report(api) {
            crate::runtime::runtime().spawn(report);
        }
    }

    /// Keep re-rendering while the mic test meter moves.
    fn run_meter(&mut self, cx: &mut Context<Self>) {
        self._meter = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let running = this.update(cx, |v, cx| {
                    cx.notify();
                    v.session.voice.mic_test_running()
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

/// `overlay fake <channel> <people>`: the app is in a made-up call that
/// nothing joins or sends (`off`: no call). For looking at the overlay.
#[cfg(debug_assertions)]
pub fn dev_fake_call(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    let mut words = arg.split_whitespace();
    let mut channel = words.next().unwrap_or("off").to_owned();
    // `auto`: a voice room of the server with the most people
    if channel == "auto" {
        let s = state.read(cx);
        let mut rooms: Vec<(usize, &String)> = s
            .store
            .channels
            .iter()
            .filter(|(id, _)| crate::ui::voice_channel::is_voice(s, id))
            .map(|(id, c)| {
                let server = match c {
                    zrzur_core::models::Channel::TextChannel { server, .. } => server.as_str(),
                    _ => "",
                };
                (
                    s.store
                        .members
                        .keys()
                        .filter(|(sv, _)| sv == server)
                        .count(),
                    id,
                )
            })
            .collect();
        rooms.sort();
        channel = rooms.last().map(|r| r.1.clone()).unwrap_or_default();
    }
    let count: usize = words.next().and_then(|n| n.parse().ok()).unwrap_or(3);
    let (me, others) = {
        let s = state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let server = match s.store.channels.get(&channel) {
            Some(zrzur_core::models::Channel::TextChannel { server, .. }) => server.clone(),
            _ => String::new(),
        };
        let mut ids: Vec<String> = s
            .store
            .members
            .keys()
            .filter(|(sv, u)| *sv == server && *u != me)
            .map(|(_, u)| u.clone())
            .collect();
        ids.sort();
        // more people than the server's loaded members: anybody known here
        let mut more: Vec<String> = s
            .store
            .users
            .keys()
            .filter(|u| **u != me && !ids.contains(u))
            .cloned()
            .collect();
        more.sort();
        ids.extend(more);
        ids.truncate(count);
        println!(
            "fake call: /server/{server}/channel/{channel} with {} ({})",
            ids.len(),
            ids.join(" ")
        );
        (me, ids)
    };
    entity(cx).update(cx, |v, cx| {
        let settings = v.session.voice.settings().clone();
        *v = if channel == "off" {
            VoiceState::new()
        } else {
            let mut v =
                VoiceState::dev_fake(&channel, &me, &others, others.first().map(String::as_str));
            v.dev_media();
            v
        };
        v.session.voice.set_settings(settings);
        cx.notify();
    });
}

/// (lane features) a voice channel with `voice.maker` (web `isRoomMaker`:
/// a voice room with `maker`; a room it made is never one itself)
pub fn is_room_maker(state: &Entity<AppState>, channel: &str, cx: &App) -> bool {
    matches!(
        state.read(cx).store.channels.get(channel),
        Some(v0::Channel::TextChannel { voice: Some(v), .. }) if v.maker && v.temporary.is_none()
    )
}

/// (lane features) `POST /channels/:id/rooms` (web `channel.makeRoom()`),
/// then `onRoomMade` (open the room) and join it. The server puts the room
/// next to the maker with its permissions and limit, and removes it when
/// it is empty; asking again returns the same room.
fn make_room_and_join(state: &Entity<AppState>, maker: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let (maker, app) = (maker.to_owned(), state.clone());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let made =
            crate::runtime::run(async move { api.make_room_as::<v0::Channel>(&maker).await }).await;
        match made {
            Ok(Ok(room)) => {
                let id = room.id().to_owned();
                let server = match &room {
                    v0::Channel::TextChannel { server, .. } => server.clone(),
                    _ => return,
                };
                let _ = app.update(cx, |s, cx| {
                    // the ChannelCreate event may come after the answer
                    s.store.channels.entry(id.clone()).or_insert(room);
                    s.navigate(
                        crate::state::Route::Channel {
                            server,
                            channel: id.clone(),
                        },
                        cx,
                    );
                });
                let _ = cx.update(|cx| join(&app, &id, cx));
            }
            Ok(Err(e)) => {
                let _ = app.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx));
            }
            Err(e) => log::warn!("room maker: {e}"),
        }
    })
    .detach();
}

/// Join the call of `channel` (leaves the one you are in first).
/// (state.tsx `voiceBitrateFor`) The Opus rate a call sends at: its
/// server's Wings level perk, 64 kbps without one (DMs, groups, level 0, or
/// the plans not loaded yet)
fn voice_bitrate(state: &Entity<AppState>, channel: &str, cx: &App) -> u64 {
    const BASE: u64 = 64_000;
    let s = state.read(cx);
    let server = match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => server.clone(),
        _ => return BASE,
    };
    let level = s
        .store
        .servers
        .get(&server)
        .and_then(|v| v.supercharge.as_ref())
        .map(|x| x.level)
        .unwrap_or(0);
    if level == 0 {
        return BASE;
    }
    crate::ui::modals::plus::plans(cx)
        .and_then(|p| {
            p.levels
                .iter()
                .find(|e| e.level == level)
                .map(|e| e.voice_bitrate as u64)
        })
        .filter(|b| *b >= BASE)
        .unwrap_or(BASE)
}

pub fn join(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    join_with(state, channel, How::Fresh, cx);
}

/// (fixU) How a join starts
enum How {
    /// The person joins (or presses Rejoin)
    Fresh,
    /// Back into the same room after a drop, with this device's session
    Rejoin(String),
    /// A moderator moved you: the room's address and token came with it
    Moved { url: String, token: String },
}

/// A development build that is driven by a file of commands
#[cfg(debug_assertions)]
pub fn test_start() -> bool {
    std::env::var_os("ZRZUR_DEV_COMMANDS").is_some()
}

/// A test start sends no microphone and plays nobody: every call begins
/// muted and deafened, however it is joined (`voice-mute` opens it).
#[cfg(debug_assertions)]
fn hush(voice: &mut zrzur_voice::Voice) {
    voice.set_muted(true);
    voice.set_deafened(true);
}

fn join_with(state: &Entity<AppState>, channel: &str, how: How, cx: &mut App) {
    let v = entity(cx);
    // (0058) push to talk and the threshold in place before the microphone
    // sends; the voice check, asleep at rest, keeps looking during the call
    crate::ui::settings::voice_live::apply_now(cx);
    {
        let vs = v.read(cx);
        let here = vs.channel.as_deref() == Some(channel);
        match how {
            // already in it (a Disconnected call is joined again)
            How::Fresh if here && vs.phase != Phase::Disconnected => return,
            // the person left or went elsewhere while the rejoin waited
            How::Rejoin(_) if !here || vs.session.dropped.is_none() => return,
            _ => {}
        }
    }
    // (lane features) web `Voice.connect`: a room maker is never joined
    // itself; it hands out a room of your own, which is opened and joined
    if matches!(how, How::Fresh) && is_room_maker(state, channel, cx) {
        make_room_and_join(state, channel, cx);
        return;
    }
    // a new call starts with the connection details closed
    crate::ui::voice::connection::close(cx);
    // while you share in it, stills of your screen for the channel list
    crate::ui::voice::still::watch(state, channel, cx);
    // a sound someone plays in the call must be known: its server's list
    crate::ui::voice::soundboard::preload(state, channel, cx);
    // (lane e2ee) a DM or group call where the server offers encrypted calls
    // (`encryptedCallsOffered`); a chat known to be encrypted while this
    // device is locked: the unlock window, no call (`#e2eeRefusal`)
    let private = matches!(
        state.read(cx).store.channels.get(channel),
        Some(v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. })
    );
    let offered = private
        && state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("e2ee_calls"));
    let e2ee_source = if offered { crate::e2ee::e2ee(cx) } else { None };
    if offered
        && crate::e2ee::is_encrypted(channel, cx)
        && crate::e2ee::status(cx) != crate::e2ee::E2eeStatus::Unlocked
    {
        crate::e2ee::ask_unlock(state, cx);
        return;
    }
    let s = state.read(cx);
    let Some(api) = s.api.clone() else { return };
    let Some(me) = s.store.me.clone() else { return };
    let node = s
        .config
        .as_ref()
        .and_then(|c| c.voice_nodes().into_iter().next())
        .map(|n| n.name);
    let bitrate = zrzur_voice::Bitrate(voice_bitrate(state, channel, cx));
    // what a screen share may send, asked now: "Share screen" starts at once
    cx.background_spawn(share_limit(Some(api.clone()))).detach();
    let channel = channel.to_owned();
    let app = state.clone();
    v.update(cx, |vs, cx| {
        match &how {
            // the dead call's media already ended; a newer join wins
            How::Rejoin(_) => {
                vs._rejoin = None;
                vs.session.detach_call();
            }
            _ => {
                vs.end_call(cx);
                #[cfg(debug_assertions)]
                if test_start() {
                    hush(&mut vs.session.voice);
                }
            }
        }
        vs._meter = None;
        let (attempt, joining) = vs.session.begin_join(&channel, &me, node, bitrate);
        let joining = match how {
            How::Fresh => joining,
            How::Rejoin(sid) => joining.rejoining(sid),
            How::Moved { url, token } => joining.moved(url, token),
        };
        // (lane e2ee) an encrypted chat's call takes its key from the chat's MLS group
        let joining = match &e2ee_source {
            Some(e2ee) => {
                let (e2ee, ch) = (e2ee.clone(), channel.clone());
                joining.with_e2ee(Box::new(move || {
                    Box::pin(async move {
                        e2ee.call_key(&ch)
                            .await
                            .map(|(key, epoch)| zrzur_voice::e2ee::FirstKey {
                                key: key.to_vec(),
                                epoch,
                            })
                            .map_err(|_| "E2eeCallNotReady".to_owned())
                    })
                }))
            }
            None => joining,
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let e2ee_after = e2ee_source.clone();
        let channel_after = channel.clone();
        vs._join = Some(cx.spawn(async move |this, cx| {
            let result = crate::runtime::run(joining.connect(api, me, tx)).await;
            let result = match result {
                Ok(r) => r,
                Err(e) => Err(e),
            };
            let ok = this.update(cx, |vs, cx| match vs.session.finish_join(attempt, result) {
                Joined::Joined => {
                    // (lane e2ee) follow the chat's epochs; the first in the
                    // call renews the chat's keys, so this call gets a key no
                    // earlier call used (0029)
                    if let (Some(e2ee), Some(call)) = (&e2ee_after, vs.session.voice.call())
                        && let Some(epoch) = call.call_key_epoch()
                    {
                        e2ee.watch_call_key(&channel_after, epoch);
                        if call.room().remote_participants().is_empty() {
                            let (e2ee, ch) = (e2ee.clone(), channel_after.clone());
                            crate::runtime::runtime().spawn(async move {
                                if let Err(e) = e2ee.renew_for_call(&ch).await {
                                    log::warn!("e2ee: call key not renewed: {}", e.kind());
                                }
                            });
                        }
                    }
                    // a rejoin after a drop is the same call: it keeps its start
                    vs.joined_at.get_or_insert_with(Instant::now);
                    vs.sync_ringer();
                    vs.run_video(app.clone(), cx);
                    vs.report_state(&app, cx);
                    if std::mem::take(&mut vs.video_on_join) {
                        cx.defer(toggle_camera);
                    }
                    cx.notify();
                    true
                }
                Joined::Failed => {
                    // (fixU) the call stays, Disconnected with the error
                    vs.end_call_keep_channel(cx);
                    cx.notify();
                    false
                }
                // (fixU) a rejoin after a drop failed: again, or give up
                Joined::Dropped(kind) => {
                    vs.after_failed_rejoin(&kind, &app, cx);
                    false
                }
                // a leave or another join came first
                Joined::Stale => false,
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
        vs.session.toggle_mute();
        vs.report_state(state, cx);
        cx.notify();
    });
    // `playSound("mute" | "unmute")` (logic/sounds.rs, after the update:
    // it reads the chosen speakers from this entity)
    let muted = v.read(cx).session.voice.muted();
    let key = if muted {
        SoundKey::Mute
    } else {
        SoundKey::Unmute
    };
    crate::logic::sounds::play(key, false, cx);
}

pub fn toggle_deafen(state: &Entity<AppState>, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.session.toggle_deafen();
        vs.report_state(state, cx);
        cx.notify();
    });
    // `playSound("deafen" | "undeafen")`
    let key = if v.read(cx).session.voice.deafened() {
        SoundKey::Deafen
    } else {
        SoundKey::Undeafen
    };
    crate::logic::sounds::play(key, false, cx);
}

/// One person's volume for you, 0..2
pub fn set_volume(user: &str, volume: f32, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.session.voice.set_volume(user, volume);
        // written once the slider rests, not at every step of it
        vs.volumes_saved = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let _ = this.update(cx, |vs, _| vs.session.save_people_volumes());
        }));
        cx.notify();
    });
}

/// Change the sound settings (saved on this device).
pub fn update_settings(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.session.update_settings(change);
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
        if vs.session.voice.mic_test_running() {
            vs.session.voice.stop_mic_test();
            vs.hear_yourself = false;
            vs._meter = None;
        } else if vs.session.phase == Phase::Idle {
            vs.session.voice.start_mic_test();
            vs.run_meter(cx);
        }
        cx.notify();
    });
}

pub fn set_hear_yourself(on: bool, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.hear_yourself = on && vs.session.voice.mic_test_running();
        vs.session.voice.set_hear_yourself(vs.hear_yourself);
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
pub fn play_sound(
    wav: &'static [u8],
    output: &str,
    looped: bool,
) -> Option<zrzur_voice::sound::Sound> {
    let clip = zrzur_voice::sound::decode_wav(wav)?;
    Some(zrzur_voice::sound::play(
        Arc::new(clip),
        output,
        0.5,
        looped,
    ))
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

/// Changes the call's view state (the "More" menu's options) and redraws.
pub fn update(cx: &mut App, f: impl FnOnce(&mut VoiceState, &mut Context<VoiceState>)) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        f(vs, cx);
        cx.notify();
    });
}

/// (lane perffix) One tile large (or none), off the whole window (dev command)
pub fn set_focus(key: Option<VideoKey>, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.focus = key;
        vs.screen_full = None;
        vs.show_bar = true;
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
        vs.session.voice.set_volume(
            &zrzur_voice::screen_audio_key(user),
            if off { 0.0 } else { 1.0 },
        );
        cx.notify();
    });
}

/// "Watch" on a streamed activity: its picture and sound come from now on
pub fn watch(user: &str, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.watch(user);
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
    // (Maher 2026-12-16: "Share screen" did nothing for a long while) the
    // button waited on this answer with no time limit: the last answer is
    // kept for the run, and a slow one gives up after 4 s
    static KNOWN: std::sync::Mutex<Option<screen::Limit>> = std::sync::Mutex::new(None);
    let known = KNOWN.lock().ok().and_then(|k| *k);
    let Some(api) = api else {
        return known.unwrap_or(screen::Limit::BASIC);
    };
    let ask = crate::runtime::run(async move {
        tokio::time::timeout(
            std::time::Duration::from_secs(4),
            api.billing_entitlements::<serde_json::Value>(None),
        )
        .await
    });
    match ask.await {
        Ok(Ok(Ok(v))) => {
            let limit = screen::Limit::from_entitlements(&v);
            if let Ok(mut k) = KNOWN.lock() {
                *k = Some(limit);
            }
            limit
        }
        other => {
            log::warn!(
                "screen share limit not known ({}): {}",
                if other.as_ref().is_ok_and(|o| o.is_err()) {
                    "slow"
                } else {
                    "failed"
                },
                if known.is_some() {
                    "the last one"
                } else {
                    "720p 30"
                }
            );
            known.unwrap_or(screen::Limit::BASIC)
        }
    }
}

/// Start sharing a screen or window in the call, without the computer's
/// sound (it is asked for on each share: [`start_share_with`])
pub fn start_share(
    kind: screen::Kind,
    id: Option<u64>,
    limit: screen::Limit,
    content: screen::Content,
    cx: &mut App,
) {
    start_share_with(kind, id, limit, content, false, cx);
}

/// The computer's sound joins the share running now (the share's own
/// "Share audio", asked each time; off by default)
pub fn turn_on_share_audio(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        if vs.share.is_some() && vs.share_audio.is_none() && zrzur_voice::loopback::supported() {
            vs.start_share_audio(cx);
        }
    });
}

/// [`start_share`]; `audio`: the computer's sound goes with it (chosen for
/// this share only)
pub fn start_share_with(
    kind: screen::Kind,
    id: Option<u64>,
    limit: screen::Limit,
    content: screen::Content,
    audio: bool,
    cx: &mut App,
) {
    share(
        screen::What::Screen(kind, id),
        None,
        limit,
        content,
        audio,
        cx,
    );
}

/// The activity you are in as your share: its page alone (`pictures`) and,
/// with `audio`, the sound of its process alone. A share running now ends.
pub fn stream_activity(
    _: crate::ui::voice::screen::Pressed,
    pictures: screen::Pictures,
    process: u32,
    limit: screen::Limit,
    content: screen::Content,
    audio: bool,
    cx: &mut App,
) {
    stop_share(cx);
    share(
        screen::What::Activity(pictures),
        Some(process),
        limit,
        content,
        audio,
        cx,
    );
}

fn share(
    what: screen::What,
    process: Option<u32>,
    limit: screen::Limit,
    content: screen::Content,
    audio: bool,
    cx: &mut App,
) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        let Some(call) = vs.session.voice.call() else { return };
        if vs.share.is_some() || vs.share_busy {
            return;
        }
        vs.share_busy = true;
        screen::set_data(crate::ui::modals::voice_dialogs::screen_share_saved().data.percent());
        // (lane toggles) `followScreenShare(true)`: streamer mode on while sharing, if chosen
        let own = matches!(what, screen::What::Screen(screen::Kind::Window, Some(id)) if crate::ui::stream_privacy::own_window(id));
        let hear = match (process, &what) {
            // an activity's stream: its own sound only, never the call's voices
            (Some(pid), _) => zrzur_voice::loopback::Hear::Only(pid),
            (None, screen::What::Screen(screen::Kind::Window, Some(id))) => zrzur_voice::loopback::of_window(*id),
            _ => zrzur_voice::loopback::Hear::AllButUs,
        };
        // (nothing of the app is in the picture of an activity)
        if process.is_none() {
            crate::ui::stream_privacy::sharing(true, cx);
        }
        if own && crate::ui::voice::streamer::on() {
            crate::ui::kit::snackbar::notify(zrzur_i18n::t("You are sharing Zrzur itself: while it is hidden, viewers get an empty picture.").into_owned(), cx);
        }
        let room = call.room();
        let videos = call.videos();
        let me = vs.session.me.clone().unwrap_or_default();
        let output = vs.session.voice.settings().output.clone();
        let channel = vs.session.channel.clone();
        cx.spawn(async move |this, cx| {
            let started = crate::runtime::run(async move { screen::start(&room, what, limit, content, Some((videos, me))).await }).await;
            let _ = this.update(cx, |vs, cx| {
                vs.share_busy = false;
                match started {
                    Ok(Ok(share)) if vs.session.channel == channel && vs.session.voice.in_call() => {
                        vs.share = Some(share);
                        vs.activity_share = process;
                        vs.share_hear = hear;
                        // "Share audio" (chosen for this share): what the computer plays goes with it
                        if audio && zrzur_voice::loopback::supported() {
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
                        crate::ui::stream_privacy::sharing(false, cx);
                    }
                    Ok(Err(e)) | Err(e) => {
                        crate::ui::stream_privacy::sharing(false, cx);
                        log::warn!("screen share: {e:#}");
                        // (fixU) shown in the person's language (`error_text`)
                        vs.session.error = Some("ScreenShareFailed".to_owned());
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
    v.update(cx, |vs, _| {
        vs.video_on_join = vs.session.channel.as_deref() == Some(channel)
    });
}

/// Turn your camera on or off (the call's camera button)
pub fn toggle_camera(cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        if vs.camera_busy {
            return;
        }
        if let Some(camera) = vs.camera.take() {
            if let Some(call) = vs.session.voice.call() {
                let room = call.room();
                crate::runtime::runtime().spawn(async move { camera.end(&room).await });
            }
            if vs.focus.as_ref().is_some_and(|(id, src)| {
                Some(id) == vs.session.me.as_ref() && *src == VideoSource::Camera
            }) {
                vs.focus = None;
            }
            cx.notify();
            return;
        }
        let Some(call) = vs.session.voice.call() else {
            return;
        };
        vs.camera_busy = true;
        let room = call.room();
        let videos = call.videos();
        let me = vs.session.me.clone().unwrap_or_default();
        let channel = vs.session.channel.clone();
        // (lane setx) the camera chosen in Settings › Camera (empty: the first)
        let device = crate::ui::settings::voice_prefs::get().preferred_video_device;
        cx.spawn(async move |this, cx| {
            let started = crate::runtime::run(async move {
                zrzur_voice::camera::start(&room, &device, Some((videos, me))).await
            })
            .await;
            let _ = this.update(cx, |vs, cx| {
                vs.camera_busy = false;
                match started {
                    Ok(Ok(camera))
                        if vs.session.channel == channel && vs.session.voice.in_call() =>
                    {
                        vs.camera = Some(camera);
                        vs.watch_camera(cx);
                    }
                    Ok(Ok(camera)) => drop(camera),
                    Ok(Err(e)) | Err(e) => {
                        log::warn!("camera: {e:#}");
                        vs.session.error = Some("CameraFailed".to_owned());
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
        let Some(call) = self.session.voice.call() else {
            return;
        };
        let room = call.room();
        let hear = self.share_hear;
        cx.spawn(async move |this, cx| {
            let started =
                crate::runtime::run(async move { zrzur_voice::loopback::start(&room, hear).await })
                    .await;
            let _ = this.update(cx, |vs, cx| match started {
                // still sharing: keep it; else it ends with the drop
                Ok(Ok(audio)) if vs.share.is_some() => {
                    vs.share_audio = Some(audio);
                    cx.notify();
                }
                Ok(Ok(audio)) => {
                    if let Some(call) = vs.session.voice.call() {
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
        let Some(share) = self.share.take() else {
            return;
        };
        // (lane toggles) `followScreenShare(false)`: off again if the share turned it on
        crate::ui::stream_privacy::sharing(false, cx);
        let audio = self.share_audio.take();
        self.activity_share = None;
        if let Some(call) = self.session.voice.call() {
            let room = call.room();
            crate::runtime::runtime().spawn(async move {
                share.end(&room).await;
                if let Some(audio) = audio {
                    audio.end(&room).await;
                }
            });
        }
        if let Some(s) = crate::logic::sounds::can_play(SoundKey::StreamEnd)
            .then(|| play_sound(STREAM_END, &self.session.voice.settings().output, false))
            .flatten()
        {
            std::mem::forget(s);
        }
        if self.focus.as_ref().is_some_and(|(id, src)| {
            Some(id) == self.session.me.as_ref() && *src == VideoSource::Screen
        }) {
            self.focus = None;
        }
        cx.notify();
    }

    /// An unplugged camera ends here too
    fn watch_camera(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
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
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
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
    if !matches!(
        event,
        EventV1::VoiceCallUpdate { .. } | EventV1::VoiceRingEnd { .. }
    ) {
        return;
    }
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        vs.session.on_gateway(event, me);
        vs.sync_ringer();
        vs.run_ring_timer(cx);
        cx.notify();
    });
}

impl VoiceState {
    /// Rings older than the timeout go (a lost end event)
    fn run_ring_timer(&mut self, cx: &mut Context<Self>) {
        if self.session.rings.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(RING_TIMEOUT + Duration::from_millis(100))
                .await;
            let _ = this.update(cx, |vs, cx| {
                if vs.session.expire_rings() {
                    vs.sync_ringer();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// (fixU) The text of a call error in the person's language (the web's
/// `useVoiceError`); the raw error stays in the log
pub fn error_text(e: &str) -> String {
    zrzur_i18n::t(zrzur_voice::rejoin::error_key(
        &zrzur_voice::rejoin::error_kind(e),
    ))
    .into_owned()
}

/// (fixU) "Rejoin": join the same channel again after the call ended
/// (`voice.rejoin()`)
pub fn rejoin(state: &Entity<AppState>, cx: &mut App) {
    let Some(v) = get(cx) else { return };
    let (channel, ok) = {
        let vs = v.read(cx);
        (
            vs.channel.clone(),
            vs.phase == Phase::Disconnected && vs.session.can_rejoin,
        )
    };
    if let (Some(channel), true) = (channel, ok) {
        join_with(state, &channel, How::Fresh, cx);
    }
}

/// (fixU) The events socket is connected again (`Ready`), so the network
/// is back: a rejoin waiting tries now; a call that gave up while offline
/// goes back into its room (`networkBack`)
fn network_back(state: &Entity<AppState>, cx: &mut App) {
    let Some(v) = get(cx) else { return };
    let next = v.update(cx, |vs, _| {
        let channel = vs.session.channel.clone()?;
        if vs._rejoin.take().is_some() {
            let sid = vs.session.dropped.as_ref()?.session.clone();
            return Some((channel, sid));
        }
        vs.session
            .take_lost_session(Instant::now())
            .map(|sid| (channel, sid))
    });
    if let Some((channel, sid)) = next {
        log::info!("voice: the network is back, joining again");
        join_with(state, &channel, How::Rejoin(sid), cx);
    }
}

/// (fixU) A moderator moved you to another voice channel
/// (`UserMoveVoiceChannel`): the call follows into the new room with the
/// token the event carries, keeping mute and deafen. A move that cannot be
/// followed ends the call and says so. Like Discord, the page follows only
/// when you were looking at the old room.
fn on_move(state: &Entity<AppState>, node: &str, from: &str, to: &str, token: &str, cx: &mut App) {
    let v = entity(cx);
    if !v.read(cx).session.accepts_move_from(from, Instant::now()) {
        return;
    }
    v.update(cx, |vs, _| vs.session.moved());
    let s = state.read(cx);
    let url = s
        .config
        .as_ref()
        .and_then(|c| c.voice_nodes().into_iter().find(|n| n.name == node))
        .map(|n| n.public_url);
    let server = match s.store.channels.get(to) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let looking =
        matches!(&s.route, crate::state::Route::Channel { channel, .. } if channel == from);
    match (url, server) {
        (Some(url), Some(server)) if !token.is_empty() => {
            log::info!("voice: moved by a moderator, following");
            join_with(
                state,
                to,
                How::Moved {
                    url,
                    token: token.to_owned(),
                },
                cx,
            );
            if looking {
                let to = to.to_owned();
                state.update(cx, |s, cx| {
                    s.navigate(
                        crate::state::Route::Channel {
                            server,
                            channel: to,
                        },
                        cx,
                    )
                });
            }
        }
        _ => {
            log::warn!("voice: a move without a destination, node or token");
            leave(cx);
            let text = error_text("MoveFailed");
            state.update(cx, |s, cx| s.show_error(text, cx));
        }
    }
}

/// (fixU) Events that need the app state: moves, the socket back (the
/// network is back), and a ringing call's toast and taskbar flash
pub fn on_gateway_state(
    state: &Entity<AppState>,
    event: &zrzur_core::types::EventV1,
    cx: &mut App,
) {
    use zrzur_core::types::EventV1;
    match event {
        EventV1::UserMoveVoiceChannel {
            node,
            from,
            to,
            token,
        } => on_move(state, node, from, to, token, cx),
        EventV1::Ready { .. } => network_back(state, cx),
        // the room is gone, or you lost it: nobody keeps a call in it,
        // whatever the voice server still does
        EventV1::ChannelDelete { .. }
        | EventV1::ChannelGroupLeave { .. }
        | EventV1::ServerDelete { .. }
        | EventV1::ServerMemberLeave { .. } => {
            let call = current_channel(cx);
            if room_lost(call.as_deref(), &state.read(cx).store) {
                log::info!("voice: the room of the call is gone");
                leave(cx);
            }
        }
        EventV1::VoiceCallUpdate {
            channel_id,
            initiator_id,
            ended: false,
            ..
        } => ring_attention(state, channel_id, initiator_id, cx),
        _ => {}
    }
}

/// The call's room is not among the known ones (the store heard it first)
fn room_lost(call: Option<&str>, store: &zrzur_core::store::Store) -> bool {
    call.is_some_and(|c| !store.channels.contains_key(c))
}

/// (fixU) Whether a ringing call asks for attention outside the app: the
/// window is not in front, desktop notifications are on, and you are not
/// on Do Not Disturb (CallRinging: a system notification when the page has
/// no focus, `callAttention`)
pub fn ring_wants_attention(
    notifications_on: bool,
    do_not_disturb: bool,
    window_in_front: bool,
) -> bool {
    notifications_on && !do_not_disturb && !window_in_front
}

/// (fixU) A call rings: a system toast with Answer and Decline, and the
/// taskbar button flashes
fn ring_attention(state: &Entity<AppState>, channel: &str, initiator: &str, cx: &mut App) {
    let Some(v) = get(cx) else { return };
    if !v
        .read(cx)
        .session
        .rings
        .iter()
        .any(|r| r.channel == channel)
    {
        return;
    }
    let s = state.read(cx);
    let dnd = matches!(
        s.store
            .me()
            .and_then(|u| u.status.as_ref())
            .and_then(|st| st.presence.as_ref()),
        Some(v0::Presence::Busy)
    );
    let in_front = cx.active_window().is_some();
    if !ring_wants_attention(crate::notify::enabled(), dnd, in_front) {
        return;
    }
    let caller = crate::ui::people::name_in(&s.store, initiator, None);
    use crate::ui::stream_privacy::Notice;
    let notice = crate::ui::stream_privacy::notice(&s.store, channel);
    let (title, body, picture) = match s.store.channels.get(channel) {
        Some(v0::Channel::Group { name, icon, .. }) => (
            name.clone(),
            crate::ui::tf("{0} is calling the group", &[crate::ui::arg(caller)]),
            icon.as_ref()
                .and_then(|f| crate::ui::avatar::file_url(s, f)),
        ),
        Some(_) => (
            caller,
            zrzur_i18n::t("is calling you").into_owned(),
            crate::ui::avatar::user_avatar(s, initiator, None),
        ),
        None => return,
    };
    match notice {
        Notice::Full => crate::parity::toast::show_call(channel, title, body, picture),
        Notice::Bare => crate::parity::toast::show_call(
            channel,
            zrzur_i18n::t("Incoming call").into_owned(),
            String::new(),
            None,
        ),
        Notice::None => {}
    }
    crate::parity::taskbar::flash();
    v.update(cx, |vs, _| vs.ringer_flash = true);
}

/// Answer a ringing call: join it (the call you are in ends)
pub fn accept_ring(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let v = entity(cx);
    v.update(cx, |vs, _| {
        vs.session.accept_ring(channel);
        vs.sync_ringer();
    });
    join(state, channel, cx);
}

/// Decline a ringing call (`PUT /channels/:id/end_ring/:me`); this device
/// stops ringing even when the server is not reached
pub fn decline_ring(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let (api, me) = {
        let s = state.read(cx);
        (s.api.clone(), s.store.me.clone())
    };
    let v = entity(cx);
    v.update(cx, |vs, cx| {
        if let Some(tell) = vs.session.decline_ring(channel, api, me) {
            crate::runtime::runtime().spawn(tell);
        }
        vs.sync_ringer();
        cx.notify();
    });
}

/// Start a call in a direct message or group and ring the others (the
/// web's StartCall: join, and the server rings them)
pub fn start_call(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let others: Vec<String> = {
        let s = state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        match s.store.channels.get(channel) {
            Some(v0::Channel::DirectMessage { recipients, .. })
            | Some(v0::Channel::Group { recipients, .. }) => {
                recipients.iter().filter(|r| **r != me).cloned().collect()
            }
            _ => Vec::new(),
        }
    };
    let v = entity(cx);
    v.update(cx, |vs, _| {
        vs.session.ring_out(channel, others);
    });
    join(state, channel, cx);
}

/// Dev builds: `voice-speak <user id> on|off`: this person is drawn as
/// speaking, on this computer only and without any microphone.
pub fn dev_speak(rest: &str, cx: &mut App) {
    let Some((who, on)) = rest.split_once(' ') else {
        return;
    };
    entity(cx).update(cx, |vs, cx| {
        if on == "on" {
            vs.session.speaking.insert(who.to_owned());
        } else {
            vs.session.speaking.remove(who);
        }
        cx.notify();
    });
}

/// Dev builds: `voice-go <name> [join]` opens the first channel called
/// `name` (in any server) and, with `join`, joins its call: the lanes have
/// no channel ids at hand.
pub fn dev_go(state: &Entity<AppState>, rest: &str, cx: &mut App) {
    let mut it = rest.split_whitespace();
    let name = it.next().unwrap_or_default().to_owned();
    let join_too = it.next() == Some("join");
    let found = state
        .read(cx)
        .store
        .channels
        .iter()
        .find_map(|(id, c)| match c {
            v0::Channel::TextChannel {
                name: n, server, ..
            } if *n == name => Some((server.clone(), id.clone())),
            _ => None,
        });
    let Some((server, channel)) = found else {
        log::warn!("voice-go: no channel named {name}");
        return;
    };
    state.update(cx, |s, cx| {
        s.navigate(
            crate::state::Route::Channel {
                server,
                channel: channel.clone(),
            },
            cx,
        )
    });
    if join_too {
        join(state, &channel, cx);
    }
}

/// (lane e2ee) The chat of the call moved to a new epoch: the call's key changes (0029)
pub fn e2ee_call_key(
    channel: &str,
    epoch: u64,
    key: zrzur_cache::Zeroizing<Vec<u8>>,
    cx: &mut App,
) {
    let Some(v) = get(cx) else { return };
    let vs = v.read(cx);
    if vs.channel.as_deref() != Some(channel) {
        return;
    }
    if let Some(call) = vs.session.voice.call() {
        call.set_call_key(key.to_vec(), epoch);
    }
}

#[cfg(test)]
mod tests {
    use super::ring_wants_attention;

    #[test]
    fn a_call_ends_with_its_room() {
        use zrzur_core::types::EventV1;
        let mut store = zrzur_core::store::Store::default();
        for id in ["R", "OTHER"] {
            let room = serde_json::json!({"channel_type": "TextChannel", "_id": id, "server": "S", "name": id, "voice": {}});
            store
                .channels
                .insert(id.into(), serde_json::from_value(room).unwrap());
        }
        assert!(!super::room_lost(Some("R"), &store));
        store.apply(EventV1::ChannelDelete { id: "OTHER".into() });
        assert!(!super::room_lost(Some("R"), &store), "another room");
        store.apply(EventV1::ChannelDelete { id: "R".into() });
        assert!(super::room_lost(Some("R"), &store));
        assert!(!super::room_lost(None, &store), "no call");
    }

    #[test]
    fn a_test_start_is_muted_and_deafened() {
        let mut v = zrzur_voice::Voice::new(Default::default());
        super::hush(&mut v);
        assert!(v.muted() && v.deafened());
        // opened in the last call, the next one is quiet again
        v.set_muted(false);
        assert!(!v.muted() && !v.deafened());
        super::hush(&mut v);
        assert!(v.muted() && v.deafened());
    }

    /// (fixU) a ringing call's toast and flash: only with notifications on,
    /// not on Do Not Disturb, and only when the window is not in front
    #[test]
    fn a_ring_asks_for_attention_only_from_the_background() {
        assert!(ring_wants_attention(true, false, false));
        assert!(!ring_wants_attention(true, false, true));
        assert!(!ring_wants_attention(true, true, false));
        assert!(!ring_wants_attention(false, false, false));
    }

    /// (fixU) every call error in the person's language, never raw
    #[test]
    fn call_errors_are_never_raw() {
        let raw = [
            "CannotJoinCall (403)",
            "network: dns error",
            "HTTP 502: <html>",
            "engine: signal failure",
            "CameraFailed",
            "MoveFailed",
        ];
        for e in raw {
            let shown = super::error_text(e);
            assert!(
                !shown.is_empty()
                    && shown != e
                    && !shown.contains("HTTP")
                    && !shown.contains("network:"),
                "{e} -> {shown}"
            );
        }
    }
}

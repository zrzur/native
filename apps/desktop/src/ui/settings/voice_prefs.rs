//! (lane setx) The parts of the web's `Voice` store (`state/stores/
//! Voice.ts`) that the native `zrzur_voice::Settings` (`voice.json`) does
//! not hold yet: the camera, its background, screen share defaults, keys in
//! games and the input sensitivity. Saved on this device in
//! `<data dir>/state/voiceMedia.json`, same names and defaults as the web.
//!
//! Read with [`get`]; the screen share picker and the camera button can
//! take their defaults from here (see the wiring notes of lane setx).

use std::collections::BTreeMap;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// `DEFAULT_THRESHOLD_DB`, `THRESHOLD_MIN_DB`, `THRESHOLD_MAX_DB`
pub const DEFAULT_THRESHOLD_DB: f32 = -50.;
pub const THRESHOLD_MIN_DB: f32 = -80.;
pub const THRESHOLD_MAX_DB: f32 = 0.;
/// `RELEASE_DELAYS`, `DEFAULT_RELEASE_DELAY`
pub const RELEASE_DELAYS: [u32; 7] = [0, 100, 200, 300, 500, 1000, 2000];
pub const DEFAULT_RELEASE_DELAY: u32 = 200;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VoicePrefs {
    /// the camera's name (empty: the first)
    pub preferred_video_device: String,
    /// off / blur / image
    pub camera_background: String,
    /// dusk / raspberry / aurora / studio
    pub camera_background_image: String,
    /// "720p30", "1080p60" …
    pub screen_share_quality: String,
    /// detail / motion
    pub screen_share_content: String,
    pub screen_share_quality_ask: bool,
    pub screen_share_audio: bool,
    pub game_keys: bool,
    /// action (talk, mute, toggleMute, toggleDeafen) → "Ctrl+KeyV"
    pub game_binds: BTreeMap<String, String>,
    pub ptt_release_delay: u32,
    pub input_sensitivity_auto: bool,
    pub input_threshold: f32,
    /// voice (voice activity) / ptt (push to talk)
    pub input_mode: String,
}

impl Default for VoicePrefs {
    fn default() -> Self {
        Self {
            preferred_video_device: String::new(),
            camera_background: "off".into(),
            camera_background_image: String::new(),
            screen_share_quality: "720p30".into(),
            screen_share_content: "motion".into(),
            screen_share_quality_ask: true,
            // off until chosen (K35; the web's default is on)
            screen_share_audio: false,
            game_keys: false,
            game_binds: BTreeMap::new(),
            ptt_release_delay: DEFAULT_RELEASE_DELAY,
            input_sensitivity_auto: true,
            input_threshold: DEFAULT_THRESHOLD_DB,
            input_mode: "voice".into(),
        }
    }
}

fn file() -> std::path::PathBuf {
    crate::session::data_dir()
        .join("state")
        .join("voiceMedia.json")
}

static PREFS: Mutex<Option<VoicePrefs>> = Mutex::new(None);

/// The saved choices (read once from disk). The four screen share ones
/// live in the picker's own file (`voice_dialogs::screen_share_saved`), so
/// the picker and the share take them from there.
pub fn get() -> VoicePrefs {
    let mut p = cached();
    let ss = crate::ui::modals::voice_dialogs::screen_share_saved();
    p.screen_share_quality = ss.quality;
    p.screen_share_content = match ss.content {
        crate::ui::modals::voice_dialogs::ScreenShareContent::Detail => "detail".into(),
        crate::ui::modals::voice_dialogs::ScreenShareContent::Motion => "motion".into(),
    };
    p.screen_share_quality_ask = ss.ask;
    p.screen_share_audio = ss.audio;
    p
}

fn cached() -> VoicePrefs {
    PREFS
        .lock()
        .get_or_insert_with(|| {
            let mut p: VoicePrefs = std::fs::read(file())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            p.input_threshold = p.input_threshold.clamp(THRESHOLD_MIN_DB, THRESHOLD_MAX_DB);
            if !RELEASE_DELAYS.contains(&p.ptt_release_delay) && p.ptt_release_delay > 2000 {
                p.ptt_release_delay = DEFAULT_RELEASE_DELAY;
            }
            p
        })
        .clone()
}

/// Change and save.
pub fn update(f: impl FnOnce(&mut VoicePrefs)) {
    let mut p = get();
    f(&mut p);
    // (0058) the sleeping voice check applies a changed choice
    super::voice_live::wake();
    let mut ss = crate::ui::modals::voice_dialogs::screen_share_saved();
    ss.quality = p.screen_share_quality.clone();
    ss.content = if p.screen_share_content == "detail" {
        crate::ui::modals::voice_dialogs::ScreenShareContent::Detail
    } else {
        crate::ui::modals::voice_dialogs::ScreenShareContent::Motion
    };
    ss.ask = p.screen_share_quality_ask;
    ss.audio = p.screen_share_audio;
    crate::ui::modals::voice_dialogs::save_screen_share(&ss);
    if let Ok(json) = serde_json::to_vec_pretty(&p) {
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, json);
    }
    *PREFS.lock() = Some(p);
}

/// A quality's store name ("1080p60"; 4K is "2160p60").
pub fn quality_name(l: zrzur_voice::screen::Limit) -> String {
    format!("{}p{}", l.height, l.fps)
}

/// `resolveQuality`: the saved quality if offered, else the nearest one
/// below it, else the lowest offered. `offered` is best first.
pub fn resolve_quality(
    offered: &[zrzur_voice::screen::Limit],
    saved: &str,
) -> Option<zrzur_voice::screen::Limit> {
    if let Some(q) = offered.iter().find(|q| quality_name(**q) == saved) {
        return Some(*q);
    }
    let (h, fps) = saved
        .split_once('p')
        .map(|(h, f)| {
            (
                h.parse::<u32>().unwrap_or(720),
                f.parse::<u32>().unwrap_or(30),
            )
        })
        .unwrap_or((720, 30));
    offered
        .iter()
        .find(|q| q.height < h || (q.height == h && q.fps <= fps))
        .copied()
        .or_else(|| offered.last().copied())
}

/// The saved share content as the native picker's choice.
pub fn content() -> zrzur_voice::screen::Content {
    if get().screen_share_content == "detail" {
        zrzur_voice::screen::Content::Detail
    } else {
        zrzur_voice::screen::Content::Motion
    }
}

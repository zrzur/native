//! Soundboard, ported from the web's `pages.tsx` `SoundboardPage`,
//! `soundboard/SoundboardList.tsx` (upload a short sound, listen to it,
//! remove it) and `soundboard/soundFile.ts` (type, size and length checks).
//!
//! Routes (`stoat.js/src/solid/voiceExtras.ts`): `GET /servers/:id/soundboard`
//! (`{ sounds, limit }`), `PUT /servers/:id/soundboard/:file` (upload tag
//! `sounds`), `DELETE /servers/:id/soundboard/:sound`.
//!
//! The length of a picked file is read from its headers here (WAV, Ogg
//! Vorbis / Opus, MP3 frames) where the web decodes it. Listening plays the
//! sound on this device through the app's own sound player
//! (`zrzur_voice::sound::decode` and `play`), as the web's own player does.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde::Deserialize;
use serde_json::json;
use zrzur_i18n::{t, t_args};

use super::emoji::danger_tool;
use super::layout::{Need, anchor, field, missing, page_stack, upload_limit};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, section, text};
use crate::ui::{api_call, colors};

/// Longest sound a soundboard takes, in milliseconds (`SOUND_MAX_MS`)
pub const SOUND_MAX_MS: u64 = 5_200;
/// Size limit when the server names none (`SOUND_DEFAULT_BYTES`)
pub const SOUND_DEFAULT_BYTES: u64 = 512_000;

/// One sound (`SoundboardSound`)
#[derive(Clone, Debug, Deserialize)]
pub struct Sound {
    #[serde(rename = "_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default = "full_volume")]
    pub volume: f64,
}

fn full_volume() -> f64 {
    100.
}

#[derive(Deserialize)]
struct Board {
    sounds: Vec<Sound>,
    #[serde(default)]
    limit: u64,
}

/// What is wrong with a picked file (`SoundProblem`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundProblem {
    Type,
    Size,
    Length,
    Unreadable,
}

/// `checkSound`: its type, size and length.
pub fn check_sound(name: &str, bytes: &[u8], max_bytes: u64) -> Result<u64, SoundProblem> {
    let lower = name.to_lowercase();
    if !(lower.ends_with(".mp3") || lower.ends_with(".ogg") || lower.ends_with(".wav")) {
        return Err(SoundProblem::Type);
    }
    if bytes.len() as u64 > max_bytes {
        return Err(SoundProblem::Size);
    }
    let ms = sound_length_ms(bytes).ok_or(SoundProblem::Unreadable)?;
    if ms == 0 {
        return Err(SoundProblem::Unreadable);
    }
    if ms > SOUND_MAX_MS {
        return Err(SoundProblem::Length);
    }
    Ok(ms)
}

/// The length of a WAV, Ogg (Vorbis or Opus) or MP3 file, from its headers.
pub fn sound_length_ms(bytes: &[u8]) -> Option<u64> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return wav_length_ms(bytes);
    }
    if bytes.starts_with(b"OggS") {
        return ogg_length_ms(bytes);
    }
    mp3_length_ms(bytes)
}

fn wav_length_ms(bytes: &[u8]) -> Option<u64> {
    let mut at = 12;
    let mut byte_rate = 0u64;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        if id == b"fmt " && at + 20 <= bytes.len() {
            byte_rate = u32::from_le_bytes(bytes[at + 16..at + 20].try_into().ok()?) as u64;
        } else if id == b"data" {
            if byte_rate == 0 {
                return None;
            }
            let len = len.min(bytes.len() - (at + 8)) as u64;
            return Some(len * 1000 / byte_rate);
        }
        at += 8 + len + (len & 1);
    }
    None
}

fn ogg_length_ms(bytes: &[u8]) -> Option<u64> {
    // the first page carries the codec's head
    let segments = *bytes.get(26)? as usize;
    let head = 27 + segments;
    let packet = bytes.get(head..)?;
    let (rate, skip) = if packet.starts_with(b"\x01vorbis") {
        (
            u32::from_le_bytes(packet.get(12..16)?.try_into().ok()?) as u64,
            0u64,
        )
    } else if packet.starts_with(b"OpusHead") {
        (
            48_000,
            u16::from_le_bytes(packet.get(10..12)?.try_into().ok()?) as u64,
        )
    } else {
        return None;
    };
    if rate == 0 {
        return None;
    }
    // the last page's granule position is the number of samples
    let last = bytes.windows(4).rposition(|w| w == b"OggS")?;
    let granule = u64::from_le_bytes(bytes.get(last + 6..last + 14)?.try_into().ok()?);
    if granule == u64::MAX {
        return None;
    }
    Some(granule.saturating_sub(skip) * 1000 / rate)
}

fn mp3_length_ms(bytes: &[u8]) -> Option<u64> {
    let mut at = 0usize;
    if bytes.len() >= 10 && &bytes[0..3] == b"ID3" {
        let size = bytes[6..10]
            .iter()
            .fold(0usize, |acc, b| (acc << 7) | (*b as usize & 0x7f));
        at = 10 + size;
    }
    const RATES: [[u32; 3]; 3] = [
        [44_100, 48_000, 32_000],
        [22_050, 24_000, 16_000],
        [11_025, 12_000, 8_000],
    ];
    const V1: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let (mut samples, mut rate, mut frames) = (0u64, 0u32, 0u32);
    while at + 4 <= bytes.len() {
        let h = &bytes[at..at + 4];
        if h[0] != 0xFF || h[1] & 0xE0 != 0xE0 {
            if frames > 0 {
                break;
            }
            at += 1;
            continue;
        }
        let version = (h[1] >> 3) & 3; // 3: MPEG 1, 2: MPEG 2, 0: MPEG 2.5
        let layer = (h[1] >> 1) & 3; // 1: layer III
        let bitrate = (h[2] >> 4) as usize;
        let rate_index = ((h[2] >> 2) & 3) as usize;
        let padding = ((h[2] >> 1) & 1) as u32;
        if version == 1 || layer != 1 || bitrate == 0 || bitrate == 15 || rate_index == 3 {
            if frames > 0 {
                break;
            }
            at += 1;
            continue;
        }
        let row = match version {
            3 => 0,
            2 => 1,
            _ => 2,
        };
        let sr = RATES[row][rate_index];
        let kbps = if version == 3 {
            V1[bitrate]
        } else {
            V2[bitrate]
        };
        let (per_frame, len) = if version == 3 {
            (1152u64, 144_000 * kbps / sr + padding)
        } else {
            (576u64, 72_000 * kbps / sr + padding)
        };
        if len < 4 {
            break;
        }
        samples += per_frame;
        rate = sr;
        frames += 1;
        at += len as usize;
    }
    (frames > 0 && rate > 0).then(|| samples * 1000 / rate as u64)
}

/// `nameFromFile`: "air-horn.mp3" → "air horn"
pub fn name_from_file(file: &str) -> String {
    let stem = match file.rfind('.') {
        Some(i)
            if file[i + 1..].chars().all(|c| c.is_ascii_alphanumeric()) && i + 1 < file.len() =>
        {
            &file[..i]
        }
        _ => file,
    };
    let mut out = String::new();
    let mut gap = false;
    for c in stem.chars() {
        if c == '-' || c == '_' {
            gap = true;
        } else {
            if gap {
                out.push(' ');
                gap = false;
            }
            out.push(c);
        }
    }
    if gap {
        out.push(' ');
    }
    out.trim().chars().take(32).collect()
}

fn is_pictographic(c: char) -> bool {
    let u = c as u32;
    matches!(u,
        0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x2199 | 0x21A9..=0x21AA | 0x231A..=0x231B
        | 0x2328 | 0x23CF | 0x23E9..=0x23F3 | 0x23F8..=0x23FA | 0x24C2 | 0x25AA..=0x25AB | 0x25B6 | 0x25C0
        | 0x25FB..=0x25FE | 0x2600..=0x27BF | 0x2934..=0x2935 | 0x2B05..=0x2B07 | 0x2B1B..=0x2B1C | 0x2B50
        | 0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1F1E5 | 0x1F200..=0x1F3FA | 0x1F400..=0x1FAFF)
}

/// `isOneEmoji`: one emoji, with its skin tone or joined parts.
pub fn is_one_emoji(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    let Some(first) = chars.next() else {
        return false;
    };
    if !is_pictographic(first) {
        return false;
    }
    while let Some(c) = chars.next() {
        match c as u32 {
            0xFE0F | 0x1F3FB..=0x1F3FF => {}
            0x200D => match chars.next() {
                Some(n) if is_pictographic(n) => {
                    if chars.peek() == Some(&'\u{FE0F}') {
                        chars.next();
                    }
                }
                _ => return false,
            },
            _ => return false,
        }
    }
    true
}

fn sound_mime(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else if lower.ends_with(".ogg") {
        "audio/ogg"
    } else {
        "audio/wav"
    }
}

/// A number in the page language's digits (`Intl.NumberFormat`).
fn number(v: f64) -> String {
    zrzur_i18n::current().format_number(v)
}

/// An inline "Remove · Cancel" pair (`Confirm` / `Row` in the web).
pub fn remove_confirm(
    p: &crate::theme::Palette,
    id: &str,
    on_remove: impl Fn(&mut Window, &mut gpui::App) + 'static,
    on_cancel: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> gpui::Div {
    hrow()
        .flex_none()
        .gap(px(6.))
        .items_center()
        .child(
            parts::button(
                p,
                SharedString::from(format!("{id}-confirm")),
                t("Remove").into_owned(),
                Variant::Danger,
            )
            .on_click(move |_, w, cx| on_remove(w, cx)),
        )
        .child(
            parts::button(
                p,
                SharedString::from(format!("{id}-cancel")),
                t("Cancel").into_owned(),
                Variant::Text,
            )
            .on_click(move |_, w, cx| on_cancel(w, cx)),
        )
}

pub struct SoundboardPage {
    state: Entity<AppState>,
    server: String,
    loading: bool,
    sounds: Vec<Sound>,
    limit: u64,
    name: Entity<InputState>,
    emoji: Entity<InputState>,
    file: Option<PathBuf>,
    duration_ms: Option<u64>,
    busy: bool,
    error: Option<String>,
    confirming: Option<String>,
    /// The sound playing on this device (stops when dropped).
    player: Option<zrzur_voice::sound::Sound>,
    clear_fields: bool,
}

impl SoundboardPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let emoji = cx.new(|cx| InputState::new(window, cx));
        for input in [&name, &emoji] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        // debug: `sound-file <path>`, `sound-name <text>`, `sound-emoji <e>`,
        // `sound-add`, `sound-listen` / `sound-remove` (the first sound)
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "sound-file" => this.picked(PathBuf::from(cmd.arg.trim()), window, cx),
                        "sound-name" => {
                            let v = cmd.arg.clone();
                            this.name.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "sound-emoji" => {
                            let v = cmd.arg.clone();
                            this.emoji.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "sound-add" => this.add(cx),
                        "sound-listen" => {
                            if let Some(s) = this.sounds.first().cloned() {
                                this.listen(&s.id, s.volume, cx);
                            }
                        }
                        "sound-remove" => {
                            if let Some(s) = this.sounds.first().cloned() {
                                this.remove(s.id, cx);
                            }
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut page = Self {
            state,
            server,
            loading: true,
            sounds: vec![],
            limit: 0,
            name,
            emoji,
            file: None,
            duration_ms: None,
            busy: false,
            error: None,
            confirming: None,
            player: None,
            clear_fields: false,
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let path = format!("/servers/{}/soundboard", zrzur_core::api::seg(&self.server));
        api_call(
            &self.state,
            cx,
            move |api| async move { api.get::<Board>(&path).await },
            |this: &mut Self, r, cx| {
                this.loading = false;
                match r {
                    Ok(board) => {
                        this.sounds = board.sounds;
                        this.limit = board.limit;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn max_bytes(&self, cx: &gpui::App) -> u64 {
        match upload_limit(self.state.read(cx), "sounds") {
            0 => SOUND_DEFAULT_BYTES,
            n => n,
        }
    }

    fn is_full(&self) -> bool {
        self.limit > 0 && self.sounds.len() as u64 >= self.limit
    }

    fn problem_text(&self, problem: SoundProblem, cx: &gpui::App) -> String {
        match problem {
            SoundProblem::Type => t("Pick an MP3, OGG or WAV file.").into_owned(),
            SoundProblem::Size => t_args(
                "This file is too big. Sounds can be up to {0} KB.",
                &[(
                    "0",
                    ((self.max_bytes(cx) as f64 / 1000.).round() as i64).into(),
                )],
            ),
            SoundProblem::Length => t_args(
                "This sound is too long. Sounds can be up to {0} seconds.",
                &[("0", number(SOUND_MAX_MS as f64 / 1000.).into())],
            ),
            SoundProblem::Unreadable => t("This file can't be played as a sound.").into_owned(),
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose a sound").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.picked(path, window, cx));
            }
        })
        .detach();
    }

    /// `pick(file)`: check it, keep it, and name it after the file.
    fn picked(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.file = None;
        self.duration_ms = None;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let checked = match std::fs::read(&path) {
            Ok(bytes) => check_sound(&file_name, &bytes, self.max_bytes(cx)),
            Err(_) => Err(SoundProblem::Unreadable),
        };
        match checked {
            Ok(ms) => {
                self.file = Some(path);
                self.duration_ms = Some(ms);
                if self.name.read(cx).value().is_empty() {
                    let v = name_from_file(&file_name);
                    self.name.update(cx, |i, cx| i.set_value(v, window, cx));
                }
            }
            Err(problem) => self.error = Some(self.problem_text(problem, cx)),
        }
        cx.notify();
    }

    fn emoji_valid(&self, cx: &gpui::App) -> bool {
        let e = self.emoji.read(cx).value().trim().to_owned();
        e.is_empty() || is_one_emoji(&e)
    }

    fn can_add(&self, cx: &gpui::App) -> bool {
        self.emoji_valid(cx)
            && self.file.is_some()
            && self.duration_ms.is_some()
            && !self.name.read(cx).value().trim().is_empty()
            && !self.busy
            && !self.is_full()
    }

    /// `add()`: upload to `sounds`, then `PUT /servers/:id/soundboard/:file`.
    fn add(&mut self, cx: &mut Context<Self>) {
        if !self.can_add(cx) {
            return;
        }
        let (Some(path), Some(duration)) = (self.file.clone(), self.duration_ms) else {
            return;
        };
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let name = self.name.read(cx).value().trim().to_owned();
        let emoji = self.emoji.read(cx).value().trim().to_owned();
        let server = self.server.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let bytes = std::fs::read(&path)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                let filename = file_name_of(&path, "sound.mp3");
                let id = api
                    .upload(&base, "sounds", &filename, &bytes, sound_mime(&filename))
                    .await?;
                let mut body = json!({ "name": name, "duration_ms": duration });
                if !emoji.is_empty() {
                    body["emoji"] = emoji.into();
                }
                let route = format!(
                    "/servers/{}/soundboard/{}",
                    zrzur_core::api::seg(&server),
                    zrzur_core::api::seg(&id)
                );
                api.put::<Sound>(&route, &body).await
            },
            |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(sound) => {
                        this.sounds.retain(|s| s.id != sound.id);
                        this.sounds.push(sound);
                        this.file = None;
                        this.duration_ms = None;
                        this.clear_fields = true;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `listen(id, volume)`: plays on this device only.
    fn listen(&mut self, id: &str, volume: f64, cx: &mut Context<Self>) {
        let Some(base) = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
        else {
            return;
        };
        let url = format!("{}/sounds/{}/original", base.trim_end_matches('/'), id);
        let output = crate::voice::get(cx)
            .map(|v| v.read(cx).settings().output.clone())
            .unwrap_or_default();
        let gain = (volume.clamp(0., 100.) / 100.) as f32;
        let unreadable = t("This file can't be played as a sound.").into_owned();
        cx.spawn(async move |this, cx| {
            let bytes = crate::runtime::run(async move {
                let res = reqwest::get(&url).await.map_err(|e| e.to_string())?;
                res.bytes()
                    .await
                    .map(|b| b.to_vec())
                    .map_err(|e| e.to_string())
            })
            .await;
            let clip = match bytes {
                Ok(Ok(b)) => zrzur_voice::sound::decode(b).ok(),
                _ => None,
            };
            let _ = this.update(cx, |this, cx| {
                match clip {
                    Some(clip) => {
                        this.player = Some(zrzur_voice::sound::play(
                            Arc::new(clip),
                            &output,
                            gain,
                            false,
                        ))
                    }
                    None => this.error = Some(unreadable),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `remove(id)`: `DELETE /servers/:id/soundboard/:sound`.
    fn remove(&mut self, id: String, cx: &mut Context<Self>) {
        self.confirming = None;
        self.error = None;
        let route = format!(
            "/servers/{}/soundboard/{}",
            zrzur_core::api::seg(&self.server),
            zrzur_core::api::seg(&id)
        );
        api_call(
            &self.state,
            cx,
            move |api| async move { api.delete(&route).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(()) => this.sounds.retain(|s| s.id != id),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

fn file_name_of(path: &Path, fallback: &str) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| fallback.into())
}

/// The 13/18 hint under an upload form, red when it is an error.
pub fn hint(p: &crate::theme::Palette, s: impl Into<SharedString>, error: bool) -> gpui::Div {
    super::layout::start(text(
        s,
        13.,
        18.,
        FontWeight::NORMAL,
        if error { p.error } else { p.fg_muted },
    ))
}

/// `Empty`: a 14px muted line in a section (16/20 padding).
pub fn empty_line(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    super::layout::start(
        text(s, 14., 20., FontWeight::NORMAL, p.fg_muted)
            .py(px(16.))
            .px(px(20.)),
    )
}

impl Render for SoundboardPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.clear_fields {
            self.clear_fields = false;
            self.name.update(cx, |i, cx| i.set_value("", window, cx));
            self.emoji.update(cx, |i, cx| i.set_value("", window, cx));
        }
        let p = colors(cx);
        let needs = missing(self.state.read(cx), &self.server, Need::ManageSoundboard);
        let max_kb = ((self.max_bytes(cx) as f64) / 1000.).round() as i64;
        let max_seconds = number(SOUND_MAX_MS as f64 / 1000.);
        let full = self.is_full();
        let can_add = self.can_add(cx);
        let emoji_valid = self.emoji_valid(cx);

        // [Choose a sound]
        // [Name ...................] [Emoji] [Add sound]
        // hint or error
        let choose_disabled = full || self.busy;
        let choose = parts::button(&p, "sound-choose", "", Variant::Tonal)
            .h(px(36.))
            .px(px(16.))
            .max_w_full()
            .child(Icon::new(L::Upload).size(px(18.)))
            .child(match &self.file {
                Some(path) => div()
                    .max_w(px(160.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(file_name_of(path, "")),
                None => div().child(t("Choose a sound").into_owned()),
            })
            .when(choose_disabled, |d| d.opacity(0.5))
            .when(!choose_disabled, |d| {
                d.on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
            });
        let add_label = if self.busy {
            t("Uploading…")
        } else {
            t("Add sound")
        };
        let add = parts::button(&p, "sound-add", add_label.into_owned(), Variant::Filled)
            .h(px(44.))
            .px(px(20.))
            .when(!can_add, |d| d.opacity(0.5))
            .when(can_add, |d| {
                d.on_click(cx.listener(|this, _, _, cx| this.add(cx)))
            });
        let hint_line = match &self.error {
            Some(e) => hint(&p, e.clone(), true),
            None if full => hint(
                &p,
                t("The soundboard is full. Remove a sound, or add Wings to the server for more.")
                    .into_owned(),
                false,
            ),
            None if !emoji_valid => hint(&p, t("Use a single emoji.").into_owned(), false),
            None => hint(
                &p,
                t_args(
                    "An MP3, OGG or WAV file of up to {0} KB, then a name.",
                    &[("0", max_kb.into())],
                ),
                false,
            ),
        };
        let upload = v_flex()
            .w_full()
            .gap(px(12.))
            .py(px(16.))
            .px(px(20.))
            .child(hrow().w_full().child(choose))
            .child(
                hrow()
                    .w_full()
                    .items_end()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(field(
                        &p,
                        "sound-name",
                        Some(t("Name").into_owned().into()),
                        &self.name,
                        Some(32),
                        window,
                        cx,
                    )))
                    .child(div().flex_none().w(px(120.)).child(field(
                        &p,
                        "sound-emoji",
                        Some(t("Emoji (optional)").into_owned().into()),
                        &self.emoji,
                        None,
                        window,
                        cx,
                    )))
                    .child(add),
            )
            .child(hint_line);
        let description = if self.limit > 0 {
            t_args(
                "{0} of {1} sounds left. Up to {2} seconds each.",
                &[
                    (
                        "0",
                        (self.limit.saturating_sub(self.sounds.len() as u64) as i64).into(),
                    ),
                    ("1", (self.limit as i64).into()),
                    ("2", max_seconds.into()),
                ],
            )
        } else {
            t("Short sounds members play in voice calls.").into_owned()
        };
        let add_section = section(t("Add a sound").into_owned())
            .description(description)
            .child(upload)
            .render(&p);

        let mut list = section(t("Sounds").into_owned());
        if self.loading {
            list = list.child(empty_line(&p, t("Loading…").into_owned()));
        } else if self.sounds.is_empty() {
            list = list.child(empty_line(&p, t("No sounds yet.").into_owned()));
        } else {
            for sound in &self.sounds {
                let glyph = div()
                    .w(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(18.))
                    .line_height(px(20.))
                    .child(match &sound.emoji {
                        Some(e) if !e.is_empty() => div().child(e.clone()).into_any_element(),
                        _ => Icon::new(L::Music).size(px(20.)).into_any_element(),
                    });
                let seconds = number((sound.duration_ms as f64 / 100.).round() / 10.);
                let sid = sound.id.clone();
                let control = if self.confirming.as_deref() == Some(sound.id.as_str()) {
                    let (a, entity) = (sid.clone(), cx.entity().downgrade());
                    let e2 = entity.clone();
                    remove_confirm(
                        &p,
                        &format!("sound-remove-{sid}"),
                        move |_, cx| {
                            let a = a.clone();
                            let _ = entity.update(cx, |this, cx| this.remove(a, cx));
                        },
                        move |_, cx| {
                            let _ = e2.update(cx, |this, cx| {
                                this.confirming = None;
                                cx.notify();
                            });
                        },
                    )
                    .into_any_element()
                } else {
                    let (a, b, volume) = (sid.clone(), sid.clone(), sound.volume);
                    let name = sound.name.clone();
                    hrow()
                        .flex_none()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            parts::toolbar_button(
                                &p,
                                SharedString::from(format!("sound-listen-{sid}")),
                                L::Volume2,
                                18.,
                            )
                            .tooltip(move |w, cx| {
                                crate::ui::kit::tooltip::tooltip(t_args(
                                    "Listen to {0}",
                                    &[("0", name.clone().into())],
                                ))(w, cx)
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.listen(&a, volume, cx)),
                            ),
                        )
                        .child(
                            danger_tool(
                                &p,
                                SharedString::from(format!("sound-remove-{sid}")),
                                L::Trash,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.confirming = Some(b.clone());
                                    cx.notify();
                                },
                            )),
                        )
                        .into_any_element()
                };
                list = list.row(
                    parts::row(
                        SharedString::from(format!("sound-{sid}")),
                        sound.name.clone(),
                    )
                    .icon_el(glyph)
                    .description(t_args("{0} s", &[("0", seconds.into())]))
                    .control(control),
                );
            }
        }

        page_stack().child(anchor(
            &p,
            "soundboard",
            None,
            None,
            needs,
            v_flex()
                .w_full()
                .gap(px(24.))
                .child(add_section)
                .child(list.render(&p)),
        ))
    }
}

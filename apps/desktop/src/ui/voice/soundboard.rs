//! The soundboard (the web's `soundboard/SoundboardPicker.tsx`): the
//! server's sounds as tiles in a small card over the call's controls; press
//! one and everyone in the call hears it (`POST /channels/:id/soundboard/
//! :sound`). Two rows first, "See all" for the rest. The list is fetched
//! once per server (`GET /servers/:id/soundboard`) and kept current by the
//! socket's soundboard events.
//!
//! Playback (`rtc/soundboardPlayer.ts`): a sound someone played in your
//! call plays on this device, at its own volume times yours, or not at all
//! (soundboard muted, or deafened). Each file is fetched and decoded once
//! (mp3, ogg, wav; at most 5.2 s), kept in memory up to 16 MB, least
//! recently used dropped first; at most three overlap.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui::StyledImage as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde::Deserialize;
use serde::Serialize;
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_voice::sound::{self, Clip};

use super::{icon, tok};
use crate::state::AppState;
use crate::voice;

/// Tiles shown before "See all": two rows of three
pub const SOUNDBOARD_FIRST: usize = 6;

/// A sound of a server's soundboard
pub type Sound = v0::SoundboardSound;

#[derive(Deserialize)]
struct List {
    sounds: Vec<Sound>,
}

#[derive(Clone)]
enum Board {
    Loading,
    Failed(String),
    Ready(Vec<Sound>),
}

#[derive(Default)]
struct Ui {
    boards: HashMap<String, Board>,
    all: bool,
    playing: Option<String>,
    error: Option<String>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

/// Redraw the call (the card lives in the voice state's views)
fn refresh(cx: &mut App) {
    if let Some(v) = voice::get(cx) {
        v.update(cx, |_, cx| cx.notify());
    }
}

fn server_of(state: &AppState, channel: &str) -> Option<String> {
    match state.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

thread_local! {
    /// when a press outside closed the card: on its own button, the same
    /// press does not open it again
    static CLOSED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Open or close the card; the first open loads the server's sounds
pub fn toggle(state: &Entity<AppState>, cx: &mut App) {
    if CLOSED
        .take()
        .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(400))
    {
        return;
    }
    let open = voice::get(cx).is_some_and(|v| v.read(cx).soundboard_open);
    voice::set_soundboard_open(!open, cx);
    if open {
        return;
    }
    let channel = voice::current_channel(cx).unwrap_or_default();
    let s = state.read(cx);
    let (Some(server), Some(api)) = (server_of(s, &channel), s.api.clone()) else {
        return;
    };
    load_board(server, api, cx);
}

/// Fetch a server's sounds once
fn load_board(server: String, api: zrzur_core::Api, cx: &mut App) {
    let loaded = UI.with(|u| {
        matches!(
            u.borrow().boards.get(&server),
            Some(Board::Ready(_)) | Some(Board::Loading)
        )
    });
    if loaded {
        return;
    }
    UI.with(|u| u.borrow_mut().boards.insert(server.clone(), Board::Loading));
    cx.spawn(async move |cx| {
        let id = server.clone();
        let r = crate::runtime::run(async move { api.soundboard_as::<List>(&id).await }).await;
        let board = match r {
            Ok(Ok(list)) => Board::Ready(list.sounds),
            Ok(Err(e)) => Board::Failed(e.to_string()),
            Err(e) => Board::Failed(e.to_string()),
        };
        UI.with(|u| u.borrow_mut().boards.insert(server, board));
        let _ = cx.update(|cx| {
            refresh(cx);
            play_waiting(cx);
        });
    })
    .detach();
}

/// The listener's soundboard choices on this device (`soundboardSettings.ts`)
#[derive(Clone, Copy, Serialize, serde::Deserialize)]
pub struct Choices {
    #[serde(default)]
    pub muted: bool,
    /// 0..1
    #[serde(default = "one")]
    pub volume: f32,
}

fn one() -> f32 {
    1.0
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            muted: false,
            volume: 1.0,
        }
    }
}

fn choices_path() -> std::path::PathBuf {
    crate::session::data_dir().join("soundboard.json")
}

/// The saved choices (anything unreadable is the default)
pub fn choices() -> Choices {
    CHOICES.with(|c| {
        *c.borrow_mut().get_or_insert_with(|| {
            let saved: Choices = std::fs::read(choices_path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            Choices {
                muted: saved.muted,
                volume: if saved.volume.is_finite() {
                    saved.volume.clamp(0., 1.)
                } else {
                    1.
                },
            }
        })
    })
}

/// Change and keep a choice (the voice settings' "Mute the soundboard" and
/// "Soundboard volume")
pub fn set_choices(next: Choices) {
    let next = Choices {
        muted: next.muted,
        volume: next.volume.clamp(0., 1.),
    };
    CHOICES.with(|c| *c.borrow_mut() = Some(next));
    let _ = std::fs::create_dir_all(crate::session::data_dir());
    if let Ok(json) = serde_json::to_vec(&next) {
        let _ = std::fs::write(choices_path(), json);
    }
}

/// Memory decoded sounds may take
const MAX_BYTES: usize = 16_000_000;
/// Sounds that may overlap; the oldest stops for a new one
const MAX_PLAYING: usize = 3;

#[derive(Default)]
struct Player {
    /// Decoded sounds, least recently used first
    clips: Vec<(String, Arc<Clip>)>,
    loading: std::collections::HashSet<String>,
    playing: VecDeque<sound::Sound>,
    /// Sounds played before the server's list was here: (channel, sound)
    waiting: Vec<(String, String)>,
    /// Where the files are
    files: Option<String>,
}

thread_local! {
    static CHOICES: RefCell<Option<Choices>> = const { RefCell::new(None) };
    static PLAYER: RefCell<Player> = RefCell::new(Player::default());
}

/// The gain a sound plays at: its own volume times the listener's
pub fn sound_gain(sound_volume: u8, listener: f32) -> f32 {
    (sound_volume.min(100) as f32 / 100.) * listener.clamp(0., 1.)
}

fn find_sound(id: &str) -> Option<Sound> {
    UI.with(|u| {
        u.borrow().boards.values().find_map(|b| match b {
            Board::Ready(list) => list.iter().find(|s| s.id == id).cloned(),
            _ => None,
        })
    })
}

/// Socket events for the soundboard; called by the app state for each
/// event with what it needs to fetch (state.rs)
pub fn on_gateway(event: &zrzur_core::types::EventV1, files: Option<String>, cx: &mut App) {
    use zrzur_core::types::EventV1;
    match event {
        EventV1::SoundboardPlay {
            channel_id,
            sound_id,
            ..
        } => {
            if files.is_some() {
                PLAYER.with(|p| p.borrow_mut().files = files);
            }
            played(channel_id, sound_id, cx);
        }
        EventV1::SoundboardSoundCreate(sound) | EventV1::SoundboardSoundUpdate(sound) => {
            UI.with(|u| {
                // only a list fetched already is kept current
                if let Some(Board::Ready(list)) = u.borrow_mut().boards.get_mut(&sound.server) {
                    match list.iter_mut().find(|s| s.id == sound.id) {
                        Some(known) => *known = sound.clone(),
                        None => list.push(sound.clone()),
                    }
                }
            });
            refresh(cx);
        }
        EventV1::SoundboardSoundDelete { id, server } => {
            UI.with(|u| {
                if let Some(Board::Ready(list)) = u.borrow_mut().boards.get_mut(server) {
                    list.retain(|s| s.id != *id);
                }
            });
            PLAYER.with(|p| p.borrow_mut().clips.retain(|(k, _)| k != id));
            refresh(cx);
        }
        // the stage's live state (stage.rs)
        _ => super::stage::on_gateway(event, cx),
    }
}

/// A sound someone played: on this device if you are in that call
fn played(channel: &str, sound_id: &str, cx: &mut App) {
    let Some(v) = voice::get(cx) else { return };
    let (here, deafened) = {
        let vs = v.read(cx);
        (
            vs.in_call(channel) && vs.phase == voice::Phase::Connected,
            vs.deafened(),
        )
    };
    if !here || deafened || choices().muted {
        return;
    }
    if find_sound(sound_id).is_some() {
        play_local(sound_id, cx);
    } else {
        // the list is still loading (fetched when the call started)
        PLAYER.with(|p| {
            p.borrow_mut()
                .waiting
                .push((channel.to_owned(), sound_id.to_owned()))
        });
    }
}

/// When a call in a server channel starts: fetch its soundboard so a
/// sound someone plays is known (voice::join)
pub fn preload(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let s = state.read(cx);
    let files = s.config.as_ref().and_then(|c| c.files_url());
    let (Some(server), Some(api)) = (server_of(s, channel), s.api.clone()) else {
        return;
    };
    PLAYER.with(|p| p.borrow_mut().files = files);
    load_board(server, api, cx);
}

/// Sounds that waited for their server's list
fn play_waiting(cx: &mut App) {
    let waiting = PLAYER.with(|p| std::mem::take(&mut p.borrow_mut().waiting));
    for (_, id) in waiting {
        if find_sound(&id).is_some() {
            play_local(&id, cx);
        }
    }
}

/// Play a sound of a known list, decoding it first if needed
fn play_local(id: &str, cx: &mut App) {
    let Some(sound) = find_sound(id) else { return };
    let gain = sound_gain(sound.volume, choices().volume);
    if gain <= 0. {
        return;
    }
    let output = voice::get(cx)
        .map(|v| v.read(cx).settings().output.clone())
        .unwrap_or_default();
    let cached = PLAYER.with(|p| {
        let mut p = p.borrow_mut();
        let at = p.clips.iter().position(|(k, _)| k == id)?;
        // most recently used goes last
        let entry = p.clips.remove(at);
        let clip = entry.1.clone();
        p.clips.push(entry);
        Some(clip)
    });
    if let Some(clip) = cached {
        start(clip, &output, gain);
        return;
    }
    let (files, busy) = PLAYER.with(|p| {
        let mut p = p.borrow_mut();
        let busy = !p.loading.insert(id.to_owned());
        (p.files.clone(), busy)
    });
    let Some(files) = files else { return };
    if busy {
        return;
    }
    let url = format!("{}/sounds/{}/original", files.trim_end_matches('/'), id);
    let key = id.to_owned();
    cx.spawn(async move |cx| {
        let bytes = crate::runtime::run(async move {
            // a soundboard file is small; refuse anything far too big
            // (secfix: also without a Content-Length; shared capped client)
            zrzur_core::net_policy::get_capped(&url, 4_000_000)
                .await
                .map_err(anyhow::Error::msg)
        })
        .await;
        let clip = match bytes {
            Ok(Ok(bytes)) => cx
                .background_executor()
                .spawn(async move { sound::decode(bytes) })
                .await
                .ok(),
            _ => None,
        };
        let _ = cx.update(|_| {
            PLAYER.with(|p| {
                let mut p = p.borrow_mut();
                p.loading.remove(&key);
                let Some(clip) = clip else { return };
                let clip = Arc::new(clip);
                p.clips.push((key.clone(), clip.clone()));
                // drop the least recently used until the cache fits again
                while p.clips.iter().map(|(_, c)| c.bytes()).sum::<usize>() > MAX_BYTES
                    && p.clips.len() > 1
                {
                    p.clips.remove(0);
                }
                drop(p);
                start(clip, &output, gain);
            });
        });
    })
    .detach();
}

fn start(clip: Arc<Clip>, output: &str, gain: f32) {
    let playing = sound::play(clip, output, gain, false);
    PLAYER.with(|p| {
        let mut p = p.borrow_mut();
        // finished ones go; the oldest stops for a new one past three
        p.playing.retain(|s| !s.ended());
        while p.playing.len() >= MAX_PLAYING {
            p.playing.pop_front();
        }
        p.playing.push_back(playing);
    });
}

/// Forget every decoded sound (sign out, or leaving the call)
pub fn forget_all() {
    PLAYER.with(|p| {
        let mut p = p.borrow_mut();
        p.clips.clear();
        p.playing.clear();
        p.waiting.clear();
    });
}

fn play(state: &Entity<AppState>, channel: &str, sound: &str, cx: &mut App) {
    if UI.with(|u| u.borrow().playing.is_some()) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.error = None;
        u.playing = Some(sound.to_owned());
    });
    refresh(cx);
    let (ch, id) = (channel.to_string(), sound.to_string());
    cx.spawn(async move |cx| {
        let r = crate::runtime::run(async move { api.play_sound(&ch, &id).await }).await;
        UI.with(|u| {
            let mut u = u.borrow_mut();
            u.playing = None;
            u.error = match r {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        });
        let _ = cx.update(refresh);
    })
    .detach();
}

/// (lane functest) the card just above the voice card in the side bar
/// (`AccountBar.tsx`: `SoundboardAbove` with `SoundboardPicker
/// placement="dock"`). Was: drawn only in a full-screen room, so the side
/// bar's Soundboard button lit up and showed nothing.
thread_local! {
    /// (lane buttons) a dialog is open in the window (set by the shell's render)
    static DIALOG_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// (lane buttons) The shell notes whether a dialog is open: the dock panel
/// is a deferred layer that would otherwise draw over the dialog's scrim
/// (the web's sits at z-index 20, under its modals).
pub fn note_dialog(open: bool) {
    DIALOG_OPEN.with(|d| d.set(open));
}

pub fn dock(state: &Entity<AppState>, cx: &App) -> Option<AnyElement> {
    if DIALOG_OPEN.with(|d| d.get()) {
        return None;
    }
    let v = voice::get(cx)?;
    let vs = v.read(cx);
    if !vs.soundboard_open || vs.fullscreen || crate::ui::screens::call_bar::screen_in_focus(vs) {
        return None;
    }
    let channel = vs.channel.clone()?;
    server_of(state.read(cx), &channel)?;
    let card = super::connection::card_bounds()?;
    let rtl = crate::ui::is_rtl();
    let at = gpui::point(
        if rtl {
            card.origin.x + card.size.width
        } else {
            card.origin.x
        },
        card.origin.y - px(8.),
    );
    let anchor = if rtl {
        gpui::Anchor::BottomRight
    } else {
        gpui::Anchor::BottomLeft
    };
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(at)
                .anchor(anchor)
                .position_mode(gpui::AnchoredPositionMode::Window)
                .child(
                    div()
                        .w(card.size.width)
                        .occlude()
                        // a press anywhere else closes it (Maher 2026-12-23)
                        .on_mouse_down_out(|_, _, cx| {
                            CLOSED.set(Some(std::time::Instant::now()));
                            voice::set_soundboard_open(false, cx);
                        })
                        .child(render_in(state, &channel, true, cx)),
                ),
        )
        .with_priority(3)
        .into_any_element(),
    )
}

/// The card over a game (the overlay), in the voice card's look; `None`
/// for a call outside a server
pub fn over_game(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    server_of(state.read(cx), channel)?;
    Some(render_in(state, channel, true, cx))
}

/// The call's room has a soundboard (a server's room)
pub fn has(state: &AppState, channel: &str) -> bool {
    server_of(state, channel).is_some()
}

/// The card, as wide as 440 px at most
pub fn render(state: &Entity<AppState>, channel: &str, cx: &App) -> AnyElement {
    render_in(state, channel, false, cx)
}

/// `placement`: "call" (over the call) or "dock" (above the voice card,
/// in that card's chrome, two tiles a row, the card buttons' tile colours)
fn render_in(state: &Entity<AppState>, channel: &str, dock: bool, cx: &App) -> AnyElement {
    let cols = if dock { 2 } else { 3 };
    // --z-sound-tile in the dock: fg 7%; hover fg 12%, 8 px corners
    let tile_bg = if dock {
        tok::fg_primary().opacity(0.07)
    } else {
        tok::bg_sidebar()
    };
    let server = server_of(state.read(cx), channel).unwrap_or_default();
    let files = state.read(cx).config.as_ref().and_then(|c| c.files_url());
    let (board, all, playing, error) = UI.with(|u| {
        let u = u.borrow();
        (
            u.boards.get(&server).cloned().unwrap_or(Board::Loading),
            u.all,
            u.playing.clone(),
            u.error.clone(),
        )
    });
    let count = match &board {
        Board::Ready(s) => s.len(),
        _ => 0,
    };
    // (lane buttons) a sentence in the UI direction (its full stop at the end in Arabic)
    let muted = |text: String| {
        div()
            .px(px(4.))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(tok::fg_muted())
            .child(crate::ui::dir_text::says(text))
    };
    let head = crate::ui::kit::hrow()
        .gap(px(8.))
        .px(px(4.))
        .child(icon("music-note", 18., tok::icon_muted()))
        .child(
            div()
                .flex_1()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("Soundboard").into_owned()),
        )
        .when(count > SOUNDBOARD_FIRST, |h| {
            h.child(
                div()
                    .id("sb-all")
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::link())
                    .cursor_pointer()
                    .hover(|d| d.underline())
                    .child(if all { t("Show less") } else { t("See all") }.into_owned())
                    .on_click(|_, _, cx| {
                        UI.with(|u| {
                            let mut u = u.borrow_mut();
                            u.all = !u.all;
                        });
                        refresh(cx);
                    }),
            )
        })
        .child(
            div()
                .id("sb-close")
                // IconButton size="xs" variant="toolbar": 32 px
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .child(icon("x", 16., tok::icon_muted()))
                .on_click(|_, _, cx| voice::set_soundboard_open(false, cx)),
        );
    let body: AnyElement = match board {
        Board::Loading => muted(t("Loading…").into_owned()).into_any_element(),
        Board::Failed(e) => div().px(px(4.)).text_size(px(13.)).text_color(tok::danger()).child(e).into_any_element(),
        Board::Ready(sounds) if sounds.is_empty() => {
            muted(t("No sounds yet. People who manage the soundboard upload them in Server settings, Soundboard.").into_owned()).into_any_element()
        }
        Board::Ready(sounds) => {
            let shown: Vec<Sound> = if all { sounds } else { sounds.into_iter().take(SOUNDBOARD_FIRST).collect() };
            let mut grid = v_flex().id("sb-grid").gap(px(8.)).when(all, |g| g.max_h(px(232.)).overflow_y_scroll());
            for row in shown.chunks(cols) {
                let mut r = crate::ui::kit::hrow().gap(px(8.));
                for sound in row {
                    let busy = playing.is_some();
                    let this = playing.as_deref() == Some(sound.id.as_str());
                    let (st, ch, id) = (state.clone(), channel.to_owned(), sound.id.clone());
                    r = r.child(
                        crate::ui::kit::hrow()
                            .id(SharedString::from(format!("sb:{}", sound.id)))
                            .flex_1()
                            .min_w_0()
                            .h(px(44.))
                            .px(px(10.))
                            .gap(px(8.))
                            .justify_center()
                            .rounded(px(if dock { 8. } else { 10. }))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .bg(tile_bg)
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .when(!dock, |d| d.hover(|d| d.bg(crate::ui::frame::mix(tok::accent(), tok::bg_sidebar(), 0.14))))
                            .when(dock, |d| d.hover(|d| d.bg(tok::fg_primary().opacity(0.12))))
                            .when(this && !dock, |d| d.border_color(tok::accent()).bg(crate::ui::frame::mix(tok::accent(), tok::bg_sidebar(), 0.20)))
                            .when(this && dock, |d| d.bg(crate::ui::frame::tok::current().accent_fill).text_color(tok::on_accent()))
                            .when(busy && !this, |d| d.opacity(0.6))
                            .child(match &sound.emoji {
                                // a custom emoji is an id (letters and digits), its picture in `emojis`
                                Some(e) if e.chars().all(|c| c.is_ascii_alphanumeric()) => match &files {
                                    Some(base) => gpui::img(SharedString::from(format!("{}/emojis/{e}", base.trim_end_matches('/'))))
                                        .size(px(20.))
                                        .flex_none()
                                        .object_fit(gpui::ObjectFit::Contain)
                                        .into_any_element(),
                                    None => icon("music-note", 16., tok::icon_muted()).into_any_element(),
                                },
                                Some(e) => div().text_size(px(18.)).child(e.clone()).into_any_element(),
                                None => icon("music-note", 16., tok::icon_muted()).into_any_element(),
                            })
                            .child(div().min_w_0().truncate().child(sound.name.clone()))
                            .on_click(move |_, _, cx| play(&st, &ch, &id, cx)),
                    );
                }
                for _ in row.len()..cols {
                    r = r.child(div().flex_1());
                }
                grid = grid.child(r);
            }
            grid.into_any_element()
        }
    };
    v_flex()
        .flex_none()
        .self_center()
        .w_full()
        .max_w(px(440.))
        .gap(px(12.))
        .p(px(12.))
        .when(!dock, |c| {
            c.rounded(px(crate::ui::kit::shape::card()))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::box_bg())
        })
        // the voice card's own chrome (--z-dock-*), so the two read as one piece
        .when(dock, |c| {
            c.rounded(px(12.))
                .border_1()
                .border_color(tok::dock_border())
                .bg(tok::bg_dock())
        })
        .text_color(tok::fg_primary())
        .child(head)
        .child(body)
        .when_some(error, |c, e| {
            c.child(
                div()
                    .px(px(4.))
                    .text_size(px(13.))
                    .text_color(tok::danger())
                    .child(e),
            )
        })
        .into_any_element()
}

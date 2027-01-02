//! Activities of bots (proposal 0067, `agents/activities-bots.md`): what a
//! person sees before a page opens, and what its developer sets up. The page
//! itself is the other part (`ui/activity`): it is reached through
//! [`link::open_room_app`] only, after the person's own press on Play.
//!
//! - [`shelf`]: everything one may start here, and [`card`]: one of them;
//!   [`plan`] says what stands where, [`local`] what this computer keeps
//! - [`start`]: the start card; [`launch`](mod@launch): every other way that leads to it
//! - [`server`]: a server's switch and its blocked ones
//! - [`allowed`]: what this person allowed each, and taking it back
//! - [`tab`], [`editor`], [`proof`]: the developer panel's tab, its card of
//!   six steps, and the proof that an address is the developer's
//! - [`rules`]: what an activity must be, in plain functions
//!
//! With the host's switch off nothing here is drawn, asked for or kept.

pub mod allowed;
mod ask;
mod card;
#[cfg(debug_assertions)]
pub mod dev;
mod editor;
pub mod face;
mod launch;
pub mod link;
pub mod link_card;
mod links;
pub mod local;
mod plan;
mod proof;
mod rules;
pub mod server;
pub mod shelf;
mod sign_in;
mod start;
pub mod tab;
mod words;

pub use launch::launch;
pub use shelf::open_box as open_shelf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, IntoElement, ObjectFit, ParentElement as _,
    Styled as _, StyledImage as _, div, img, px,
};
use serde_json::Value;
use zrzur_core::models::Channel;
use zrzur_core::room_app::{self, RoomAppPermission, RoomAppState};
use zrzur_i18n::{t, t_args, t_ctx};

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::activity::joined;
use crate::ui::dir_text::says_line;
use crate::ui::kit::hrow;
use crate::ui::voice::room::{Tone, control};
use crate::voice::{Phase, VoiceState};

/// The line icon of activities, the same everywhere
pub const SIGN: &str = "activities";
/// Among the buttons of a call: filled, like the microphone and the camera
pub const CALL_SIGN: &str = "call-activities";

/// Activities also in text channels, direct messages and groups
pub fn in_chats(s: &AppState) -> bool {
    s.config
        .as_ref()
        .is_some_and(|c| c.feature("room_activity_chats"))
}

/// The host offers activities of bots
pub fn offered(s: &AppState) -> bool {
    #[cfg(debug_assertions)]
    if dev::on() {
        return true;
    }
    s.config.as_ref().is_some_and(|c| c.feature("room_apps"))
}

/// Something may be opened there, of bots or our own
fn any_allowed(s: &AppState, channel: &str) -> bool {
    room_allows(s, channel) || joined::may_run(s, channel)
}

/// A voice room or a chat that has those of bots switched on, on a system that
/// can show them
fn room_allows(s: &AppState, channel: &str) -> bool {
    #[cfg(debug_assertions)]
    if dev::on() {
        return true;
    }
    offered(s)
        && crate::ui::activity::supported()
        && match s.store.channels.get(channel) {
            Some(Channel::TextChannel { server, voice, .. }) => {
                room_app::of_server(server).enabled
                    && (voice.is_some() || crate::ui::activity::chat::may_be_here(s, channel))
            }
            _ => crate::ui::activity::chat::may_be_here(s, channel),
        }
}

/// The host offers activities, this server has them off, and the person may
/// change that: they see the button too, and the shelf says what is missing
pub(super) fn may_switch_on(s: &AppState, channel: &str) -> bool {
    offered(s)
        && crate::ui::activity::supported()
        && match s.store.channels.get(channel) {
            Some(Channel::TextChannel { server, voice, .. }) => {
                voice.is_some()
                    && !room_app::of_server(server).enabled
                    && crate::ui::settings::server::layout::have(
                        s,
                        server,
                        crate::ui::settings::server::layout::bits::MANAGE_SERVER,
                    )
            }
            _ => false,
        }
}

/// The button in the call's bar (only where something may be opened): the
/// shelf. Lit while you are in one; out of it goes the red button
pub fn button(state: &Entity<AppState>, vs: &VoiceState, cx: &App) -> Option<AnyElement> {
    let (inside, press) = press(state, vs, cx)?;
    let (label, tone) = (
        t("Activities"),
        if inside { Tone::On } else { Tone::Neutral },
    );
    Some(control(
        "vc-activities",
        CALL_SIGN,
        label.into_owned(),
        tone,
        vs.phase != Phase::Connected,
        press,
    ))
}

/// The same button in the row of the voice panel under the channels: its
/// words, whether the person is in one, and what it does
pub fn panel_button(
    state: &Entity<AppState>,
    vs: &VoiceState,
    cx: &App,
) -> Option<(String, bool, impl Fn(&mut App) + 'static)> {
    let (inside, press) = press(state, vs, cx)?;
    let label = if inside {
        t("Activities")
    } else {
        t("Start an activity")
    };
    Some((label.into_owned(), inside, press))
}

/// Whether the person is in an activity, and the press: the shelf
pub fn press(
    state: &Entity<AppState>,
    vs: &VoiceState,
    cx: &App,
) -> Option<(bool, impl Fn(&mut App) + 'static)> {
    let channel = vs.channel.clone()?;
    let inside = joined::inside();
    let s = state.read(cx);
    // the panel shows before the room's list was asked for
    let own = joined::offers(&channel)
        .map_or_else(|| joined::may_run(s, &channel), |own| !own.is_empty());
    if !inside && !room_allows(s, &channel) && !own && !may_switch_on(s, &channel) {
        return None;
    }
    let st = state.clone();
    Some((inside, move |cx: &mut App| {
        let (st, channel) = (st.clone(), channel.clone());
        if let Some(main) = crate::redraw::main_handle(cx) {
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| open_shelf(&st, &channel, window, cx));
            });
        }
    }))
}

/// What a permission means for the person who is asked
fn permission_name(p: RoomAppPermission) -> String {
    match p {
        RoomAppPermission::VoiceRead => t("When you are speaking"),
        RoomAppPermission::PlaceRead => t("The names of this room and server"),
        RoomAppPermission::PresenceWrite => t("Show on your profile that you are playing"),
        RoomAppPermission::FriendsRead => t("The names of your friends who allowed it too"),
    }
    .into_owned()
}

/// "Play" of an activity: not the word of a film or a song, which most
/// languages have apart
pub fn play() -> std::borrow::Cow<'static, str> {
    t_ctx("activity", "Play")
}

fn people(max: i32) -> String {
    if max <= 1 {
        t_ctx("activity", "For one person").into_owned()
    } else {
        t_args("Up to {0} people", &[("0", i64::from(max).into())])
    }
}

pub fn made_by(developer: &str) -> String {
    t_args("by {0}", &[("0", apart(developer).into())])
}

/// One part of a line that reads in its own direction, so its full stop stays
/// at its own end ("حتى 8 أشخاص · One draws, the others guess.")
pub fn apart(s: &str) -> String {
    if crate::ui::is_rtl() || crate::ui::dir_text::has_rtl(s) {
        format!("\u{2068}{s}\u{2069}")
    } else {
        s.to_owned()
    }
}

fn state_word(s: RoomAppState) -> String {
    match s {
        RoomAppState::Draft => t("Draft"),
        RoomAppState::Testing => t("In testing"),
        RoomAppState::Review => t("In review"),
        RoomAppState::Published => t("Published"),
        RoomAppState::Paused => t("Paused"),
    }
    .into_owned()
}

fn state_color(p: &Palette, s: RoomAppState) -> Hsla {
    match s {
        RoomAppState::Draft => p.fg_muted,
        RoomAppState::Testing | RoomAppState::Paused => p.warning,
        RoomAppState::Review => p.accent,
        RoomAppState::Published => crate::ui::home_kit::tok::success(),
    }
}

/// A small coloured dot and a word
fn dot(p: &Palette, color: Hsla, word: String) -> AnyElement {
    hrow()
        .flex_none()
        .gap(px(6.))
        .items_center()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.fg_secondary)
        .child(div().flex_none().size(px(8.)).rounded_full().bg(color))
        .child(says_line(word))
        .into_any_element()
}

fn test_mark(p: &Palette) -> AnyElement {
    dot(p, p.warning, t_ctx("activity", "Test").into_owned())
}

/// The cover, filling a box of this size; without one, the drawn picture a
/// bot has in Discover
fn cover(s: &AppState, file: Option<&Value>, app: &str, w: f32, h: f32) -> gpui::Div {
    let r = crate::ui::kit::shape::field();
    let url = file.and_then(|f| crate::ui::home_kit::file_url_of(s, f, "banners"));
    let app = app.to_owned();
    let art = move || {
        crate::ui::discover_art::listing_art(true, Some("gaming"), &app, 0, 0, r, r)
            .into_any_element()
    };
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(r))
        .overflow_hidden()
        .map(|d| match url {
            // the box's own shape: by the picture's it hangs out below and loses only there
            Some(u) => d.child(
                img(u)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .aspect_ratio(w / h)
                    .rounded(px(r))
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(art),
            ),
            None => d.child(art()),
        })
}

/// The picture of one of our own: drawn like those of bots without a cover
fn own_cover(kind: zrzur_core::room_activity::RoomActivityKind, w: f32, h: f32) -> gpui::Div {
    let r = crate::ui::kit::shape::field();
    let shape = if kind == zrzur_core::room_activity::RoomActivityKind::Draw {
        "art"
    } else {
        "entertainment"
    };
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(r))
        .overflow_hidden()
        .child(crate::ui::discover_art::listing_art(
            true,
            Some(shape),
            kind.path(),
            0,
            0,
            r,
            r,
        ))
}

/// The picture of what runs in a room
pub fn picture(
    s: &AppState,
    a: &zrzur_core::room_activity::RoomActivity,
    w: f32,
    h: f32,
) -> gpui::Div {
    match a
        .app
        .as_ref()
        .filter(|_| a.kind == zrzur_core::room_activity::RoomActivityKind::App)
    {
        Some(app) => cover(s, app.cover.as_ref(), &app.app_id, w, h),
        None => own_cover(a.kind, w, h),
    }
}

/// In a row: its cover, or the bot's own picture (the drawn one is too fine
/// for this size)
fn small_cover(s: &AppState, file: Option<&Value>, app: &str, p: &Palette) -> AnyElement {
    let (w, h) = (78., 44.);
    if file.is_some() {
        return cover(s, file, app, w, h).into_any_element();
    }
    let face =
        crate::ui::avatar::avatar(crate::ui::avatar::user_avatar(s, app, None), 40., p, None);
    div()
        .flex_none()
        .w(px(w))
        .flex()
        .justify_center()
        .child(face)
        .into_any_element()
}

/// The server's word for what went wrong, in the person's language
fn error_text(e: &zrzur_core::ApiError) -> String {
    if let Some(p) = zrzur_core::routes_room_apps::what_failed(e).and_then(|w| rules::told(&w)) {
        return p.text;
    }
    match e.kind().as_deref().and_then(words) {
        Some(w) => t(w).into_owned(),
        None => crate::errors::error_text(e),
    }
}

fn words(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "GroupTooLarge" => "This activity is full.",
        "NotFriends" => "Testers have to be your friends on Zrzur.",
        "FeatureDisabled" => "Activities are off here",
        "AgeRestricted" => "You are not old enough for this activity.",
        "NotFound" => "This activity can't be opened here any more.",
        _ => return None,
    })
}

#[cfg(test)]
mod word_tests {
    use super::*;

    /// Each place reads its own folder: a name missing there leaves an empty button
    #[test]
    fn the_sign_is_drawn_everywhere_and_without_a_cross() {
        for folder in ["hugeicons", "chat", "frame/icons"] {
            let svg = std::fs::read_to_string(format!(
                "{}/assets/{folder}/{SIGN}.svg",
                env!("CARGO_MANIFEST_DIR")
            ))
            .expect(folder);
            assert!(
                gpui::AssetSource::load(&crate::assets::Assets, &format!("frame/icons/{SIGN}.svg"))
                    .unwrap()
                    .is_some()
            );
            assert!(
                svg.contains("<circle") && !svg.contains("M6 10.5H10"),
                "{folder}"
            );
        }
    }

    /// The server tells only the person why it does not open
    #[test]
    fn every_language_says_why_and_what_is_asked() {
        let mut all: Vec<&str> = [
            "GroupTooLarge",
            "NotFriends",
            "FeatureDisabled",
            "AgeRestricted",
            "NotFound",
        ]
        .map(|k| words(k).expect(k))
        .into();
        assert_eq!(words("InternalError"), None);
        all.extend(["identify", "servers.read"].map(|s| sign_in::gets(s).expect(s)));
        all.extend([
            "Sign in to {0}", "You sign in as", "It gets", "It never gets", "Your password, your e-mail address or your messages",
            "You can take this back at any time in Settings, Connected apps.", "Signed in with your Zrzur account", "The list of your servers",
            "Activities and apps", "Search activities", "Search apps and commands", "Ad", "Ads", "Paid by {0}, for {1}", "Why do I see this?", "Hide this ad",
            "One video for everyone", "Start an activity", "Stop streaming", "Stream {0}", "{0} is playing {1}", "Others hear the activity, not the call.",
            "What kind is it?", "The preview can be 15 seconds long at most.",
            "The size of the preview does not fit: a picture at least 1280 × 720, a video 640 to 1920 pixels wide.",
            "This video can't be used. Try an MP4 or WebM file.", "{0} wants to use your Zrzur account", "Return to the activity",
        ]);
        for l in zrzur_i18n::available() {
            for w in &all {
                assert!(
                    zrzur_i18n::I18n::get(*l).is_translated(None, w),
                    "{l:?}: {w}"
                );
            }
        }
    }
}

/// [`crate::ui::modals::call`] with the words of activities
fn call<V, T, Fut>(
    state: &Entity<AppState>,
    window: &gpui::Window,
    cx: &mut gpui::Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(
        &mut V,
        Result<T, (String, Option<String>)>,
        &mut gpui::Window,
        &mut gpui::Context<V>,
    ) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    call_or(state, window, cx, call, done, |_, _| {})
}

/// [`call`], and `missed` gets what was done when the box is gone by then
fn call_or<V, T, Fut>(
    state: &Entity<AppState>,
    window: &gpui::Window,
    cx: &mut gpui::Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(
        &mut V,
        Result<T, (String, Option<String>)>,
        &mut gpui::Window,
        &mut gpui::Context<V>,
    ) + 'static,
    missed: impl FnOnce(T, &mut App) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn_in(window, async move |this, cx| {
        let r = match crate::runtime::run(fut).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err((
                error_text(&e),
                zrzur_core::routes_room_apps::what_failed(&e),
            )),
            Err(e) => Err((e.to_string(), None)),
        };
        let mut r = Some(r);
        if this
            .update_in(cx, |v, window, cx| {
                done(v, r.take().expect("once"), window, cx)
            })
            .is_err()
            && let Some(Ok(v)) = r
        {
            let _ = cx.update(|_, cx| missed(v, cx));
        }
    })
    .detach();
}

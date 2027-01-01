//! A message's embeds (lane chatfx): `channels/text/MessageEmbeds.tsx`,
//! `messaging/elements/Embed.tsx` and `TextEmbed.tsx`, with
//! `common/lib/gifs.ts` (`isGif`, `isOnlyGifLink`, `isOnlyMediaLink`).
//!
//! - an image embed (or a GIF site's picture) in `SizedContent`; a click
//!   opens the image viewer, a right click the file menu;
//! - a video (and a website's own video): `MediaPlayer` on the app's player
//!   engine (`messages::media::video_player`), played in place;
//! - a site's own player (`SpecialEmbed`: YouTube, Twitch, Kick, Spotify,
//!   …): on its own, without the card, at the size of the web's player
//!   (`getSize` through `fitMessageMedia`). The site's own player plays in
//!   place (WebView2, ui/web_player) once it may load; before that, and
//!   without WebView2, a video site is its picture with the play button and
//!   a music site its player card (cover, title, words, play): a press loads
//!   the player (without WebView2: opens the page through the link rules).
//!   Apple Music and a listed site off the SDK's host list sit inside the
//!   card, as on the web;
//! - a website or a bot's text embed: the card (`TextEmbed`).
//!
//! With them: the remove-previews X (`MessageEmbeds` `Corner`) and Save
//! data's tap-to-load tiles (`HeldMedia`, `saveData.ts` `holdsLinkMedia`).

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, BoxShadow, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ObjectFit, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, linear_color_stop,
    linear_gradient, point, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, h_flex, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;

use super::chat::tokens;
use super::image_viewer::Viewer;
use super::markdown::{self, Ctx};
use super::menus::message::MenuFile;
use crate::state::AppState;
use crate::theme::Palette;

pub type OnView = Rc<dyn Fn(Viewer, &mut Window, &mut App)>;
pub type OnMenu = Rc<dyn Fn(MenuFile, Point<Pixels>, &mut Window, &mut App)>;

/// What the embeds of one message need.
pub struct EmbedCtx<'a> {
    pub s: &'a AppState,
    pub channel: &'a str,
    /// the message id (element ids)
    pub key: &'a str,
    pub server: Option<&'a str>,
    pub p: &'a Palette,
    pub on_view: OnView,
    pub on_menu: OnMenu,
    pub state: Entity<AppState>,
    /// Save data is on: link media wait for a tap, except these (loaded by
    /// a tap in this visit). `None`: Save data is off.
    pub held: Option<&'a HashSet<String>>,
    /// `canRemoveLinkPreviews(message)`: the X on each preview
    pub can_remove: bool,
    /// the video players read their engines from here
    pub app: &'a App,
    /// The message's direction ([`message_rtl`], the interface's): every
    /// card, player and remove X starts on this side (Maher 2026-12-18).
    pub rtl: bool,
    /// The width a card may take ([`card_room`]); 0 where it is not known
    pub room: f32,
}

/// What a message's picture column and margins take from a chat's width.
const BESIDE_CARD: f32 = 98.;

/// The width a card may take in a chat `view_w` px wide (0: not measured).
pub fn card_room(view_w: f32) -> f32 {
    if view_w <= 0. {
        0.
    } else {
        (view_w - BESIDE_CARD).max(1.)
    }
}

/// A card has one layout in every room (Maher 2027-01-02). Under 400 px it is
/// drawn smaller as a whole, in steps of 5 % down to 75 %, and at 70 % under
/// 250 px; the web does the same (`TextEmbed.tsx`).
pub fn card_scale(room: f32) -> f32 {
    if room <= 0. {
        return 1.;
    }
    if room < 250. {
        return 0.7;
    }
    ((room / 20.).floor() * 0.05).clamp(0.75, 1.)
}

thread_local! {
    /// [`card_room`] of the chat being drawn, for a bot's private answer
    static CHAT_ROOM: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
    /// [`card_scale`] of the card being drawn, for the bar inside it
    static SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
}

pub fn set_chat_room(room: f32) {
    CHAT_ROOM.with(|r| r.set(room));
}

pub fn chat_room() -> f32 {
    CHAT_ROOM.with(|r| r.get())
}

/// The scale of the card being drawn (1 outside a card).
pub fn scale_now() -> f32 {
    SCALE.with(|s| s.get())
}

/// `w` x `h` made to fit `room`, in its own shape.
fn within(room: f32, (w, h): (f32, f32)) -> (f32, f32) {
    if room > 0. && w > room {
        (room, (h * room / w).round())
    } else {
        (w, h)
    }
}

impl EmbedCtx<'_> {
    /// `holdsLinkMedia(saveData()) && !wasLoadedByTap(id)`
    fn holds(&self, id: &str) -> bool {
        self.held.is_some_and(|loaded| !loaded.contains(id))
    }
}

// ------------------------------------------------------------ saveData.ts

/// Save data on this device (`saveData()`), and what a tap loaded in this
/// visit (`markLoadedByTap`).
#[derive(Default)]
pub struct SaveData {
    pub on: bool,
    pub loaded: HashSet<String>,
}
impl gpui::Global for SaveData {}

/// `saveData()`: the global, else the stored setting (before the first
/// change in this run).
pub fn save_data(cx: &App) -> bool {
    match cx.try_global::<SaveData>() {
        Some(s) => s.on,
        None => stored_save_data(),
    }
}

/// Settings store `data:save_data` (kept on disk with the other device
/// settings).
fn stored_save_data() -> bool {
    crate::logic::stores().lock().settings.save_data
}

/// Reads the stored choice once into the global.
fn ensure_save_data(cx: &mut App) -> &mut SaveData {
    if !cx.has_global::<SaveData>() {
        cx.set_global(SaveData {
            on: stored_save_data(),
            loaded: HashSet::new(),
        });
    }
    cx.global_mut::<SaveData>()
}

/// `setSaveData(value)`: the settings page's switch calls this; the choice
/// is saved.
pub fn set_save_data(on: bool, cx: &mut App) {
    ensure_save_data(cx).on = on;
    crate::logic::stores().lock().update("settings", |st| {
        st.settings.save_data = on;
    });
    cx.refresh_windows();
}

/// The set [`EmbedCtx::held`] wants: `Some` while Save data is on. The
/// stored choice is read at start (`init_save_data`).
pub fn held_set(cx: &App) -> Option<&HashSet<String>> {
    cx.try_global::<SaveData>()
        .filter(|s| s.on)
        .map(|s| &s.loaded)
}

/// Loads the stored Save data choice (the chat calls it once).
pub fn init_save_data(cx: &mut App) {
    ensure_save_data(cx);
}

/// `HeldMedia`'s placeholder: the media box (or `frame`) with the icon and,
/// unless `compact`, "Play GIF" / "Load picture"; a tap loads it.
fn held_tile(
    cx: &EmbedCtx,
    key: String,
    id: String,
    gif: bool,
    compact: bool,
    frame: Option<(f32, f32)>,
) -> AnyElement {
    held_media(cx.p, key, id, gif, compact, frame, None)
}

/// `shortSize`: "2.4 MB", "35 MB", "640 KB", "12 B".
pub fn short_size(bytes: u64) -> Option<String> {
    use crate::ui::composer_files::with_unit;
    match bytes {
        0 => None,
        b if b >= 1_000_000 => {
            let mb = b as f64 / 1_000_000.;
            Some(with_unit(if mb >= 10. {
                format!("{} MB", mb.round())
            } else {
                format!("{} MB", (mb * 10.).round() / 10.)
            }))
        }
        b if b >= 1_000 => Some(with_unit(format!("{} KB", (b as f64 / 1_000.).round()))),
        b => Some(with_unit(format!("{b} B"))),
    }
}

/// Whether Save data holds this item back (`held && !wasLoadedByTap(id)`).
pub fn holds(id: &str, cx: &App) -> bool {
    held_set(cx).is_some_and(|loaded| !loaded.contains(id))
}

/// `HeldMedia` (also for a message's pictures): fills its box, or `frame`.
pub fn held_media(
    p: &Palette,
    key: String,
    id: String,
    gif: bool,
    compact: bool,
    frame: Option<(f32, f32)>,
    size: Option<u64>,
) -> AnyElement {
    let size = size.and_then(short_size);
    let label = if gif {
        zrzur_i18n::t("Play GIF")
    } else {
        zrzur_i18n::t("Load picture")
    }
    .into_owned();
    let raised = tokens::bg_raised();
    let hover = p.hover;
    div()
        .id(SharedString::from(key))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .when_some(frame, |d, (w, h)| {
            d.flex_none().w(px(w)).h(px(h)).max_w_full()
        })
        .when(frame.is_none(), |d| d.size_full())
        .p(px(if compact { 4. } else { 12. }))
        .overflow_hidden()
        .cursor_pointer()
        .text_color(p.fg_primary)
        .bg(raised)
        .border_1()
        .border_color(p.border_soft)
        .rounded(px(10.))
        .hover(move |d| d.bg(hover))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            ensure_save_data(cx).loaded.insert(id.clone());
            window.refresh();
        })
        .child(
            Icon::new(if gif { L::Film } else { L::Image })
                .size(px(if compact { 20. } else { 24. }))
                .text_color(p.fg_secondary),
        )
        .when(
            !compact && frame.is_none_or(|(w, h)| w >= 120. && h >= 88.),
            |d| {
                d.child(
                    v_flex()
                        .items_center()
                        .gap(px(2.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_center()
                        .child(label)
                        // a size reads left to right in every language
                        .when_some(size, |d, size| {
                            d.child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.fg_secondary)
                                    .child(size),
                            )
                        }),
                )
            },
        )
        .into_any_element()
}

// ----------------------------------------------------------- gifs.ts

/// `embedUrl`: an https address without user, password or port.
fn embed_url(e: &v0::Embed) -> Option<url::Url> {
    let value = match e {
        v0::Embed::Website(w) => w
            .original_url
            .as_deref()
            .filter(|u| !u.is_empty())
            .or(w.url.as_deref()),
        v0::Embed::Image(i) => Some(i.url.as_str()),
        v0::Embed::Video(v) => Some(v.url.as_str()),
        v0::Embed::Text(t) => t.url.as_deref(),
        v0::Embed::None => None,
    }?;
    let url = url::Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none())
    .then_some(url)
}

fn one_segment(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix).is_some_and(|rest| {
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        !rest.is_empty() && !rest.contains('/')
    })
}

/// `isGif`: only known GIF pages and media.
pub fn is_gif(e: &v0::Embed) -> bool {
    let Some(url) = embed_url(e) else {
        return false;
    };
    let host = url.host_str().unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = url.path();
    match e {
        v0::Embed::Website(_) => {
            (host == "giphy.com" && (one_segment(path, "/gifs/") || one_segment(path, "/embed/")))
                || (host == "tenor.com" && one_segment(path, "/view/"))
                || (host == "gifbox.me" && one_segment(path, "/view/"))
                || (host == "klipy.com" && one_segment(path, "/gifs/"))
        }
        v0::Embed::Image(_) | v0::Embed::Video(_) => {
            // `^media\d*\.giphy\.com$`
            let giphy = host
                .strip_prefix("media")
                .and_then(|d| d.strip_suffix(".giphy.com"))
                .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
            let media_host = giphy
                || host == "i.giphy.com"
                || host == "media.tenor.com"
                || host == "static.klipy.com";
            let lower = path.to_ascii_lowercase();
            media_host
                && [".gif", ".mp4", ".webm", ".webp"]
                    .iter()
                    .any(|x| lower.ends_with(x))
        }
        _ => false,
    }
}

fn same_href(content: &str, url: &url::Url) -> bool {
    url::Url::parse(content.trim()).is_ok_and(|c| c.as_str() == url.as_str())
}

/// `isOnlyGifLink || isOnlyMediaLink`: the message is just one GIF or
/// direct media link, so its text is hidden and only the media shows.
pub fn is_only_media(content: &str, embeds: Option<&[v0::Embed]>) -> bool {
    let Some([e]) = embeds else { return false };
    if content.is_empty() {
        return false;
    }
    let Some(url) = embed_url(e) else {
        return false;
    };
    let gif_link =
        is_gif(e) && !matches!(e, v0::Embed::Website(w) if w.video.is_none() && w.image.is_none());
    let media_link = matches!(e, v0::Embed::Image(_) | v0::Embed::Video(_));
    (gif_link || media_link) && same_href(content, &url)
}

// ------------------------------------------------------------- helpers

/// The SDK's `proxiedURL`: `{january}/proxy?url=…`.
/// (privacy lane) the SDK's `proxyFile`, with the proxy ticket
fn proxied(s: &AppState, url: &str) -> Option<String> {
    super::avatar::proxy_file(s, url)
}

/// `fitMessageMedia`: at least 160 x 120, at most 420 on either side.
fn fit(w: f32, h: f32) -> (f32, f32) {
    if w <= 0. || h <= 0. {
        return (160., 120.);
    }
    let minimum = 1f32.max(160. / w).max(120. / h);
    let scale = minimum.min(420. / w).min(420. / h);
    (w * scale, h * scale)
}

/// `isPlayerEmbed` (`PLAYER_PROVIDERS`): the site plays in its own frame.
/// Lightspeed and X posts are plain cards, as on the web.
fn is_player(special: Option<&v0::Special>) -> bool {
    matches!(
        special,
        Some(
            v0::Special::YouTube { .. }
                | v0::Special::Twitch { .. }
                | v0::Special::Spotify { .. }
                | v0::Special::Soundcloud
                | v0::Special::Bandcamp { .. }
                | v0::Special::AppleMusic { .. }
                | v0::Special::Streamable { .. }
                | v0::Special::Player { .. }
        )
    )
}

/// The own-link rule (`shownEmbeds`): our own links (invites, bots,
/// events, servers, channels, messages, gifts) show their card or open in
/// the app; the website's generic preview of them is never shown (fixP).
fn own_link(url: &str) -> bool {
    crate::ui::own_links::parse(url).is_some()
        || crate::ui::gift_card::code_in_message(url).is_some()
}

/// `shownEmbeds`
fn shown(embeds: &[v0::Embed]) -> impl Iterator<Item = &v0::Embed> {
    embeds.iter().filter(|e| match e {
        v0::Embed::Website(w) => {
            let posted = w
                .original_url
                .as_deref()
                .filter(|u| !u.is_empty())
                .or(w.url.as_deref());
            !posted.is_some_and(|p| !p.is_empty() && own_link(p))
        }
        _ => true,
    })
}

/// A picture in `SizedContent` (radius 10) that opens the viewer.
fn media_box(
    cx: &EmbedCtx,
    id: String,
    shown_url: String,
    link: String,
    (w, h): (f32, f32),
    gif: bool,
) -> AnyElement {
    // in its own shape in a small room too, in a card and under a message
    let room = if scale_now() < 1. {
        cx.room - 32. * scale_now()
    } else {
        cx.room
    };
    let (fw, fh) = within(room, fit(w, h));
    let viewer = if gif {
        Viewer::gif(shown_url.clone(), link.clone(), w, h, Some(cx.channel))
    } else {
        Viewer::embed(shown_url.clone(), link.clone(), w, h, Some(cx.channel))
    };
    let (on_view, on_menu) = (cx.on_view.clone(), cx.on_menu.clone());
    // Save data: nothing loads before a tap (`HeldMedia`, the link as id)
    let held = cx
        .holds(&link)
        .then(|| held_tile(cx, format!("{id}:held"), link.clone(), gif, false, None));
    div()
        .id(SharedString::from(id))
        .flex_none()
        .w(px(fw))
        .h(px(fh))
        .max_w_full()
        .rounded(px(10.))
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |_, window, cx| on_view(viewer.clone(), window, cx))
        .on_mouse_down(
            MouseButton::Right,
            move |ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                on_menu(MenuFile::Embed(link.clone()), ev.position, window, cx);
            },
        )
        .map(|d| match held {
            Some(tile) => d.child(tile),
            None => d.child(
                img(SharedString::from(crate::image_cache::fit_shown(
                    &shown_url, fw, fh,
                )))
                .size_full()
                .rounded(px(10.))
                .object_fit(ObjectFit::Contain),
            ),
        })
        .into_any_element()
}

/// A video in `SizedContent`: `MediaPlayer kind="video"` on the proxied
/// address (the app's own player engine, lane media; nothing loads before
/// Play). A right click opens the file menu.
fn video_box(cx: &EmbedCtx, id: String, link: String, (w, h): (f32, f32)) -> AnyElement {
    // (privacy lane) without the instance's media proxy (january) the video
    // is never loaded from the other site: that would show it this
    // computer's address. A link through the link rules instead.
    let Some(src) = proxied(cx.s, &link) else {
        return link_text(
            format!("{id}:link"),
            link.clone(),
            Some(link),
            14.,
            FontWeight::NORMAL,
            cx.p.link,
        );
    };
    let (fw, fh) = fit(w, h);
    let on_menu = cx.on_menu.clone();
    div()
        .id(SharedString::from(id))
        .flex_none()
        .w(px(fw))
        .max_w_full()
        .aspect_ratio(fw / fh)
        .rounded(px(10.))
        .overflow_hidden()
        .on_mouse_down(
            MouseButton::Right,
            move |ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                on_menu(MenuFile::Embed(link.clone()), ev.position, window, cx);
            },
        )
        .child(super::messages::media::video_player(
            &src, fw, fh, cx.p, cx.app,
        ))
        .into_any_element()
}

// -------------------------------------------------------- SpecialEmbed

/// How a site's player is drawn here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerLook {
    /// a video or a stream: the picture with the play button
    Video,
    /// a song, album or playlist: the player card (cover, title, words)
    Music,
}

/// The sites of the "Player" kind that play sound, not pictures.
const MUSIC_SITES: &[&str] = &["Deezer", "Apple Podcasts", "Mixcloud", "Tidal"];

/// The SDK's `PLAYERS` hosts (`playerAddress`): only these "Player"
/// addresses become a player of their own; any other stays in the card.
const PLAYER_HOSTS: &[&str] = &[
    "player.vimeo.com",
    "www.dailymotion.com",
    "www.tiktok.com",
    "www.instagram.com",
    "widget.deezer.com",
    "embed.podcasts.apple.com",
    "player.kick.com",
    "www.mixcloud.com",
    "embed.tidal.com",
    "www.loom.com",
    "player.bilibili.com",
    "embed.ted.com",
    "coub.com",
    "store.steampowered.com",
    "www.facebook.com",
];

/// `playerProvider(playerKey(special)).name`: the site's name.
fn player_name(special: &v0::Special) -> Option<String> {
    Some(
        match special {
            v0::Special::YouTube { .. } => "YouTube",
            v0::Special::Twitch { .. } => "Twitch",
            v0::Special::Spotify { .. } => "Spotify",
            v0::Special::Soundcloud => "SoundCloud",
            v0::Special::Bandcamp { .. } => "Bandcamp",
            v0::Special::AppleMusic { .. } => "Apple Music",
            v0::Special::Streamable { .. } => "Streamable",
            v0::Special::Player { provider, .. } => {
                return Some(provider.clone()).filter(|p| !p.is_empty());
            }
            _ => return None,
        }
        .to_owned(),
    )
}

/// `playerAddress`: https on a listed player host, nothing else.
fn player_host_ok(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.host_str().is_some_and(|h| PLAYER_HOSTS.contains(&h))
    })
}

/// `Embed`'s player match: a player with an address (`embedURL`) shows on
/// its own; Apple Music (no address in the SDK) and a "Player" off the
/// host list show inside the card.
pub(crate) fn player_alone(special: &v0::Special) -> bool {
    match special {
        v0::Special::AppleMusic { .. } => false,
        v0::Special::Player { embed_url, .. } => player_host_ok(embed_url),
        s => is_player(Some(s)),
    }
}

/// A music card before it plays: cover, site, title and words in one row,
/// whatever the height of the player it stands for (a player's list drawn
/// as a tall card was mostly empty).
const MUSIC_CARD: f32 = 152.;

/// `SpecialEmbed.getSize` (the player's own size, before
/// `fitMessageMedia`) and how it is drawn.
pub(crate) fn player_layout(
    special: &v0::Special,
    video: Option<&v0::Video>,
) -> Option<(PlayerLook, f32, f32)> {
    let wide = (1280., 720.);
    let own = video
        .filter(|v| v.width > 0 && v.height > 0)
        .map(|v| (v.width as f32, v.height as f32))
        .unwrap_or(wide);
    let (look, (w, h)) = match special {
        v0::Special::YouTube { .. } | v0::Special::Streamable { .. } => (PlayerLook::Video, own),
        v0::Special::Twitch { .. } => (PlayerLook::Video, wide),
        // Spotify's own sizes: one song or episode is a single row, the
        // others hold a list
        v0::Special::Spotify { content_type, .. } => (
            PlayerLook::Music,
            (
                420.,
                if matches!(content_type.as_str(), "track" | "episode") {
                    MUSIC_CARD
                } else {
                    352.
                },
            ),
        ),
        v0::Special::Soundcloud => (PlayerLook::Music, (480., 460.)),
        v0::Special::Bandcamp { .. } => (PlayerLook::Music, own),
        v0::Special::AppleMusic { track_id, .. } => (
            PlayerLook::Music,
            (450., if track_id.is_some() { 175. } else { 450. }),
        ),
        v0::Special::Player {
            provider,
            width,
            height,
            ..
        } => {
            let look = if MUSIC_SITES.contains(&provider.as_str()) {
                PlayerLook::Music
            } else {
                PlayerLook::Video
            };
            (
                look,
                if *width > 0 && *height > 0 {
                    (*width as f32, *height as f32)
                } else {
                    wide
                },
            )
        }
        _ => return None,
    };
    Some((look, w, h))
}

/// The picture of a player: the embed's own, else (YouTube) the video's
/// still. Always through our link proxy, never the site's address.
fn player_picture(w: &v0::WebsiteMetadata) -> Option<String> {
    w.image
        .as_ref()
        .map(|i| i.url.clone())
        .or_else(|| match &w.special {
            Some(v0::Special::YouTube { id, .. })
                if !id.is_empty()
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
            {
                Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
            }
            _ => None,
        })
}

/// The play button of the app's own video player (`media::player`):
/// 60, accent, radius 12, never a circle.
fn play_button(p: &Palette, size: f32, group: SharedString) -> gpui::Div {
    let (accent, hover) = (p.accent, p.accent_hover);
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(size / 5.))
        .flex()
        .items_center()
        .justify_center()
        .bg(accent)
        .group_hover(group, move |d| d.bg(hover))
        .shadow(vec![BoxShadow {
            color: gpui::black().opacity(0.45),
            offset: point(px(0.), px(8.)),
            blur_radius: px(28.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(super::menus::icons::filled(
            "play",
            size * 0.43,
            gpui::white(),
        ))
}

/// `SpecialEmbed`: the site's player at the web's size. Where WebView2 is
/// there (ui/web_player) the site's own player plays in place once it may
/// load (pressed, the site allowed before or "Always load", not while
/// saving data), as the web's iframe; until then, and without WebView2,
/// its picture comes through our proxy (none while saving data) with the
/// play button: a press loads the player, or without WebView2 opens the
/// page through the link rules. `corner`: the remove X stands over the
/// player's top corner on this side (`true` = left). Returns the player
/// and the direction its own words read in.
fn special_box(
    cx: &EmbedCtx,
    id: String,
    w: &v0::WebsiteMetadata,
    corner: Option<bool>,
) -> Option<(AnyElement, bool)> {
    let special = w.special.as_ref()?;
    let (look, pw, ph) = player_layout(special, w.video.as_ref())?;
    let (fw, fh) = fit(pw, ph);
    let page = w
        .original_url
        .clone()
        .filter(|u| !u.is_empty())
        .or_else(|| w.url.clone())?;
    // the site's own player (the SDK's `embedURL`), when it can play here
    let consent_key = super::web_player::player_key(special);
    let address = consent_key
        .as_ref()
        .filter(|_| super::web_player::supported())
        .and_then(|_| {
            let origin = super::modals::app_origin();
            let parent = url::Url::parse(&origin)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_else(|| "zrzur.com".into());
            super::web_player::address(special, w.url.as_deref(), &parent)
        });
    // a page that did not come keeps its picture, and a press opens it
    let address = address.filter(|_| !super::web_player::failed(&id));
    // the player plays here now: its page over its picture (the picture
    // shows until the page has painted)
    let live = match (consent_key.as_deref(), address.as_deref()) {
        (Some(_), Some(a)) if super::web_player::loads(&id, cx.held.is_some()) => {
            Some(if super::web_player::pressed(&id) {
                super::web_player::start_on_click(a)
            } else {
                a.to_owned()
            })
        }
        _ => None,
    };
    // (Maher 2026-12-18) the player at once, never the picture card first:
    // its exact place on a plain surface until its page has painted
    if let Some(a) = live {
        let painted = super::web_player::painted(&id);
        let el = div()
            .relative()
            .flex_none()
            .w(px(fw))
            .h(px(fh))
            .max_w_full()
            .rounded(px(super::web_player::RADIUS))
            // nothing of ours around the page once it shows: a surface
            // under it would show as a dark rim along its rounded corners
            .when(!painted, |d| {
                d.bg(tokens::box_bg())
                    .border_1()
                    .border_color(tokens::box_border())
            })
            .child(super::web_player::surface(id, a, corner))
            .into_any_element();
        return Some((el, cx.rtl));
    }
    let fh = if look == PlayerLook::Music {
        fh.min(MUSIC_CARD)
    } else {
        fh
    };
    let p = cx.p;
    let name = player_name(special)
        .or_else(|| w.site_name.clone())
        .unwrap_or_default();
    let picture = player_picture(w);
    let shown = picture
        .as_deref()
        .filter(|u| !cx.holds(u))
        .and_then(|u| proxied(cx.s, u));
    let title = w.title.clone().filter(|t| !t.is_empty());
    let words = match special {
        v0::Special::YouTube {
            creator_name: Some(c),
            ..
        } if !c.is_empty() => Some(c.clone()),
        _ => w.description.clone().filter(|d| !d.is_empty()),
    };
    // laid out from the message's side (the interface's), whatever its words
    let rtl = card_dir(
        cx.rtl,
        &format!(
            "{} {}",
            title.as_deref().unwrap_or(""),
            words.as_deref().unwrap_or("")
        ),
    )
    .side_rtl;
    let group = SharedString::from(format!("player:{id}"));
    let on_menu = cx.on_menu.clone();
    let menu_file = w.image.as_ref().map(|i| i.url.clone());
    let open = page.clone();
    // a press anywhere on the card plays this one player in its place
    // (Maher 2026-12-22: "it has to play here, inside our app"); the web
    // view is made by that press and goes with the player, so nothing waits
    // in memory. The tooltip says who it connects to, as the web's note
    let ready = consent_key.filter(|_| address.is_some());
    let connects = |k: &str| {
        let (_, company) = super::web_player::provider(k);
        zrzur_i18n::t_args(
            "Loading this connects to {0}. They get your IP address and may store cookies.",
            &[("0", zrzur_i18n::Arg::Str(company.into()))],
        )
    };
    // the music card's button; a video has the play sign in its middle
    let mut here = ready
        .as_deref()
        .filter(|_| look == PlayerLook::Music)
        .map(|k| {
            let embed = id.clone();
            div()
                .id(SharedString::from(format!("{id}:here")))
                .flex_none()
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(gpui::white())
                .cursor_pointer()
                // on the card: its one button, with the play sign
                .map(|d| {
                    let (accent, over) = (cx.p.accent, cx.p.accent_hover);
                    d.gap(px(6.))
                        .when(rtl, |d| d.flex_row_reverse()) // ltr-ok: mirrored by the message (card_dir)
                        .bg(accent)
                        .hover(move |d| d.bg(over))
                        .child(super::menus::icons::filled("play", 14., gpui::white()))
                })
                .tooltip(crate::ui::kit::tooltip::tooltip(connects(k)))
                .child(zrzur_i18n::t("Play here").into_owned())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    super::web_player::press_here(&embed);
                    window.refresh();
                })
                .into_any_element()
        });
    let load = ready.map(|k| (k, id.clone()));
    let tip = match &load {
        Some((k, _)) => connects(k),
        None => zrzur_i18n::t("Open in your browser").into_owned(),
    };

    let frame = div()
        .id(SharedString::from(id))
        .group(group.clone())
        .relative()
        .flex_none()
        .w(px(fw))
        .h(px(fh))
        .max_w_full()
        .rounded(px(10.))
        .overflow_hidden()
        .cursor_pointer()
        .tooltip(crate::ui::kit::tooltip::tooltip(tip))
        .on_click(move |_, window, cx| match &load {
            Some((_, embed)) => {
                super::web_player::press_here(embed);
                window.refresh();
            }
            None => super::link_open::open_user_link(&open, &open, window, cx),
        })
        .when_some(menu_file, |d, file| {
            d.on_mouse_down(
                MouseButton::Right,
                move |ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    on_menu(MenuFile::Embed(file.clone()), ev.position, window, cx);
                },
            )
        });
    let align = move |d: gpui::Div| {
        if rtl {
            d.items_end().text_right()
        } else {
            d.items_start().text_left()
        }
    };

    let el = match look {
        // the player before it plays: its picture across the whole frame,
        // the site and the title along the top, the play button centred
        PlayerLook::Video => frame
            .bg(tokens::hex(0x080A10))
            .when_some(shown, |d, src| {
                d.child(
                    img(SharedString::from(crate::image_cache::fit_shown(
                        &src, fw, fh,
                    )))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                align(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .pt(px(12.))
                        .px(px(14.))
                        .pb(px(28.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(tokens::rgba(8, 10, 18, 0.88), 0.),
                            linear_color_stop(gpui::transparent_black(), 1.),
                        )),
                )
                .when(!name.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(gpui::white().opacity(0.78))
                            .child(name.clone()),
                    )
                })
                .when_some(title.clone(), |d, t| {
                    d.child(
                        div()
                            .w_full()
                            .text_size(px(15.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(gpui::white())
                            .text_ellipsis()
                            .line_clamp(2)
                            .child(t),
                    )
                }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(play_button(p, 60., group)),
            )
            .into_any_element(),
        // the music player: cover, site, title and words, play
        PlayerLook::Music => {
            // inside the border and the padding
            let cover_size = fh - 34.;
            let cover = div()
                .flex_none()
                .size(px(cover_size))
                .rounded(px(8.))
                .overflow_hidden()
                .bg(tokens::bg_raised())
                .flex()
                .items_center()
                .justify_center()
                .map(|d| match shown {
                    Some(src) => d.child(
                        img(SharedString::from(crate::image_cache::fit_shown(
                            &src, cover_size, cover_size,
                        )))
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                    ),
                    // no cover came with the link
                    None => d.child(super::menus::icons::icon("music-note", 36., p.fg_muted)),
                });
            let line = |size: f32, height: f32, t: String| {
                div()
                    .w_full()
                    .text_size(px(size))
                    .line_height(px(height))
                    .text_ellipsis()
                    .line_clamp(1)
                    .map(|d| if rtl { d.text_right() } else { d.text_left() })
                    .child(t)
            };
            // "Play here" is the card's button; without it the play sign
            // stands at the end of the line (the left in Arabic)
            let has_here = here.is_some();
            let play_row = div()
                .w_full()
                .flex()
                .items_center()
                .when(rtl, |d| d.flex_row_reverse()) // ltr-ok: mirrored by the message (card_dir)
                .children(here.take())
                .child(div().flex_1())
                .when(!has_here, |d| d.child(play_button(p, 40., group)));
            let body = h_flex() // ltr-ok: mirrored by the message (card_dir)
                .size_full()
                .gap(px(16.))
                .items_start()
                .when(rtl, |d| d.flex_row_reverse())
                .child(cover)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .gap(px(2.))
                        .when(!name.is_empty(), |d| {
                            d.child(
                                line(12., 16., name.clone())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_secondary),
                            )
                        })
                        .when_some(title.clone(), |d, t| {
                            d.child(
                                line(16., 22., t)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary),
                            )
                        })
                        .when_some(words.clone(), |d, w| {
                            d.child(line(13., 18., w).text_color(p.fg_secondary))
                        })
                        .child(div().flex_1())
                        .child(play_row),
                );
            frame
                .p(px(16.))
                .bg(tokens::box_bg())
                .border_1()
                .border_color(tokens::box_border())
                .child(body)
                .into_any_element()
        }
    };
    Some((el, rtl))
}

/// `WatchLarge` (proposal 0040), as a plain icon under the remove X
/// (Maher 2026-12-18: not a boxed button under the player): for a video of
/// a site the video page plays, while its switch (Advanced, "Video tab") is
/// on. It opens large, in a new tab while tabs are on, else in place of the
/// conversation; shown while the message or its player is hovered.
fn watch_large(cx: &EmbedCtx, ix: usize, special: &v0::Special, page: &str) -> Option<AnyElement> {
    let on = crate::logic::stores()
        .lock()
        .settings
        .get_bool("advanced:video_tab")
        == Some(true);
    let video = on
        .then(|| super::pages::video::video_from_embed(special, Some(page)))
        .flatten()?;
    let p = cx.p;
    let tabs = super::tabs::enabled();
    let label = if tabs {
        zrzur_i18n::t("Watch in a new tab")
    } else {
        zrzur_i18n::t("Watch large")
    };
    let state = cx.state.clone();
    let (muted, primary) = (p.fg_muted, p.fg_primary);
    // shown while the message is hovered (its row's group), as the X
    let group = SharedString::from("msg");
    let over_player = super::web_player::pointer_over(&format!("embed:{}:{ix}", cx.key));
    Some(
        div()
            .id(SharedString::from(format!("watch-large:{}:{ix}", cx.key)))
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .opacity(if over_player { 1. } else { 0. })
            .group_hover(group, |d| d.opacity(1.))
            .tooltip(crate::ui::kit::tooltip::tooltip(label.into_owned()))
            .child(Icon::new(L::Play).size(px(16.)).text_color(muted))
            .hover(move |d| d.text_color(primary))
            .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let path = video.path();
                super::pages::video::start_video(&path);
                // asked for: it plays as the page opens
                super::web_player::press_here(&video.player_key());
                if !(tabs && super::tabs::open_path(&path, cx)) {
                    let route = video.route();
                    state.update(cx, |s, cx| s.navigate(route, cx));
                }
            })
            .into_any_element(),
    )
}

// --------------------------------------------------------------- Embed

/// `MessageEmbeds`: every embed the message shows, in order.
pub fn message_embeds(cx: &EmbedCtx, embeds: Option<&[v0::Embed]>) -> Vec<AnyElement> {
    // each sits at the start side of the message (its language: the right
    // for an Arabic message), whatever direction its own words take
    let rtl = cx.rtl;
    let all = embeds.unwrap_or(&[]);
    shown(all)
        .enumerate()
        .filter_map(|(ix, e)| {
            // its place among all the message's embeds (a live progress
            // bar is kept by it)
            let raw = all.iter().position(|x| std::ptr::eq(x, e)).unwrap_or(ix);
            let (el, card_rtl) = embed(cx, ix, raw, e)?;
            // (Maher 2026-12-18) beside a site's player, not over it
            let beside = matches!(e, v0::Embed::Website(w) if w.special.as_ref().is_some_and(|sp| is_player(Some(sp)) && player_alone(sp)));
            let mut corner = (cx.can_remove && !matches!(e, v0::Embed::Text(_))).then(|| remove_corner(cx, ix, card_rtl.is_some_and(|r| r != rtl), beside));
            // beside a player: the X, then "Watch large" under it, one column
            if let v0::Embed::Website(w) = e
                && beside
                && let Some(special) = w.special.as_ref()
                && let Some(page) = w.original_url.as_deref().filter(|u| !u.is_empty()).or(w.url.as_deref())
                && let Some(watch) = watch_large(cx, ix, special, page)
            {
                let (x, at_start) = match corner.take() {
                    Some((x, at_start)) => (Some(x), at_start),
                    None => (None, false),
                };
                corner = Some((v_flex().flex_none().gap(px(2.)).children(x).child(watch).into_any_element(), at_start));
            }
            Some(match corner {
                None => div().flex().w_full().min_w_0().when(rtl, |d| d.justify_end()).child(el).into_any_element(),
                // `Frame`: a row, the X pulled back over the card's end
                // (its start when the card reads the other way)
                Some((corner, at_start)) => {
                    let group = SharedString::from(format!("embed-frame:{}:{ix}", cx.key));
                    let mut row = h_flex().id(group.clone()).group(group).items_start().max_w_full(); // ltr-ok: mirrors by the embed's own direction below
                    row = if at_start { row.child(corner).child(el) } else { row.child(el).child(corner) };
                    div()
                        .flex()
                        .w_full()
                        .min_w_0()
                        .when(rtl, |d| d.justify_end())
                        .child(row.min_w_0().when(rtl, |d| d.flex_row_reverse()))
                        .into_any_element()
                }
            })
        })
        .collect()
}

/// `Corner` + the outlined xs `IconButton`: 32 px, `--z-bg-raised` with
/// `--z-border-subtle`, an X of 16 in `--z-fg-muted` (primary on hover);
/// shown while the card is hovered. A press asks first; with Shift the
/// previews go at once. Returns the element and whether it stands at the
/// card's start.
/// `beside` (a site's player): a plain X just outside the player's top end
/// corner, no box (Maher 2026-12-18: not over the video, not in a square).
fn remove_corner(cx: &EmbedCtx, ix: usize, at_start: bool, beside: bool) -> (AnyElement, bool) {
    let p = cx.p;
    let group = SharedString::from(format!("embed-frame:{}:{ix}", cx.key));
    let (state, channel, message) = (cx.state.clone(), cx.channel.to_owned(), cx.key.to_owned());
    let rtl = cx.rtl;
    // margin-inline-start -38 (end side) or margin-inline-end -38 (start side)
    let pull_left = at_start == rtl;
    let (muted, primary) = (p.fg_muted, p.fg_primary);
    // over a playing player the pointer is on the web page, which GPUI
    // does not see: the player says so (ui/web_player)
    let over_player = super::web_player::pointer_over(&format!("embed:{}:{ix}", cx.key));
    let el = div()
        .relative()
        .flex_none()
        .when(!beside, |d| d.mt(px(6.)))
        .when(!beside && pull_left, |d| d.ml(px(-38.)).mr(px(6.)))
        .when(!beside && !pull_left, |d| d.mr(px(-38.)).ml(px(6.)))
        .when(beside, |d| d.mx(px(2.)))
        .child(
            div()
                .id(SharedString::from(format!("embed-remove:{}:{ix}", cx.key)))
                .size(px(if beside { 24. } else { 32. }))
                .flex()
                .items_center()
                .justify_center()
                .when(!beside, |d| {
                    d.rounded(px(8.))
                        .bg(tokens::bg_raised())
                        .border_1()
                        .border_color(tokens::border_subtle())
                })
                .cursor_pointer()
                .opacity(if over_player { 1. } else { 0. })
                // beside a player: while the message is hovered (its row)
                .group_hover(
                    if beside {
                        SharedString::from("msg")
                    } else {
                        group
                    },
                    |d| d.opacity(1.),
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    zrzur_i18n::t("Remove link previews").into_owned(),
                ))
                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if ev.modifiers.shift {
                        let Some(api) = state.read(cx).api.clone() else {
                            return;
                        };
                        let (ch, m) = (channel.clone(), message.clone());
                        cx.spawn(async move |_| {
                            let _ = crate::runtime::run(
                                async move { api.remove_embeds(&ch, &m).await },
                            )
                            .await;
                        })
                        .detach();
                    } else {
                        crate::ui::modals::message::open_remove_link_previews(
                            window, cx, &state, &channel, &message,
                        );
                    }
                })
                .child(Icon::new(L::X).size(px(16.)).text_color(muted))
                .hover(move |d| d.text_color(primary)),
        )
        .into_any_element();
    (el, at_start)
}

/// `Embed`
fn embed(
    cx: &EmbedCtx,
    ix: usize,
    raw: usize,
    e: &v0::Embed,
) -> Option<(AnyElement, Option<bool>)> {
    let gif = is_gif(e);
    let key = format!("embed:{}:{ix}", cx.key);
    let (image, video): (Option<&v0::Image>, Option<&v0::Video>) = match e {
        v0::Embed::Image(i) => (Some(i), None),
        v0::Embed::Video(v) => (None, Some(v)),
        v0::Embed::Website(w) if gif => (w.image.as_ref(), w.video.as_ref()),
        _ => (None, None),
    };
    // a GIF site's looping video: its picture stands in (no video player)
    if let Some(i) = image {
        let shown = proxied(cx.s, &i.url)?;
        return Some((
            media_box(
                cx,
                key,
                shown,
                i.url.clone(),
                (i.width as f32, i.height as f32),
                gif && video.is_some(),
            ),
            None,
        ));
    }
    if let Some(v) = video {
        return Some((
            video_box(cx, key, v.url.clone(), (v.width as f32, v.height as f32)),
            None,
        ));
    }
    // a site's own player shows alone, not in our card (`Embed`'s match)
    if let v0::Embed::Website(w) = e
        && let Some(special) = w.special.as_ref()
        && is_player(Some(special))
        && player_alone(special)
        && let Some((el, _)) = special_box(cx, key.clone(), w, None)
    {
        // no direction of its own: the remove X stays at the frame's end
        // side of the message (a card's own direction hid it in Arabic)
        return Some((el, None));
    }
    match e {
        v0::Embed::Website(_) | v0::Embed::Text(_) => Some(text_embed(cx, &key, raw, e)),
        _ => None,
    }
}

// ----------------------------------------------------------- TextEmbed

/// Where a card (embed, link card, a bot's card) lays out from, and the
/// direction its lines are ordered in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CardDir {
    /// The start side: the stripe, the author, title, words, fields and
    /// footer line up here, the picture goes to the other end.
    side_rtl: bool,
    /// The direction a line without letters of its own reads in ("0:44 /
    /// 3:39"): the card's own words, as the bot wrote them. (A progress bar
    /// drawn as a bar starts on `side_rtl`, the interface's side.)
    words_rtl: bool,
}

/// (Maher 2026-12-18) A card starts on its message's side
/// ([`message_rtl`], the interface's): from the left in English, an Arabic
/// card too, from the right in Arabic, an English card too. The card's own
/// words only order its letterless lines ("0:44 / 3:39" stays as the bot
/// wrote it).
fn card_dir(message_rtl: bool, words: &str) -> CardDir {
    CardDir {
        side_rtl: message_rtl,
        words_rtl: card_rtl(words).unwrap_or(message_rtl),
    }
}

/// (Maher 2026-12-18, evening) The direction every message lays out in: the
/// interface's. In English everything starts at the left (Arabic words
/// too, each line still read in its own order), in Arabic at the right, so
/// the eye never jumps from side to side: text, files, cards, players and
/// bot components. Replaces the per-message rule of the afternoon (from the
/// message's own words). The one place that decides it.
pub fn message_rtl(ui_rtl: bool) -> bool {
    ui_rtl
}

/// `direction`: the card reads in the direction of its first strong letter.
fn card_rtl(text: &str) -> Option<bool> {
    text.chars().find_map(|c| {
        let u = c as u32;
        let latin = c.is_ascii_alphabetic()
            || (0xC0..=0x24F).contains(&u)
            || (0x370..=0x3FF).contains(&u)
            || (0x400..=0x4FF).contains(&u);
        let rtl = (0x590..=0x8FF).contains(&u)
            || (0xFB1D..=0xFDFF).contains(&u)
            || (0xFE70..=0xFEFF).contains(&u);
        if rtl {
            Some(true)
        } else if latin {
            Some(false)
        } else {
            None
        }
    })
}

/// `fieldRows`: up to three inline fields share a row.
fn field_rows(fields: &[v0::EmbedField]) -> Vec<Vec<&v0::EmbedField>> {
    let mut rows: Vec<Vec<&v0::EmbedField>> = Vec::new();
    for f in fields {
        match rows.last_mut() {
            Some(last) if f.inline && last[0].inline && last.len() < 3 => last.push(f),
            _ => rows.push(vec![f]),
        }
    }
    rows
}

/// The least width of each field in a row, in card units: its name's longest
/// word, so that a small card never breaks a name in the middle of a word.
/// Nothing when the words need more than the row has.
fn field_widths(row: &[&v0::EmbedField], room: f32) -> Vec<f32> {
    // how wide a bold letter of a field's name is, about
    fn letter(c: char) -> f32 {
        match c {
            'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | '!' | '\'' | '|' => 4.5,
            'f' | 't' | 'r' | '(' | ')' | '-' => 6.,
            'm' | 'w' | 'M' | 'W' => 13.,
            c if c.is_uppercase() => 10.,
            // full-width letters may break anywhere
            c if c as u32 >= 0x2E80 => 0.,
            _ => 8.5,
        }
    }
    let need: Vec<f32> = row
        .iter()
        .map(|f| {
            let words: Vec<f32> = f
                .name
                .split_whitespace()
                .map(|w| w.chars().map(letter).sum())
                .collect();
            let widest = words.iter().copied().fold(0., f32::max);
            // the space after a word needs its place too, else it starts
            // the next line
            widest + if words.len() > 1 { 5. } else { 0. }
        })
        .collect();
    let gaps = 8. * row.len().saturating_sub(1) as f32;
    if need.iter().sum::<f32>() + gaps > room {
        return vec![0.; row.len()];
    }
    need
}

fn link_text(
    id: String,
    text: String,
    url: Option<String>,
    size: f32,
    weight: FontWeight,
    colour: gpui::Hsla,
) -> AnyElement {
    let el = div()
        .id(SharedString::from(id))
        .min_w_0()
        .truncate()
        .text_size(px(size))
        .font_weight(weight)
        .text_color(colour);
    // read in its own direction, the ellipsis at its own end, drawn at the
    // card's start (mixed Arabic and Latin titles ran in the wrong order)
    let line = crate::ui::dir_text::name_one(&text);
    match url {
        Some(u) => {
            let shown = text.clone();
            el.cursor_pointer()
                .on_click(move |_, window, cx| {
                    super::link_open::open_user_link(&u, &shown, window, cx)
                })
                .child(line)
                .into_any_element()
        }
        None => el.child(line).into_any_element(),
    }
}

/// The card and the side it starts on (its message's, [`card_dir`]).
fn text_embed(cx: &EmbedCtx, key: &str, raw: usize, e: &v0::Embed) -> (AnyElement, Option<bool>) {
    let p = cx.p;
    let k = card_scale(cx.room);
    SCALE.with(|s| s.set(k));
    let z = move |v: f32| px(v * k);
    // what stands under the words has the card's whole width
    let inner = if cx.room > 0. {
        (cx.room.min(MAX_W) - 32. * k - 1.).max(1.)
    } else {
        0.
    };
    let (website, rich) = match e {
        v0::Embed::Website(w) => (Some(w), None),
        v0::Embed::Text(t) => (None, Some(t)),
        _ => (None, None),
    };
    let title = website
        .and_then(|w| w.title.clone())
        .or_else(|| rich.and_then(|r| r.title.clone()));
    let description = website
        .and_then(|w| w.description.clone())
        .or_else(|| rich.and_then(|r| r.description.clone()));
    let url = website
        .and_then(|w| w.url.clone())
        .or_else(|| rich.and_then(|r| r.url.clone()));
    let colour = website
        .and_then(|w| w.colour.clone())
        .or_else(|| rich.and_then(|r| r.colour.clone()));
    let icon = website
        .and_then(|w| w.icon_url.clone())
        .or_else(|| rich.and_then(|r| r.icon_url.clone()));
    let icon = icon.and_then(|u| proxied(cx.s, &u));
    let fields = rich.and_then(|r| r.fields.clone()).unwrap_or_default();
    let rows = field_rows(&fields);
    // the stripe's colour: the progress bar fills with it too
    let accent = colour.as_deref().and_then(super::chat::css_colour);
    let large = rich.is_some_and(|r| r.image_url.is_some() || r.media.is_some())
        || website.is_some_and(|w| {
            w.video.is_some()
                || w.image
                    .as_ref()
                    .is_some_and(|i| matches!(i.size, v0::ImageSize::Large))
        });
    // a bot's live progress bar (proposal 0050): it replaces the card's
    // text bars (sent for older apps)
    let live = rich.and_then(|_| zrzur_core::embed_progress::get(cx.key, raw));
    let bars = |f: &mut dyn FnMut() -> AnyElement| {
        super::progress_bar::with_card(accent, live.is_some(), f)
    };

    let words = [
        title.clone(),
        Some(
            fields
                .iter()
                .map(|f| f.name.clone())
                .collect::<Vec<_>>()
                .join(" "),
        ),
        rich.and_then(|r| r.footer.as_ref().map(|f| f.text.clone())),
        description.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let CardDir {
        side_rtl: rtl,
        words_rtl,
    } = card_dir(cx.rtl, &words);
    let dir = Some(rtl);
    let row = move || h_flex().when(rtl, |d| d.flex_row_reverse()); // ltr-ok: mirrored by the message (card_dir)
    let align = move |d: gpui::Div| if rtl { d.text_right() } else { d.text_left() };

    let mut content = v_flex()
        .flex_1()
        .min_w_0()
        .gap(z(8.))
        .when(rtl, |d| d.items_end());

    // `Author`
    if let Some(author) = rich.and_then(|r| r.author.as_ref()) {
        let pic = author.icon_url.as_deref().and_then(|u| proxied(cx.s, u));
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(z(8.))
                .min_w_0()
                .when_some(pic, |d, src| {
                    d.child(
                        img(SharedString::from(crate::image_cache::fit_shown(
                            &src, 20., 20.,
                        )))
                        .flex_none()
                        .size(z(20.))
                        .rounded_full()
                        .object_fit(ObjectFit::Cover),
                    )
                })
                .child(link_text(
                    format!("{key}:author"),
                    author.name.clone(),
                    author.url.clone(),
                    14. * k,
                    FontWeight::SEMIBOLD,
                    p.fg_primary,
                )),
        );
    }

    // the site's name and favicon (`InformationRow`, label small)
    if let Some(site) = website.and_then(|w| w.site_name.clone()) {
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(z(8.))
                .when_some(icon.clone(), |d, src| {
                    d.child(
                        img(SharedString::from(crate::image_cache::fit_shown(
                            &src, 14., 14.,
                        )))
                        .flex_none()
                        .size(z(14.)),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(z(11.))
                        .line_height(z(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(site),
                ),
        );
    }

    // `Title`: 15/600, the link colour only for a link
    if let Some(title) = title.clone() {
        let colour = if url.is_some() { p.link } else { p.fg_primary };
        let text = if rich.is_some() {
            markdown_shortcodes(&title)
        } else {
            title
        };
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(z(8.))
                .when_some(icon.clone().filter(|_| website.is_none()), |d, src| {
                    d.child(
                        img(SharedString::from(crate::image_cache::fit_shown(
                            &src, 14., 14.,
                        )))
                        .flex_none()
                        .size(z(14.)),
                    )
                })
                .child(title_lines(
                    format!("{key}:title"),
                    text,
                    url.clone(),
                    colour,
                    rtl,
                    k,
                )),
        );
    }

    // `Description`: 14/20; a bot's is Markdown
    if let Some(d) = description.clone().filter(|d| !d.is_empty()) {
        let el = if rich.is_some() {
            let doc = zrzur_markdown::parse(&d);
            let ctx = Ctx {
                store: &cx.s.store,
                server: cx.server,
                p,
                key: &format!("{key}:desc"),
            };
            let el = bars(&mut || {
                markdown::with_start_side(rtl, || {
                    markdown::with_block_dir(words_rtl, || markdown::render(&ctx, &doc))
                })
            });
            long_description(cx, key, &d, el)
        } else {
            align(div().w_full().text_size(z(14.)).line_height(z(20.)))
                .child(crate::ui::dir_text::auto_at(&d, rtl))
                .into_any_element()
        };
        content = content.child(el);
    }

    // the live bar, under the words; it moves by itself
    if let Some(progress) = live {
        content = content.child(bars(&mut || super::progress_bar::live(p, progress, rtl)));
    }

    // `FieldRow`s: gap 8 between rows and between fields
    for (r, fs) in rows.iter().enumerate() {
        let mut line = row().w_full().items_start().gap(z(8.));
        let beside = if rich.is_some_and(|r| r.thumbnail.is_some() || r.thumbnail_url.is_some()) {
            88. + 16.
        } else {
            0.
        };
        let least = field_widths(fs, inner / k - beside);
        for (i, f) in fs.iter().enumerate() {
            let doc = zrzur_markdown::parse(&f.value);
            let ctx = Ctx {
                store: &cx.s.store,
                server: cx.server,
                p,
                key: &format!("{key}:f{r}:{i}"),
            };
            // the field's lines read in one direction (name and value),
            // from its first strong letter, else the card's words'; both
            // start on the card's side
            let frtl = card_rtl(&format!("{} {}", f.name, f.value)).unwrap_or(words_rtl);
            let name = align(
                div()
                    .text_size(z(14.))
                    .line_height(z(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary),
            );
            line =
                line.child(
                    v_flex()
                        // up to three side by side, each the same share
                        .min_w(z(least[i]))
                        .flex_1()
                        .gap(z(2.))
                        .child(name.child(crate::ui::dir_text::auto(markdown_shortcodes(&f.name))))
                        .child(div().text_size(z(14.)).line_height(z(20.)).child(bars(
                            &mut || {
                                markdown::with_start_side(rtl, || {
                                    markdown::with_fixed_dir(frtl, || markdown::render(&ctx, &doc))
                                })
                            },
                        ))),
                );
        }
        content = content.child(line);
    }

    // the small picture stands beside everything above; the large one and the
    // footer have the card's whole width
    let head = std::mem::replace(
        &mut content,
        v_flex()
            .w_full()
            .min_w_0()
            .gap(z(8.))
            .when(rtl, |d| d.items_end()),
    );

    // `Attachment` for a bot's uploaded file (`embed.media`): the web shows
    // it in the card; here the card stayed empty (Sanad's posts on Zrzur
    // Team, Maher 2026-12-17). A picture opens the viewer, a song or video
    // plays, anything else is a row that opens the file.
    if let Some(file) = rich.and_then(|r| r.media.as_ref())
        && let Some(src) = crate::ui::avatar::file_url(cx.s, file)
    {
        let el: AnyElement = if matches!(file.metadata, v0::Metadata::Image { .. })
            || file.content_type.starts_with("image/")
        {
            let (w, h) = within(inner, super::chat::fit_message_media(&file.metadata));
            let viewer = Viewer::file(cx.s, file, Some(cx.channel));
            let on_view = cx.on_view.clone();
            div()
                .id(SharedString::from(format!("{key}:media")))
                .flex_none()
                .w(px(w))
                .h(px(h))
                .max_w_full()
                .rounded(z(10.))
                .overflow_hidden()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(v) = viewer.clone() {
                        on_view(v, window, cx);
                    }
                })
                .child(
                    img(SharedString::from(crate::image_cache::fit_shown(
                        &src, w, h,
                    )))
                    .size_full()
                    .rounded(z(10.))
                    .object_fit(ObjectFit::Contain),
                )
                .into_any_element()
        } else if let Some(player) = super::messages::media::attachment(file, &src, p, cx.app) {
            player
        } else {
            let open = format!("{src}/original");
            row()
                .id(SharedString::from(format!("{key}:media")))
                .min_w_0()
                .gap(z(8.))
                .items_center()
                .cursor_pointer()
                .text_size(z(14.))
                .text_color(p.fg_primary)
                .child(
                    div()
                        .flex_none()
                        .child(super::chat::icons::icon("file", 20., p.fg_muted)),
                )
                .child(div().min_w_0().truncate().child(file.filename.clone()))
                .on_click(move |_, window, cx| super::link_open::open_file_link(&open, window, cx))
                .into_any_element()
        };
        content = content.child(el);
    }

    // a bot's picture (`EmbedImage`: at most 320 high, radius 10)
    if let Some(src) = rich
        .and_then(|r| r.image_url.as_deref())
        .and_then(|u| proxied(cx.s, u))
    {
        content = content.child(if cx.holds(&src) {
            held_tile(
                cx,
                format!("{key}:image"),
                src,
                false,
                false,
                Some((320., 120.)),
            )
        } else {
            img(SharedString::from(crate::image_cache::fit_shown(
                &src, 440., 320.,
            )))
            .max_w_full()
            .max_h(z(320.))
            .rounded(z(10.))
            .into_any_element()
        });
    }

    // the site's media: its player (Apple Music, a site off the player
    // list), else its video, else its large picture
    if let Some(w) = website {
        if is_player(w.special.as_ref()) {
            if let Some((el, _)) = special_box(cx, format!("{key}:player"), w, None) {
                content = content.child(el);
            }
        } else if let Some(v) = w.video.as_ref() {
            content = content.child(video_box(
                cx,
                format!("{key}:video"),
                v.url.clone(),
                (v.width as f32, v.height as f32),
            ));
        } else if let Some(i) = w
            .image
            .as_ref()
            .filter(|i| matches!(i.size, v0::ImageSize::Large))
            && let Some(shown) = proxied(cx.s, &i.url)
        {
            content = content.child(media_box(
                cx,
                format!("{key}:media"),
                shown,
                i.url.clone(),
                (i.width as f32, i.height as f32),
                false,
            ));
        }
    }

    // `Footer`: 12px, icon 20, "text · time"
    if let Some(r) = rich
        && (r.footer.is_some() || r.timestamp.is_some())
    {
        let mut words = r
            .footer
            .as_ref()
            .map(|f| f.text.clone())
            .unwrap_or_default();
        if let Some(ts) = &r.timestamp {
            if !words.is_empty() {
                words.push_str(" • ");
            }
            words
                .push_str(&super::chat::calendar_ms(ts.to_unix_timestamp_ms()).unwrap_or_default());
        }
        let pic = r
            .footer
            .as_ref()
            .and_then(|f| f.icon_url.as_deref())
            .and_then(|u| proxied(cx.s, u));
        content = content.child(
            row()
                .items_center()
                .gap(z(8.))
                .text_size(z(12.))
                .text_color(p.fg_muted)
                .w_full()
                .min_w_0()
                .when_some(pic, |d, src| {
                    d.child(
                        img(SharedString::from(crate::image_cache::fit_shown(
                            &src, 20., 20.,
                        )))
                        .flex_none()
                        .size(z(20.))
                        .rounded_full()
                        .object_fit(ObjectFit::Cover),
                    )
                })
                // a long footer wraps inside the card (it ran off its edge)
                // in its own direction: "الأذكار: حصن المسلم" keeps its colon
                .child(
                    align(div().flex_1().min_w_0())
                        .child(crate::ui::dir_text::auto_at(&words, rtl)),
                ),
        );
    }

    // the small picture beside the words (`PreviewImage`, at most 88): whole,
    // in its own shape, never cut to a square
    let side = 88. * k;
    let thumb: Option<AnyElement> = if let Some(file) = rich.and_then(|r| r.thumbnail.as_ref()) {
        crate::ui::avatar::file_url(cx.s, file).map(|src| {
            let viewer = Viewer::file(cx.s, file, Some(cx.channel));
            let on_view = cx.on_view.clone();
            div()
                .id(SharedString::from(format!("{key}:thumb")))
                .flex_none()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(v) = viewer.clone() {
                        on_view(v, window, cx);
                    }
                })
                .child(
                    img(SharedString::from(crate::image_cache::fit_shown(
                        &src, 88., 88.,
                    )))
                    .w(px(side))
                    .max_h(px(side))
                    .rounded(z(6.))
                    .object_fit(ObjectFit::ScaleDown),
                )
                .into_any_element()
        })
    } else if let Some(src) = rich
        .and_then(|r| r.thumbnail_url.as_deref())
        .and_then(|u| proxied(cx.s, u))
    {
        Some(if cx.holds(&src) {
            held_tile(
                cx,
                format!("{key}:thumb"),
                src,
                false,
                true,
                Some((48., 48.)),
            )
        } else {
            img(SharedString::from(crate::image_cache::fit_shown(
                &src, 88., 88.,
            )))
            .flex_none()
            .w(px(side))
            .max_h(px(side))
            .rounded(z(6.))
            .object_fit(ObjectFit::ScaleDown)
            .into_any_element()
        })
    } else if let Some(w) = website
        && let Some(i) = w
            .image
            .as_ref()
            .filter(|i| matches!(i.size, v0::ImageSize::Preview))
        && w.video.is_none()
        && !is_player(w.special.as_ref())
        && let Some(src) = proxied(cx.s, &i.url)
    {
        Some(if cx.holds(&i.url) {
            held_tile(
                cx,
                format!("{key}:thumb"),
                i.url.clone(),
                false,
                true,
                Some((48., 48.)),
            )
        } else {
            img(SharedString::from(crate::image_cache::fit_shown(
                &src, 88., 88.,
            )))
            .flex_none()
            .w(px(side))
            .max_h(px(side))
            .rounded(z(6.))
            .object_fit(ObjectFit::ScaleDown)
            .into_any_element()
        })
    } else {
        None
    };

    // whether anything stands under the words and the small picture
    let more = rich.is_some_and(|r| {
        r.media.is_some() || r.image_url.is_some() || r.footer.is_some() || r.timestamp.is_some()
    }) || (website.is_some() && large)
        || website.is_some_and(|w| is_player(w.special.as_ref()));
    // the measures people know from other chats (Maher, 2026-12-31): 16 all
    // round, as wide as its large picture (432) or up to 516 for words, the
    // corners of a bot's card, and always a stripe, grey without a colour.
    // (Maher 2026-12-16: in the narrow side chat a card ran off the right
    // edge) never wider than the message column: it is drawn smaller with it
    let framed = row()
        .relative()
        .flex_shrink(1.)
        .min_w_0()
        .max_w(px(if large { LARGE_W } else { MAX_W }))
        .items_start()
        .p(z(16.))
        .rounded(px(CARD_RADIUS))
        // no border under the stripe: GPUI draws borders over the children
        .border_t_1()
        .border_b_1()
        .map(|d| if rtl { d.border_l_1() } else { d.border_r_1() })
        .bg(tokens::box_bg())
        .border_color(tokens::box_border())
        .text_color(p.fg_secondary)
        .text_size(z(13.))
        .line_height(z(20.))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(z(8.))
                .child(
                    row()
                        .w_full()
                        .min_w_0()
                        .items_start()
                        .gap(z(16.))
                        .child(head)
                        .children(thumb),
                )
                .when(more, |d| d.child(content)),
        )
        .child({
            let stripe = crate::ui::kit::shape::start_stripe_dir(
                4.,
                accent.unwrap_or_else(tokens::border_strong),
                CARD_RADIUS,
                1.,
                rtl,
            );
            if rtl {
                stripe.right_0()
            } else {
                stripe.left_0()
            }
        });
    SCALE.with(|s| s.set(1.));
    (framed.into_any_element(), dir)
}

/// A card's width for words, and with a large picture.
const MAX_W: f32 = 516.;
const LARGE_W: f32 = 432.;

/// A card's title: all its words, on as many lines as it takes.
fn title_lines(
    id: String,
    text: String,
    url: Option<String>,
    colour: gpui::Hsla,
    rtl: bool,
    k: f32,
) -> AnyElement {
    let el = div()
        .id(SharedString::from(id))
        .flex_1()
        .min_w_0()
        .text_size(px(16. * k))
        .line_height(px(20. * k))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colour)
        .when(rtl, |d| d.text_right())
        .child(crate::ui::dir_text::auto_at(&text, rtl));
    match url {
        Some(u) => el
            .cursor_pointer()
            .on_click(move |_, window, cx| super::link_open::open_user_link(&u, &text, window, cx))
            .into_any_element(),
        None => el.into_any_element(),
    }
}

/// An embed's corners: the same as a bot's card (`interactions/components.rs`).
const CARD_RADIUS: f32 = 8.;

/// `LongDescription`: a bot's description longer than this starts folded.
const FOLD_AT: usize = 600;
/// Folded: about twelve lines (`maxHeight: 240px`), fading out over the
/// last 30 % (`mask-image: linear-gradient(black 70%, transparent)`).
const FOLD_HEIGHT: f32 = 240.;

thread_local! {
    /// Long descriptions opened with "Show more" in this session.
    static OPEN_DESCRIPTIONS: std::cell::RefCell<HashSet<String>> = Default::default();
}

fn folds(text: &str) -> bool {
    text.chars().count() > FOLD_AT
}

/// `LongDescription` (TextEmbed.tsx): 14/20; a long one (bots may send up
/// to 4096 characters) starts folded so one card never fills the channel,
/// with "Show more" / "Show less" (12/600, the link colour, 4 above).
fn long_description(cx: &EmbedCtx, key: &str, text: &str, body: AnyElement) -> AnyElement {
    let p = cx.p;
    let body = div()
        .w_full()
        .text_size(px(14.))
        .line_height(px(20.))
        .child(body);
    if !folds(text) {
        return body.into_any_element();
    }
    let id = format!("{key}:desc");
    let open = OPEN_DESCRIPTIONS.with(|o| o.borrow().contains(&id));
    let card = tokens::box_bg();
    let label = if open {
        zrzur_i18n::t("Show less")
    } else {
        zrzur_i18n::t("Show more")
    }
    .into_owned();
    let link = p.link;
    v_flex()
        .w_full()
        .gap(px(4.))
        .child(body.when(!open, |d| {
            d.relative().max_h(px(FOLD_HEIGHT)).overflow_hidden().child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(FOLD_HEIGHT * 0.3))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(card.opacity(0.), 0.),
                        linear_color_stop(card, 1.),
                    )),
            )
        }))
        .child(
            div()
                .id(SharedString::from(format!("{id}:more")))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(link)
                .cursor_pointer()
                .hover(|d| d.underline())
                .on_click(move |_, window, _| {
                    OPEN_DESCRIPTIONS.with(|o| {
                        let mut o = o.borrow_mut();
                        if !o.remove(&id) {
                            o.insert(id.clone());
                        }
                    });
                    window.refresh();
                })
                .child(label),
        )
        .into_any_element()
}

/// `renderSimpleMarkdown` for titles and field names: emoji shortcodes.
fn markdown_shortcodes(text: &str) -> String {
    markdown::shortcodes(&zrzur_markdown::parse(text).plain_text()).into_owned()
}

/// Development: `panel-preview embed-progress` draws bot cards with
/// progress bars, in both directions: a music bot's text bar (Melzo's
/// format), a live bar that moves by itself and a paused one. Local cards,
/// never sent.
pub fn dev_progress_preview(state: Entity<AppState>, cx: &mut App) -> gpui::AnyView {
    use zrzur_core::embed_progress::{Progress, set};
    const KEY: &str = DEMO_KEY;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    set(
        KEY,
        1,
        Progress {
            started_at: now - 44_000,
            duration_ms: 219_000,
            paused_at: None,
        },
    );
    set(
        KEY,
        2,
        Progress {
            started_at: now - 150_000,
            duration_ms: 3_723_000,
            paused_at: Some(now - 20_000),
        },
    );
    let embed = |v: serde_json::Value| serde_json::from_value::<v0::Embed>(v).expect("demo embed");
    let field = |n: &str, v: &str| serde_json::json!({ "name": n, "value": v, "inline": true });
    let embeds = vec![
        embed(serde_json::json!({
            "type": "Text", "title": "Now playing", "colour": "#DCE775",
            "description": "**Saif Amer – Aybaah (Exclusive Audio)**\nHGuitaraStudio - حيدر كيتارا\n\n`▬▬▬●▬▬▬▬▬▬▬▬▬`\n`0:44 / 3:39`",
            "fields": [field("Requested by", "Maher"), field("Volume", "80%"), field("Loop", "off")]
        })),
        embed(serde_json::json!({
            "type": "Text", "title": "Live progress", "colour": "#7C5CFF",
            "description": "يتحرك الشريط وحده كل ثانية\n`▬▬🔘▬▬▬▬▬▬▬ 0:44/3:39`"
        })),
        embed(
            serde_json::json!({ "type": "Text", "title": "Paused", "description": "A long stream, paused." }),
        ),
        embed(serde_json::json!({
            "type": "Text", "title": "Other formats",
            "description": "`━━━━━━●──────────` [1:05/2:52]\n▰▰▰▰▱▱▱▱▱▱\n⏸ ■■■■■■□□□□ 2:00 | 4:00\n───── not a bar ─────"
        })),
    ];
    gpui::AppContext::new(cx, |_| Preview {
        state,
        embeds,
        event: None,
    })
    .into()
}

const DEMO_KEY: &str = "embed-progress-demo";

/// Demo cards in both directions (debug windows; nothing is sent).
struct Preview {
    state: Entity<AppState>,
    embeds: Vec<v0::Embed>,
    event: Option<crate::ui::pages::event_links::EventLink>,
}
impl gpui::Render for Preview {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let event = self
            .event
            .clone()
            .map(|link| crate::ui::pages::event_links::event_link_card(&self.state, &link, cx));
        let p = crate::ui::colors(cx);
        let s = self.state.read(cx);
        let side = |rtl: bool| {
            let ecx = EmbedCtx {
                s,
                channel: "",
                key: DEMO_KEY,
                server: None,
                p: &p,
                on_view: Rc::new(|_, _, _| {}),
                on_menu: Rc::new(|_, _, _, _| {}),
                state: self.state.clone(),
                held: None,
                can_remove: false,
                app: cx,
                rtl,
                room: 0.,
            };
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(12.))
                .children(message_embeds(&ecx, Some(&self.embeds)))
        };
        h_flex() // ltr-ok: both directions side by side
            .p(px(24.))
            .gap(px(32.))
            .size_full()
            .items_start()
            .text_color(p.fg_primary)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .children(event)
                    .child(side(false)),
            )
            .child(side(true))
    }
}

/// Embeds and an event's card side by side with other chats' (debug builds;
/// the pictures are those of a server the account is in).
pub fn dev_narrow_preview(state: Entity<AppState>, cx: &mut App) -> gpui::AnyView {
    use serde_json::json;
    struct Small(Entity<AppState>, Vec<v0::Embed>, v0::Message);
    impl gpui::Render for Small {
        fn render(
            &mut self,
            _window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let p = crate::ui::colors(cx);
            let s = self.0.read(cx);
            let one = |width: f32, rtl: bool| {
                let ecx = EmbedCtx {
                    s,
                    channel: "",
                    key: DEMO_KEY,
                    server: None,
                    p: &p,
                    on_view: Rc::new(|_, _, _| {}),
                    on_menu: Rc::new(|_, _, _, _| {}),
                    state: self.0.clone(),
                    held: None,
                    can_remove: false,
                    app: cx,
                    rtl,
                    room: width,
                };
                v_flex()
                    .flex_none()
                    .w(px(width))
                    .gap(px(8.))
                    .children(message_embeds(&ecx, Some(&self.1)))
                    .children(crate::ui::interactions::message_components(
                        &self.0, &self.2, rtl, cx,
                    ))
            };
            h_flex() // ltr-ok: a preview for developers, sizes side by side
                .p(px(24.))
                .gap(px(28.))
                .size_full()
                .flex_wrap()
                .items_start()
                .text_color(p.fg_primary)
                .children([
                    one(230., false),
                    one(270., false),
                    one(270., true),
                    one(380., false),
                    one(540., false),
                ])
        }
    }
    let now = now_ms_here();
    let picture = state
        .read(cx)
        .store
        .servers
        .values()
        .find_map(|s| s.icon.clone())
        .and_then(|i| serde_json::to_value(i).ok());
    let card: v0::Embed = serde_json::from_value(json!({
        "type": "Text", "title": "A song with quite a long title [Official Video]", "url": "https://example.org/", "colour": "#D9F26B",
        "author": { "name": "Now playing" }, "description": "The band - الفرقة", "thumbnail": picture.clone(), "media": picture,
        "fields": [
            { "name": "Requested by", "value": "Lina", "inline": true },
            { "name": "Volume", "value": "80%", "inline": true },
            { "name": "Loop", "value": "off", "inline": true }
        ],
        "footer": { "text": "YouTube" }
    }))
    .expect("demo card");
    zrzur_core::embed_progress::set(
        DEMO_KEY,
        0,
        zrzur_core::embed_progress::Progress {
            started_at: now - 44_000,
            duration_ms: 219_000,
            paused_at: None,
        },
    );
    let button = |id: &str, emoji: &str, style: &str| json!({ "type": "Button", "style": style, "emoji": emoji, "custom_id": id });
    let message: v0::Message = serde_json::from_value(json!({
        "_id": DEMO_KEY, "channel": "demo", "author": "demo",
        "components": [
            { "type": "ActionRow", "components": [button("a", "⏮️", "Secondary"), button("b", "⏸️", "Primary"), button("c", "⏭️", "Secondary"), button("d", "⏹️", "Danger"), button("e", "❤️", "Secondary")] },
            { "type": "ActionRow", "components": [button("f", "🔁", "Secondary"), button("g", "🔀", "Secondary"), button("h", "🔉", "Secondary"), button("i", "🔊", "Secondary"), button("j", "📜", "Secondary")] }
        ]
    }))
    .expect("demo message");
    gpui::AppContext::new(cx, |_| Small(state, vec![card], message)).into()
}

fn now_ms_here() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn dev_cards_preview(state: Entity<AppState>, cx: &mut App) -> gpui::AnyView {
    use serde_json::json;
    let embed = |v: serde_json::Value| serde_json::from_value::<v0::Embed>(v).expect("demo embed");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let at = |ms: i64| iso8601(ms);
    let (server, name, me, banner) = {
        let s = state.read(cx);
        let found = s
            .store
            .servers
            .values()
            .find(|sv| sv.banner.is_some())
            .or_else(|| s.store.servers.values().next());
        (
            found.map(|sv| sv.id.clone()).unwrap_or_default(),
            found.map(|sv| sv.name.clone()).unwrap_or_default(),
            s.store.me.clone().unwrap_or_default(),
            found
                .and_then(|sv| sv.banner.clone())
                .and_then(|b| serde_json::to_value(b).ok()),
        )
    };
    let embeds = vec![
        embed(json!({
            "type": "Text", "title": "20$", "colour": "#4263EB",
            "description": "The Giveaway Has Ended!\nThank you to everyone who participated. Stay tuned for the winner announcement!",
            "footer": { "text": "Ended • 753 entries" }, "timestamp": at(now - 86_400_000)
        })),
        embed(json!({
            "type": "Website", "url": "https://example.org/", "site_name": "Example - Network", "title": "Example - Network",
            "description": "A creative network for designers, developers and content creators to connect, showcase their work and grow together."
        })),
        embed(json!({
            "type": "Text", "title": "تم فتح الدعم", "colour": "#4B4DED", "media": banner.clone(),
            "description": "تم فتح الدعم الآن، ويمكنكم طلب المساعدة من فريق الإدارة.\nسيكون الدعم متاحًا من **12:00 مساءً** حتى **12:00 صباحًا**."
        })),
    ];
    let id = "01J0000000000000000000000B".to_owned();
    let event = json!({
        "_id": id, "server": server, "creator": me, "title": "New Style", "status": "Scheduled", "starts_at": at(now + 3 * 3_600_000),
        "description": "A New Year, A New Beginning. Join us as we welcome 2027 with fresh opportunities and creative beginnings.",
        "place": { "type": "External", "location": name }, "cover": banner, "interested_count": 6, "counts": { "going": 4, "maybe": 2 }
    });
    crate::ui::pages::events::shared_store(cx).update(cx, |s, _| s.put(event, None, None));
    let link = crate::ui::pages::event_links::EventLink {
        server: Some(server),
        id: Some(id),
        share: None,
    };
    gpui::AppContext::new(cx, |_| Preview {
        state,
        embeds,
        event: Some(link),
    })
    .into()
}

fn iso8601(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_name_keeps_its_words_whole_while_the_row_has_room() {
        let f = |name: &str| v0::EmbedField {
            name: name.into(),
            value: "x".into(),
            inline: true,
        };
        let (a, b, c) = (f("Requested by"), f("Volume"), f("Loop"));
        let w = field_widths(&[&a, &b, &c], 300.);
        assert!(w[0] > w[1] && w[1] > w[2] && w[2] > 30., "{w:?}");
        // the smallest chat with a picture beside the words: 230 px at 70 %
        assert_eq!(field_widths(&[&a, &b, &c], 191.), w);
        // no room for all of them: equal columns
        assert_eq!(field_widths(&[&a, &b, &c], 120.), vec![0.; 3]);
        let long = f(&"a".repeat(80));
        assert_eq!(field_widths(&[&long], 300.), vec![0.]);
    }

    #[test]
    fn a_card_is_drawn_smaller_in_a_small_room() {
        assert_eq!(card_scale(card_room(0.)), 1., "not measured yet");
        assert_eq!(card_scale(card_room(368.)), 0.75, "the chat beside a call");
        assert!((card_scale(399.) - 0.95).abs() < 0.001);
        assert!((card_scale(345.) - 0.85).abs() < 0.001);
        assert_eq!(card_scale(400.), 1.);
        assert_eq!(card_scale(250.), 0.75);
        assert_eq!(card_scale(230.), 0.7);
        assert_eq!(card_scale(card_room(900.)), 1.);
        assert_eq!(within(200., (400., 300.)), (200., 150.));
        assert_eq!(within(0., (400., 300.)), (400., 300.));
    }

    #[test]
    fn the_interface_decides_where_a_card_starts() {
        // English interface: an Arabic card starts on the left and still
        // reads right to left
        assert_eq!(
            card_dir(message_rtl(false), "الأذكار: حصن المسلم"),
            CardDir {
                side_rtl: false,
                words_rtl: true
            }
        );
        // Arabic interface: an English card starts on the right; its
        // letterless lines ("0:44 / 3:39", the progress bar) stay in the
        // bot's left-to-right order
        assert_eq!(
            card_dir(
                message_rtl(true),
                "Now playing Requested by Volume Loop 0:44 / 3:39"
            ),
            CardDir {
                side_rtl: true,
                words_rtl: false
            }
        );
        // same language: nothing to choose
        assert_eq!(
            card_dir(message_rtl(true), "مرحبا"),
            CardDir {
                side_rtl: true,
                words_rtl: true
            }
        );
        assert_eq!(
            card_dir(message_rtl(false), "Hello"),
            CardDir {
                side_rtl: false,
                words_rtl: false
            }
        );
        // no letters at all: the interface's direction for both
        assert_eq!(
            card_dir(message_rtl(true), "0:44 / 3:39 ▬▬●▬▬"),
            CardDir {
                side_rtl: true,
                words_rtl: true
            }
        );
        assert_eq!(
            card_dir(message_rtl(false), "▬●▬"),
            CardDir {
                side_rtl: false,
                words_rtl: false
            }
        );
    }

    #[test]
    fn every_message_takes_the_interfaces_direction() {
        // (Maher 2026-12-18, evening) one side for everything: the
        // message's own words no longer decide
        assert!(!message_rtl(false));
        assert!(message_rtl(true));
    }

    fn image(url: &str) -> v0::Embed {
        v0::Embed::Image(v0::Image {
            url: url.into(),
            width: 10,
            height: 10,
            size: v0::ImageSize::Large,
        })
    }

    #[test]
    fn long_descriptions_fold_as_the_web() {
        assert!(!folds(&"a".repeat(600)));
        assert!(folds(&"a".repeat(601)));
        // characters, not bytes: 400 Arabic letters are 800 bytes
        assert!(!folds(&"ب".repeat(400)));
    }

    #[test]
    fn field_rows_as_the_web() {
        let f = |name: &str, inline: bool| v0::EmbedField {
            name: name.into(),
            value: "v".into(),
            inline,
        };
        let fields = [
            f("a", true),
            f("b", true),
            f("c", true),
            f("d", true),
            f("e", false),
            f("g", true),
            f("h", true),
        ];
        let names: Vec<Vec<&str>> = field_rows(&fields)
            .iter()
            .map(|r| r.iter().map(|x| x.name.as_str()).collect())
            .collect();
        // three inline at most, a non-inline field alone, inline after it starts a new row
        assert_eq!(
            names,
            vec![vec!["a", "b", "c"], vec!["d"], vec!["e"], vec!["g", "h"]]
        );
        assert!(field_rows(&[]).is_empty());
    }

    #[test]
    fn gifs() {
        assert!(is_gif(&image("https://media.tenor.com/abc/x.gif")));
        assert!(is_gif(&image("https://media2.giphy.com/media/x/giphy.gif")));
        assert!(!is_gif(&image("https://example.com/x.gif")));
        assert!(is_only_media(
            "https://example.com/x.png",
            Some(&[image("https://example.com/x.png")])
        ));
        assert!(!is_only_media(
            "look https://example.com/x.png",
            Some(&[image("https://example.com/x.png")])
        ));
    }

    fn player(provider: &str, embed_url: &str, width: u32, height: u32) -> v0::Special {
        v0::Special::Player {
            provider: provider.into(),
            embed_url: embed_url.into(),
            width,
            height,
        }
    }

    #[test]
    fn player_sizes_as_the_web() {
        use PlayerLook::*;
        let yt = v0::Special::YouTube {
            id: "x".into(),
            creator_name: None,
            creator_url: None,
            timestamp: None,
        };
        assert_eq!(player_layout(&yt, None), Some((Video, 1280., 720.)));
        let tall = v0::Video {
            url: String::new(),
            width: 720,
            height: 1280,
        };
        assert_eq!(player_layout(&yt, Some(&tall)), Some((Video, 720., 1280.)));
        let twitch = v0::Special::Twitch {
            content_type: v0::TwitchType::Channel,
            id: "x".into(),
        };
        assert_eq!(
            player_layout(&twitch, Some(&tall)),
            Some((Video, 1280., 720.))
        );
        assert_eq!(
            player_layout(&v0::Special::Streamable { id: "x".into() }, None),
            Some((Video, 1280., 720.))
        );
        assert_eq!(
            player_layout(
                &v0::Special::Spotify {
                    content_type: "track".into(),
                    id: "x".into()
                },
                None
            ),
            Some((Music, 420., 152.))
        );
        assert_eq!(
            player_layout(
                &v0::Special::Spotify {
                    content_type: "album".into(),
                    id: "x".into()
                },
                None
            ),
            Some((Music, 420., 352.))
        );
        assert_eq!(
            player_layout(&v0::Special::Soundcloud, None),
            Some((Music, 480., 460.))
        );
        let bandcamp = v0::Special::Bandcamp {
            content_type: v0::BandcampType::Album,
            id: "x".into(),
        };
        assert_eq!(player_layout(&bandcamp, None), Some((Music, 1280., 720.)));
        let song = v0::Special::AppleMusic {
            album_id: "1".into(),
            track_id: Some("2".into()),
        };
        let album = v0::Special::AppleMusic {
            album_id: "1".into(),
            track_id: None,
        };
        assert_eq!(player_layout(&song, None), Some((Music, 450., 175.)));
        assert_eq!(player_layout(&album, None), Some((Music, 450., 450.)));
        let kick = player("Kick", "https://player.kick.com/maherco", 1280, 720);
        assert_eq!(player_layout(&kick, None), Some((Video, 1280., 720.)));
        assert_eq!(
            player_layout(
                &player(
                    "Deezer",
                    "https://widget.deezer.com/widget/dark/track/1",
                    420,
                    152
                ),
                None
            ),
            Some((Music, 420., 152.))
        );
        assert_eq!(
            player_layout(
                &player("Vimeo", "https://player.vimeo.com/video/1", 0, 0),
                None
            ),
            Some((Video, 1280., 720.))
        );
        // plain cards on the web
        let ls = v0::Special::Lightspeed {
            content_type: v0::LightspeedType::Channel,
            id: "x".into(),
        };
        assert!(!is_player(Some(&ls)));
        assert_eq!(player_layout(&ls, None), None);
        assert_eq!(player_layout(&v0::Special::GIF, None), None);
        // fitted as `fitMessageMedia`: a 16:9 player is 420 x 236
        let (w, h) = fit(1280., 720.);
        assert_eq!((w.round(), h.round()), (420., 236.));
        assert_eq!(fit(420., 355.), (420., 355.));
    }

    #[test]
    fn player_alone_or_in_the_card() {
        let yt = v0::Special::YouTube {
            id: "x".into(),
            creator_name: None,
            creator_url: None,
            timestamp: None,
        };
        assert!(player_alone(&yt));
        assert!(player_alone(&v0::Special::Spotify {
            content_type: "track".into(),
            id: "x".into()
        }));
        assert!(player_alone(&player(
            "Kick",
            "https://player.kick.com/maherco",
            1280,
            720
        )));
        // no address in the SDK: inside the card
        assert!(!player_alone(&v0::Special::AppleMusic {
            album_id: "1".into(),
            track_id: None
        }));
        assert!(!player_alone(&player(
            "Kick",
            "https://evil.example/maherco",
            1280,
            720
        )));
        assert!(!player_alone(&player(
            "Kick",
            "http://player.kick.com/maherco",
            1280,
            720
        )));
        assert_eq!(
            player_name(&player("Kick", "https://player.kick.com/x", 1, 1)).as_deref(),
            Some("Kick")
        );
        assert_eq!(
            player_name(&v0::Special::Soundcloud).as_deref(),
            Some("SoundCloud")
        );
    }
}

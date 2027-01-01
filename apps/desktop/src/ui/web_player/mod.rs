//! Sites' own players in a message (YouTube, Twitch, Kick, Spotify,
//! SoundCloud, ...), playing in place as on the web, where `SpecialEmbed`
//! puts the SDK's `embedURL` in an iframe. Here the page runs in a WebView2
//! child window over the message (Windows, `host.rs`); without WebView2
//! (missing runtime, macOS, Linux) the player stays its picture and a click
//! opens the page in the browser (ui/embeds.rs).
//!
//! Threat model. (1) A player page is untrusted code from another company:
//! it runs in WebView2's own browser processes with its own profile folder
//! in the app's data folder, no bridge to the app (no IPC handler, web
//! messages or host objects), no downloads, no permissions (camera,
//! microphone, location, notifications ...), no devtools, menus, browser
//! keys, autofill or script dialogs. (2) Only the SDK's player addresses
//! load: each site's host and path is checked here (the SDK's `PLAYERS`
//! list) and ids must be plain, so a changed or compromised link service
//! cannot put another page in the app. (3) The player sits in the web's
//! own fence: a frame page made here (served from memory at the app's web
//! host, never fetched, no script of its own, a strict CSP) holds it in an
//! iframe with the web's sandbox (scripts and popups only: no forms, no
//! moving the page, no downloads); the top page goes nowhere else, and new
//! windows never open in the app: they go to the person's browser through
//! the link rules (warning for unknown sites), at most one every 2 s.
//! (4) Nothing loads before consent, as the web's "Load": until the site
//! is allowed (or "Always load media players" is on, the default here by
//! Maher's word) and while Save data is on, the player is its picture
//! through our proxy, and a press loads it. (5) Nothing plays by itself:
//! the address turns autoplay off and the frame allows autoplay only for a
//! player just pressed; a player off screen goes quiet.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;

use gpui::{App, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use zrzur_core::models as v0;

#[cfg(windows)]
mod host;

// ------------------------------------------------------------ consent

/// `embedSettings.ts`: "Always load media players from other sites" and the
/// sites allowed with "Load" (kept on this device, as the web's
/// localStorage), plus the players a press loaded in this run.
#[derive(Default, Serialize, Deserialize)]
struct Consent {
    #[serde(default)]
    always: bool,
    #[serde(default)]
    allowed: Vec<String>,
    /// (27.0.1) which default the file was written under: before 2 the
    /// players loaded by default
    #[serde(default)]
    version: u32,
    #[serde(skip)]
    pressed: HashSet<String>,
}

/// (27.0.1, Maher 2026-12-20: no WebView2 by default) files older than this
/// had players on by default: they start again with players off
const CONSENT_VERSION: u32 = 2;

fn consent_file() -> PathBuf {
    crate::session::data_dir().join("media-players.json")
}

fn consent() -> &'static Mutex<Consent> {
    static C: OnceLock<Mutex<Consent>> = OnceLock::new();
    C.get_or_init(|| {
        // (27.0.1, Maher 2026-12-20: "we stopped relying on WebView") no
        // web view unless asked for: a player's card opens the site in the
        // browser; "Always load media players" on the privacy page plays
        // them here again. Each player is a WebView2 (some 150 MB in its
        // own processes), so it is never on by default.
        let mut saved = std::fs::read(consent_file())
            .ok()
            .and_then(|b| serde_json::from_slice::<Consent>(&b).ok())
            .unwrap_or_default();
        if saved.version < CONSENT_VERSION {
            saved.always = false;
            saved.version = CONSENT_VERSION;
            save(&saved);
        }
        Mutex::new(saved)
    })
}

fn save(c: &Consent) {
    if let Ok(json) = serde_json::to_vec(c) {
        let _ = std::fs::write(consent_file(), json);
    }
}

/// `alwaysLoadMediaPlayers()`
pub fn always_load() -> bool {
    consent().lock().always
}

/// `setAlwaysLoadMediaPlayers(value)`
pub fn set_always_load(on: bool) {
    let mut c = consent().lock();
    c.always = on;
    c.version = CONSENT_VERSION;
    save(&c);
}

/// `allowedMediaPlayers()`: the consent keys allowed with "Load"
pub fn allowed_players() -> Vec<String> {
    consent().lock().allowed.clone()
}

/// `forgetMediaPlayers()`
pub fn forget_players() {
    let mut c = consent().lock();
    c.allowed.clear();
    save(&c);
}

/// A press on a player: this one loads and starts, nothing is saved
/// and no other player does; once it closes (`closed`) its picture is back.
pub fn press_here(embed: &str) {
    consent().lock().pressed.insert(embed.to_owned());
}

/// The host closed this player (away for long): its press is over, so coming
/// back to it shows the picture instead of starting it again.
pub fn closed(embed: &str) {
    consent().lock().pressed.remove(embed);
}

/// Whether this player loads now: pressed in this run, or "Always load" is on
/// (and not while saving data). (27.0.1) A site allowed before no longer
/// starts a web view by itself in the chat.
pub fn loads(embed: &str, save_data: bool) -> bool {
    let c = consent().lock();
    c.pressed.contains(embed) || (c.always && !save_data)
}

/// Whether a press loaded this player (its address then asks to start).
pub fn pressed(embed: &str) -> bool {
    consent().lock().pressed.contains(embed)
}

// ------------------------------------------------------- who and where

/// `playerKey`: the consent key, the type, or `Player:<site>` for the
/// sites of the "Player" kind (yes to Vimeo is not yes to TikTok).
pub fn player_key(special: &v0::Special) -> Option<String> {
    Some(match special {
        v0::Special::YouTube { .. } => "YouTube".into(),
        v0::Special::Twitch { .. } => "Twitch".into(),
        v0::Special::Spotify { .. } => "Spotify".into(),
        v0::Special::Soundcloud => "Soundcloud".into(),
        v0::Special::Bandcamp { .. } => "Bandcamp".into(),
        v0::Special::AppleMusic { .. } => "AppleMusic".into(),
        v0::Special::Streamable { .. } => "Streamable".into(),
        v0::Special::Player { provider, .. } => format!("Player:{provider}"),
        _ => return None,
    })
}

/// `playerProvider(key)`: the site's name and the company it talks to.
pub fn provider(key: &str) -> (String, String) {
    if let Some(name) = key.strip_prefix("Player:") {
        let company = match name {
            "TikTok" => "TikTok (ByteDance)",
            "Instagram" => "Instagram (Meta)",
            "Apple Podcasts" => "Apple",
            "Loom" => "Loom (Atlassian)",
            "Steam" => "Steam (Valve)",
            "Facebook" => "Facebook (Meta)",
            other => other,
        };
        return (name.to_owned(), company.to_owned());
    }
    let (name, company) = match key {
        "YouTube" => ("YouTube", "Google"),
        "Twitch" => ("Twitch", "Twitch (Amazon)"),
        "Spotify" => ("Spotify", "Spotify"),
        "Soundcloud" => ("SoundCloud", "SoundCloud"),
        "Bandcamp" => ("Bandcamp", "Bandcamp"),
        "AppleMusic" => ("Apple Music", "Apple"),
        "Streamable" => ("Streamable", "Streamable"),
        other => (other, other),
    };
    (name.to_owned(), company.to_owned())
}

/// An id that goes into an address as it is: letters, digits, `-`, `_`.
fn plain(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `encodeURIComponent`
fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The SDK's `PLAYERS`: each "Player" host with the path of its player and
/// what is set on every address so nothing plays by itself.
fn player_entry(host: &str, path: &str) -> Option<&'static [(&'static str, &'static str)]> {
    let seg = |p: &str| !p.is_empty() && !p.contains('/');
    let digits = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    let set = |s: &str, ok: fn(char) -> bool| !s.is_empty() && s.chars().all(ok);
    match host {
        "player.vimeo.com" => path
            .strip_prefix("/video/")
            .is_some_and(digits)
            .then_some(&[("autoplay", "0"), ("muted", "0")][..]),
        "www.dailymotion.com" => path
            .strip_prefix("/embed/video/")
            .is_some_and(|r| set(r, |c| c.is_ascii_alphanumeric()))
            .then_some(&[("autoplay", "0"), ("queue-autoplay-next", "0")][..]),
        "www.tiktok.com" => (path.strip_prefix("/player/v1/").is_some_and(digits)
            || path.strip_prefix("/embed/v2/").is_some_and(digits))
        .then_some(&[("autoplay", "0"), ("loop", "0")][..]),
        "www.instagram.com" => {
            let r = path
                .strip_prefix("/p/")
                .or_else(|| path.strip_prefix("/reel/"));
            r.and_then(|r| r.strip_suffix("/embed"))
                .is_some_and(|id| set(id, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .then_some(&[][..])
        }
        "widget.deezer.com" => path
            .strip_prefix("/widget/dark/")
            .and_then(|r| r.split_once('/'))
            .is_some_and(|(kind, id)| set(kind, |c| c.is_ascii_lowercase()) && digits(id))
            .then_some(&[("autoplay", "false")][..]),
        "embed.podcasts.apple.com" => {
            let r = path.strip_prefix('/').unwrap_or("");
            let r = match r.split_once('/') {
                Some((cc, rest))
                    if cc.len() == 2
                        && cc.chars().all(|c| c.is_ascii_lowercase())
                        && rest.starts_with("podcast/") =>
                {
                    rest
                }
                _ => r,
            };
            r.starts_with("podcast/").then_some(&[][..])
        }
        "player.kick.com" => path
            .strip_prefix('/')
            .is_some_and(|r| set(r, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .then_some(&[("autoplay", "false")][..]),
        "www.mixcloud.com" => (path == "/widget/iframe/").then_some(&[("autoplay", "0")][..]),
        "embed.tidal.com" => path
            .strip_prefix('/')
            .and_then(|r| r.split_once('/'))
            .is_some_and(|(kind, id)| {
                ["tracks", "albums", "playlists", "videos"].contains(&kind)
                    && set(id, |c| c.is_ascii_alphanumeric() || c == '-')
            })
            .then_some(&[][..]),
        "www.loom.com" => path
            .strip_prefix("/embed/")
            .is_some_and(|r| {
                r.len() == 32
                    && r.chars()
                        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
            })
            .then_some(&[("autoplay", "0")][..]),
        "player.bilibili.com" => (path == "/player.html").then_some(&[("autoplay", "0")][..]),
        "embed.ted.com" => path
            .strip_prefix("/talks/")
            .is_some_and(|r| {
                set(r, |c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
                })
            })
            .then_some(&[][..]),
        "coub.com" => path
            .strip_prefix("/embed/")
            .is_some_and(|r| set(r, |c| c.is_ascii_lowercase() || c.is_ascii_digit()))
            .then_some(&[("autostart", "false"), ("startWithHD", "false")][..]),
        "store.steampowered.com" => path
            .strip_prefix("/widget/")
            .and_then(|r| r.strip_suffix('/'))
            .is_some_and(|r| seg(r) && digits(r))
            .then_some(&[][..]),
        "www.facebook.com" => {
            (path == "/plugins/video.php").then_some(&[("autoplay", "false")][..])
        }
        _ => None,
    }
}

/// `playerAddress`: https on a listed player host and path, with its
/// "don't start" settings; anything else is `None`.
pub fn player_address(address: &str) -> Option<String> {
    let mut url = url::Url::parse(address).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let fixed = player_entry(url.host_str()?, url.path())?;
    for (key, value) in fixed {
        let kept: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(k, _)| k != key)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let mut q = url.query_pairs_mut();
        q.clear();
        for (k, v) in &kept {
            q.append_pair(k, v);
        }
        q.append_pair(key, value);
    }
    Some(url.to_string())
}

/// The app's language as YouTube and Spotify name it: their players speak it
/// too (they took the system's, German buttons in an Arabic app)
pub fn player_language() -> &'static str {
    match zrzur_i18n::locale().code() {
        "ar" => "ar",
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "ru" => "ru",
        "zh-Hans" => "zh-CN",
        _ => "en",
    }
}

/// Spotify's player in the app's language. It knows no address that starts
/// it: `autoplay` is our own mark, read by [`start_script`].
pub fn spotify_address(kind: &str, id: &str, play: bool) -> String {
    format!(
        "https://open.spotify.com/embed/{kind}/{id}?locale={}&autoplay={}",
        player_language(),
        u8::from(play)
    )
}

/// What the frame page says to a pressed player that cannot be started by
/// its address: Spotify's own message (its iframe API), once, when the
/// player says it is ready. One fixed text, it runs in our page only (WebView2
/// adds it to every frame) and answers that player only.
pub fn start_script(address: &str) -> Option<&'static str> {
    (address.starts_with("https://open.spotify.com/embed/") && address.contains("autoplay=1")).then_some(
        "(()=>{if(top!==self)return;const at='https://open.spotify.com';const on=e=>{if(e.origin!==at||!e.data||e.data.type!=='ready')return;\
         const f=document.querySelector('iframe');if(!f||e.source!==f.contentWindow)return;\
         removeEventListener('message',on);e.source.postMessage({command:'play'},at)};addEventListener('message',on)})()",
    )
}

/// The SDK's `embedURL` (and `SpecialEmbed.playerUrl` for Apple Music):
/// the player's own address, from the embed's special content. `page` is
/// the embed's `url` (SoundCloud), `parent` our host name (Twitch).
pub fn address(special: &v0::Special, page: Option<&str>, parent: &str) -> Option<String> {
    Some(match special {
        v0::Special::YouTube { id, timestamp, .. } if plain(id) => {
            let start = timestamp
                .as_deref()
                .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
                .map(|t| format!("&start={t}"))
                .unwrap_or_default();
            format!(
                "https://www.youtube-nocookie.com/embed/{id}?modestbranding=1&autoplay=0{start}&hl={}",
                player_language()
            )
        }
        v0::Special::Twitch { content_type, id } if plain(id) => {
            let kind = match content_type {
                v0::TwitchType::Channel => "channel",
                v0::TwitchType::Video => "video",
                v0::TwitchType::Clip => "clip",
            };
            format!(
                "https://player.twitch.tv/?{kind}={id}&parent={}&autoplay=false",
                encode_component(parent)
            )
        }
        // a person's page has no player at Spotify
        v0::Special::Spotify { content_type, id }
            if plain(content_type) && content_type != "user" && plain(id) =>
        {
            spotify_address(content_type, id, false)
        }
        v0::Special::Soundcloud => {
            let page = page.filter(|p| url::Url::parse(p).is_ok_and(|u| u.scheme() == "https"))?;
            format!(
                "https://w.soundcloud.com/player/?url={}&color=%23FF7F50&auto_play=false&hide_related=false&show_comments=true&show_user=true&show_reposts=false&show_teaser=true&visual=true",
                encode_component(page)
            )
        }
        v0::Special::Bandcamp { content_type, id } if plain(id) => {
            let kind = match content_type {
                v0::BandcampType::Album => "album",
                v0::BandcampType::Track => "track",
            };
            format!(
                "https://bandcamp.com/EmbeddedPlayer/{kind}={id}/size=large/bgcol=181a1b/linkcol=056cc4/tracklist=false/transparent=true/"
            )
        }
        v0::Special::Streamable { id } if plain(id) => {
            format!("https://streamable.com/e/{id}?loop=0&autoplay=0")
        }
        v0::Special::AppleMusic { album_id, track_id } if plain(album_id) => {
            let track = track_id
                .as_deref()
                .filter(|t| plain(t))
                .map(|t| format!("?i={t}"))
                .unwrap_or_default();
            format!("https://embed.music.apple.com/us/album/{album_id}{track}")
        }
        v0::Special::Player { embed_url, .. } => return player_address(embed_url),
        _ => return None,
    })
}

/// `startOnClick`: the address of a player a press loaded, its "don't
/// start" settings turned to "start", so one press plays.
pub fn start_on_click(address: &str) -> String {
    let Ok(mut url) = url::Url::parse(address) else {
        return address.to_owned();
    };
    if url.query().is_none() {
        return address.to_owned();
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| {
            let v = match (k.as_ref(), v.as_ref()) {
                ("autoplay" | "auto_play" | "autostart", "0") => "1".to_owned(),
                ("autoplay" | "auto_play" | "autostart", "false") => "true".to_owned(),
                _ => v.into_owned(),
            };
            (k.into_owned(), v)
        })
        .collect();
    url.query_pairs_mut().clear().extend_pairs(pairs);
    url.to_string()
}

/// The host the players' frame page is served at: the app's own web host
/// (as the web's iframe sits in the app's page, the player sees the app's
/// origin as its embedder: YouTube refuses a player that names none, its
/// error 153; Twitch shows its player only on the `parent` host).
pub fn frame_host(origin: &str) -> Option<String> {
    let u = url::Url::parse(origin).ok()?;
    let host = u.host_str()?;
    let domain = host.contains('.')
        && host.split('.').all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    // a name, not an address (its last label has a letter)
    let named = host
        .rsplit('.')
        .next()
        .is_some_and(|l| l.bytes().any(|b| b.is_ascii_lowercase()));
    (u.scheme() == "https" && u.port().is_none() && domain && named).then(|| host.to_owned())
}

/// The frame page: the web's `<iframe>` of the player, alone. The same
/// fence as the web: scripts and popups only (no forms, no moving the page
/// elsewhere, no downloads), autoplay only for a player just pressed, and
/// the app's origin as the referrer. The page itself holds no script
/// (Spotify's start message is added by the host, [`start_script`]).
/// `https://host[:port]` of a player's address, for the frame page's
/// `frame-src` (none for anything not https)
pub fn player_origin(address: &str) -> Option<String> {
    let rest = address.strip_prefix("https://")?;
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|h| !h.is_empty())?;
    if host.contains('@')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    {
        return None;
    }
    Some(format!("https://{host}"))
}

pub fn frame_page(address: &str, play: bool) -> String {
    let attr = address
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let allow = if play {
        "autoplay; fullscreen; encrypted-media; picture-in-picture; clipboard-write"
    } else {
        "fullscreen; encrypted-media; picture-in-picture; clipboard-write"
    };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta name=\"referrer\" content=\"strict-origin-when-cross-origin\">\
         <style>html,body{{margin:0;height:100%;overflow:hidden;background:transparent}}iframe{{display:block;border:0;width:100%;height:100%}}</style></head>\
         <body><iframe src=\"{attr}\" scrolling=\"no\" allowfullscreen \
         sandbox=\"allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-presentation\" \
         allow=\"{allow}\" referrerpolicy=\"strict-origin-when-cross-origin\"></iframe></body></html>"
    )
}

/// Where a link the player wanted to open goes: an https or http page,
/// through the link rules; nothing else (no `javascript:`, files, apps).
pub fn external_link(to: &str) -> Option<String> {
    let u = url::Url::parse(to).ok()?;
    matches!(u.scheme(), "https" | "http").then(|| u.to_string())
}

// ---------------------------------------------------------- the surface

/// Whether players can play here (WebView2 is there and worked).
pub fn supported() -> bool {
    #[cfg(windows)]
    {
        host::available()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The player itself: fills its frame; the WebView2 window follows this
/// element's place every frame (moved, clipped to the message list, cut
/// around anything drawn over it, hidden when it is not drawn). `corner`:
/// the remove-previews X stands over the top corner on this side (`true`
/// = left).
pub fn surface(embed: String, address: String, corner: Option<bool>) -> impl IntoElement {
    div().absolute().top_0().left_0().size_full().child(
        canvas(
            |bounds, window: &mut Window, _cx: &mut App| {
                window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
            },
            move |bounds, hitbox, window: &mut Window, cx: &mut App| {
                #[cfg(windows)]
                host::seen(
                    host::Seen {
                        embed,
                        address,
                        bounds,
                        mask: window.content_mask().bounds,
                        hitbox,
                        corner,
                    },
                    window,
                    cx,
                );
                #[cfg(not(windows))]
                let _ = (bounds, hitbox, window, cx, embed, address, corner);
            },
        )
        .size_full(),
    )
}

/// Every drawn frame of a window with messages: players that were not
/// drawn in it hide (the chat closed, another page).
pub fn after_frame(window: &mut Window) {
    #[cfg(windows)]
    host::after_frame(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// This player's page has painted (it shows over its place).
pub fn painted(embed: &str) -> bool {
    #[cfg(windows)]
    {
        host::painted(embed)
    }
    #[cfg(not(windows))]
    {
        let _ = embed;
        false
    }
}

/// This player's page did not come (no network, refused): its picture
/// stays, and a press opens the page in the browser.
pub fn failed(embed: &str) -> bool {
    #[cfg(windows)]
    {
        host::failed(embed)
    }
    #[cfg(not(windows))]
    {
        let _ = embed;
        false
    }
}

/// Whether the pointer is over this player (it is over the web page, so
/// GPUI does not see it): the remove-previews X shows, as on the web.
pub fn pointer_over(embed: &str) -> bool {
    #[cfg(windows)]
    {
        host::pointer_over(embed)
    }
    #[cfg(not(windows))]
    {
        let _ = embed;
        false
    }
}

/// The radius of a player's frame (`SizedContent`).
pub const RADIUS: f32 = 10.;

/// The X's square over the player's top corner: 32 at 6 from the edges
/// (`MessageEmbeds` `Corner`, `margin-inline-start: -38px`).
pub fn corner_rect(bounds: gpui::Bounds<Pixels>, left: bool) -> gpui::Bounds<Pixels> {
    use gpui::{point, px, size};
    let x = if left {
        bounds.origin.x + px(6.)
    } else {
        bounds.origin.x + bounds.size.width - px(38.)
    };
    gpui::Bounds::new(point(x, bounds.origin.y + px(6.)), size(px(32.), px(32.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(provider: &str, embed_url: &str) -> v0::Special {
        v0::Special::Player {
            provider: provider.into(),
            embed_url: embed_url.into(),
            width: 1280,
            height: 720,
        }
    }

    /// "Play here" is for one player, for as long as it is open.
    #[test]
    fn a_press_plays_one_player_until_it_is_closed() {
        let (one, other) = ("test:press-one", "test:press-other");
        assert!(!pressed(one));
        press_here(one);
        assert!(pressed(one) && loads(one, false) && loads(one, true));
        assert!(!pressed(other), "the other cards stay pictures");
        closed(one);
        assert!(
            !pressed(one),
            "a closed player does not start again by itself"
        );
    }

    #[test]
    fn addresses_as_the_sdk() {
        let yt = v0::Special::YouTube {
            id: "dQw4w9WgXcQ".into(),
            creator_name: None,
            creator_url: None,
            timestamp: Some("42".into()),
        };
        assert_eq!(
            address(&yt, None, "zrzur.com").as_deref(),
            Some(
                "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?modestbranding=1&autoplay=0&start=42&hl=en"
            )
        );
        let bad = v0::Special::YouTube {
            id: "x/../../evil".into(),
            creator_name: None,
            creator_url: None,
            timestamp: None,
        };
        assert_eq!(address(&bad, None, "zrzur.com"), None);
        let tw = v0::Special::Twitch {
            content_type: v0::TwitchType::Channel,
            id: "xqc".into(),
        };
        assert_eq!(
            address(&tw, None, "zrzur.com").as_deref(),
            Some("https://player.twitch.tv/?channel=xqc&parent=zrzur.com&autoplay=false")
        );
        let sp = v0::Special::Spotify {
            content_type: "playlist".into(),
            id: "37i9dQZF1DXcBWIGoYBM5M".into(),
        };
        assert_eq!(
            address(&sp, None, "zrzur.com").as_deref(),
            Some(
                "https://open.spotify.com/embed/playlist/37i9dQZF1DXcBWIGoYBM5M?locale=en&autoplay=0"
            )
        );
        let person = v0::Special::Spotify {
            content_type: "user".into(),
            id: "spotify".into(),
        };
        assert_eq!(address(&person, None, "zrzur.com"), None);
        let sc = address(
            &v0::Special::Soundcloud,
            Some("https://soundcloud.com/a/b c"),
            "zrzur.com",
        )
        .unwrap();
        assert!(sc.starts_with("https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb%20c&color=%23FF7F50&auto_play=false"));
        assert_eq!(
            address(
                &v0::Special::Soundcloud,
                Some("javascript:alert(1)"),
                "zrzur.com"
            ),
            None
        );
        let bc = v0::Special::Bandcamp {
            content_type: v0::BandcampType::Album,
            id: "123".into(),
        };
        assert_eq!(
            address(&bc, None, "zrzur.com").as_deref(),
            Some(
                "https://bandcamp.com/EmbeddedPlayer/album=123/size=large/bgcol=181a1b/linkcol=056cc4/tracklist=false/transparent=true/"
            )
        );
        assert_eq!(
            address(&v0::Special::Streamable { id: "abc".into() }, None, "z").as_deref(),
            Some("https://streamable.com/e/abc?loop=0&autoplay=0")
        );
        let am = v0::Special::AppleMusic {
            album_id: "1".into(),
            track_id: Some("2".into()),
        };
        assert_eq!(
            address(&am, None, "z").as_deref(),
            Some("https://embed.music.apple.com/us/album/1?i=2")
        );
        assert_eq!(address(&v0::Special::GIF, None, "z"), None);
    }

    #[test]
    fn player_hosts_and_paths_only() {
        assert_eq!(
            address(
                &player("Kick", "https://player.kick.com/maherco"),
                None,
                "z"
            )
            .as_deref(),
            Some("https://player.kick.com/maherco?autoplay=false")
        );
        // an autoplay the link asked for is replaced
        assert_eq!(
            player_address("https://player.kick.com/xqc?autoplay=true").as_deref(),
            Some("https://player.kick.com/xqc?autoplay=false")
        );
        assert_eq!(
            player_address("https://player.vimeo.com/video/123").as_deref(),
            Some("https://player.vimeo.com/video/123?autoplay=0&muted=0")
        );
        assert!(
            player_address("https://www.loom.com/embed/0123456789abcdef0123456789abcdef").is_some()
        );
        assert!(player_address("https://www.instagram.com/p/AbC_1-x/embed").is_some());
        assert!(player_address("https://embed.podcasts.apple.com/us/podcast/x/id1").is_some());
        assert!(player_address("https://store.steampowered.com/widget/440/").is_some());
        // another site, another page of a listed site, http, a port, a user
        assert_eq!(player_address("https://evil.example/maherco"), None);
        assert_eq!(player_address("https://player.kick.com/a/b"), None);
        assert_eq!(player_address("https://player.vimeo.com/video/12x"), None);
        assert_eq!(player_address("http://player.kick.com/maherco"), None);
        assert_eq!(player_address("https://player.kick.com:444/maherco"), None);
        assert_eq!(player_address("https://u:p@player.kick.com/maherco"), None);
        assert_eq!(
            player_address("https://player.kick.com.evil.example/maherco"),
            None
        );
        assert_eq!(player_address("not a url"), None);
    }

    #[test]
    fn start_on_click_turns_autoplay_on() {
        assert_eq!(
            start_on_click("https://player.kick.com/x?autoplay=false"),
            "https://player.kick.com/x?autoplay=true"
        );
        assert_eq!(
            start_on_click(
                "https://www.youtube-nocookie.com/embed/a?modestbranding=1&autoplay=0&start=5"
            ),
            "https://www.youtube-nocookie.com/embed/a?modestbranding=1&autoplay=1&start=5"
        );
        // Spotify is started by a message, and only when it was pressed
        let song = "https://open.spotify.com/embed/track/a?locale=en&autoplay=0";
        assert_eq!(start_script(song), None);
        assert!(start_script(&start_on_click(song)).is_some());
        assert_eq!(start_script("https://player.kick.com/x?autoplay=1"), None);
    }

    #[test]
    fn player_origin_is_the_site_only() {
        assert_eq!(
            player_origin("https://www.youtube-nocookie.com/embed/x?a=1").as_deref(),
            Some("https://www.youtube-nocookie.com")
        );
        assert_eq!(
            player_origin("https://player.kick.com:443/x").as_deref(),
            Some("https://player.kick.com:443")
        );
        assert_eq!(player_origin("http://a.com/x"), None);
        assert_eq!(player_origin("https://a@b.com/x"), None);
        assert_eq!(player_origin("https://a.com;script-src *"), None);
    }

    #[test]
    fn frame_page_and_host() {
        assert_eq!(
            frame_host("https://app.zrzur.com").as_deref(),
            Some("app.zrzur.com")
        );
        assert_eq!(
            frame_host("https://app.zrzur.com/").as_deref(),
            Some("app.zrzur.com")
        );
        assert_eq!(frame_host("http://localhost:5173"), None);
        assert_eq!(frame_host("https://app.zrzur.com:8443"), None);
        assert_eq!(frame_host("https://127.0.0.1"), None);
        let page = frame_page("https://player.kick.com/a?x=1&y=\"><script>", false);
        assert!(
            page.contains("src=\"https://player.kick.com/a?x=1&amp;y=&quot;&gt;&lt;script&gt;\"")
        );
        assert!(!page.contains("<script"));
        assert!(page.contains("sandbox=\"allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-presentation\""));
        assert!(!page.contains("autoplay;"));
        assert!(frame_page("https://x.test/", true).contains("allow=\"autoplay; fullscreen"));
        assert_eq!(external_link("javascript:alert(1)"), None);
        assert_eq!(external_link("file:///C:/x"), None);
        assert_eq!(
            external_link("https://kick.com/maherco").as_deref(),
            Some("https://kick.com/maherco")
        );
    }

    #[test]
    fn consent_keys_and_companies() {
        assert_eq!(
            player_key(&player("Kick", "https://player.kick.com/x")).as_deref(),
            Some("Player:Kick")
        );
        assert_eq!(
            player_key(&v0::Special::Soundcloud).as_deref(),
            Some("Soundcloud")
        );
        assert_eq!(
            provider("Player:TikTok"),
            ("TikTok".into(), "TikTok (ByteDance)".into())
        );
        assert_eq!(provider("YouTube"), ("YouTube".into(), "Google".into()));
    }
}

//! (lane pages) The video page, ported from `src/interface/video/VideoPage.tsx`
//! and `components/state/stores/videoPlace.ts`.
//!
//! | web                               | here                               |
//! |-----------------------------------|------------------------------------|
//! | `VideoPage` (a video)             | [`Page::render`] → `render_video`  |
//! | `VideoAsk`, `SiteGroup`           | `render_ask`, `site_group`         |
//! | `SITES`, `cleanVideo`, `videoFromPath`, `videoPath`, `videoSiteName`, `videoShape`, `videoOnSite`, `videoSitesByGroup` | [`SITES`], [`clean_video`], [`Video`], [`sites_by_group`] |
//! | `readVideoLink`, `videoFromLink`  | [`read_video_link`], [`video_from_link`] |
//!
//! The web page plays the video in a fenced frame. The desktop app has no
//! web view (by decision of this port), so the stage keeps the page's
//! layout and its button opens the video's own page on the site, in the
//! person's browser, after the link warning (`interactions::open_link`).

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use url::Url;
use zrzur_i18n::t;

use super::super::home_kit::{hrow, tok};
use super::super::settings::parts::{self, Variant};
use crate::state::{AppState, Route};

// ------------------------------------------------------------ places

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Wide,
    Tall,
    Audio,
    Post,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Video,
    Live,
    Short,
    Audio,
}

/// One site that offers a player (`SITES`).
pub struct Site {
    pub key: &'static str,
    pub name: &'static str,
    pub shape: Shape,
    pub group: Group,
    /// `id`: whether an id has this site's form
    pub id: fn(&str) -> bool,
    /// `page`: the video's own page on the site
    pub page: fn(&str) -> String,
}

/// `encodeURIComponent`
pub fn q(s: &str) -> String {
    let mut out = String::new();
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

fn two(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or((id, ""))
}

/// `[\w-]` of a regular expression
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn all(s: &str, f: impl Fn(char) -> bool, min: usize, max: usize) -> bool {
    let n = s.chars().count();
    n >= min && n <= max && s.chars().all(f)
}

fn digits(s: &str, min: usize, max: usize) -> bool {
    all(s, |c| c.is_ascii_digit(), min, max)
}

fn alnum(s: &str, min: usize, max: usize) -> bool {
    all(s, |c| c.is_ascii_alphanumeric(), min, max)
}

fn lower_hex(s: &str, min: usize, max: usize) -> bool {
    all(
        s,
        |c| c.is_ascii_digit() || ('a'..='f').contains(&c),
        min,
        max,
    )
}

fn after(s: &str, n: usize) -> &str {
    s.get(n..).unwrap_or("")
}

pub const SITES: &[Site] = &[
    Site {
        key: "youtube",
        name: "YouTube",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| all(s, word, 11, 11),
        page: |id| format!("https://www.youtube.com/watch?v={}", q(id)),
    },
    Site {
        key: "youtube-short",
        name: "YouTube Shorts",
        shape: Shape::Tall,
        group: Group::Short,
        id: |s| all(s, word, 11, 11),
        page: |id| format!("https://www.youtube.com/shorts/{}", q(id)),
    },
    Site {
        key: "twitch",
        name: "Twitch",
        shape: Shape::Wide,
        group: Group::Live,
        id: |s| all(s, |c| c.is_ascii_alphanumeric() || c == '_', 3, 25),
        page: |id| format!("https://www.twitch.tv/{}", q(id)),
    },
    Site {
        key: "twitch-video",
        name: "Twitch",
        shape: Shape::Wide,
        group: Group::Live,
        id: |s| digits(s, 5, 12),
        page: |id| format!("https://www.twitch.tv/videos/{}", q(id)),
    },
    Site {
        key: "twitch-clip",
        name: "Twitch",
        shape: Shape::Wide,
        group: Group::Live,
        id: |s| all(s, word, 6, 100),
        page: |id| format!("https://clips.twitch.tv/{}", q(id)),
    },
    Site {
        key: "kick",
        name: "Kick",
        shape: Shape::Wide,
        group: Group::Live,
        id: |s| all(s, word, 3, 25),
        page: |id| format!("https://kick.com/{}", q(id)),
    },
    Site {
        key: "vimeo",
        name: "Vimeo",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| match s.split_once(':') {
            Some((v, k)) => digits(v, 4, 12) && lower_hex(k, 6, 20),
            None => digits(s, 4, 12),
        },
        page: |id| {
            format!(
                "https://vimeo.com/{}",
                id.split(':').map(q).collect::<Vec<_>>().join("/")
            )
        },
    },
    Site {
        key: "dailymotion",
        name: "Dailymotion",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| (s.starts_with('x') || s.starts_with('X')) && alnum(after(s, 1), 4, 12),
        page: |id| format!("https://www.dailymotion.com/video/{}", q(id)),
    },
    Site {
        key: "facebook",
        name: "Facebook",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| digits(s, 6, 20),
        page: |id| format!("https://www.facebook.com/watch/?v={}", q(id)),
    },
    Site {
        key: "facebook-reel",
        name: "Facebook Reels",
        shape: Shape::Tall,
        group: Group::Short,
        id: |s| digits(s, 6, 20),
        page: |id| format!("https://www.facebook.com/reel/{}", q(id)),
    },
    Site {
        key: "instagram",
        name: "Instagram",
        shape: Shape::Tall,
        group: Group::Short,
        id: |s| all(s, word, 5, 40),
        page: |id| format!("https://www.instagram.com/p/{}/", q(id)),
    },
    Site {
        key: "tiktok",
        name: "TikTok",
        shape: Shape::Tall,
        group: Group::Short,
        id: |s| digits(s, 15, 22),
        page: |id| format!("https://www.tiktok.com/video/{}", q(id)),
    },
    Site {
        key: "snapchat",
        name: "Snapchat",
        shape: Shape::Tall,
        group: Group::Short,
        id: |s| all(s, word, 20, 200),
        page: |id| format!("https://www.snapchat.com/spotlight/{}", q(id)),
    },
    Site {
        key: "douyin",
        name: "Douyin",
        shape: Shape::Tall,
        group: Group::Short,
        id: |s| digits(s, 15, 22),
        page: |id| format!("https://www.douyin.com/video/{}", q(id)),
    },
    Site {
        key: "x",
        name: "X",
        shape: Shape::Post,
        group: Group::Video,
        id: |s| digits(s, 1, 25),
        page: |id| format!("https://x.com/i/status/{}", q(id)),
    },
    Site {
        key: "streamable",
        name: "Streamable",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| alnum(s, 3, 12),
        page: |id| format!("https://streamable.com/{}", q(id)),
    },
    Site {
        key: "bilibili",
        name: "Bilibili",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| {
            (s.starts_with("BV") && alnum(after(s, 2), 10, 10))
                || (s.starts_with("av") && digits(after(s, 2), 1, 12))
        },
        page: |id| format!("https://www.bilibili.com/video/{}", q(id)),
    },
    Site {
        key: "youku",
        name: "Youku",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| {
            s.starts_with('X')
                && all(
                    after(s, 1),
                    |c| c.is_ascii_alphanumeric() || c == '=',
                    8,
                    24,
                )
        },
        page: |id| format!("https://v.youku.com/v_show/id_{}.html", q(id)),
    },
    Site {
        key: "tencent",
        name: "Tencent Video",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| all(s, |c| c.is_ascii_lowercase() || c.is_ascii_digit(), 11, 11),
        page: |id| format!("https://v.qq.com/x/page/{}.html", q(id)),
    },
    Site {
        key: "niconico",
        name: "Niconico",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| {
            ["sm", "so", "nm"]
                .iter()
                .any(|p| s.starts_with(p) && digits(after(s, 2), 1, 10))
        },
        page: |id| format!("https://www.nicovideo.jp/watch/{}", q(id)),
    },
    Site {
        key: "naver-tv",
        name: "Naver TV",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| digits(s, 5, 12),
        page: |id| format!("https://tv.naver.com/v/{}", q(id)),
    },
    Site {
        key: "chzzk-clip",
        name: "CHZZK",
        shape: Shape::Wide,
        group: Group::Live,
        id: |s| alnum(s, 6, 20),
        page: |id| format!("https://chzzk.naver.com/clips/{}", q(id)),
    },
    Site {
        key: "soop",
        name: "SOOP",
        shape: Shape::Wide,
        group: Group::Live,
        id: |s| digits(s, 5, 12),
        page: |id| format!("https://vod.sooplive.co.kr/player/{}", q(id)),
    },
    Site {
        key: "ted",
        name: "TED",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| {
            all(
                s,
                |c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_',
                3,
                150,
            )
        },
        page: |id| format!("https://www.ted.com/talks/{}", q(id)),
    },
    Site {
        key: "loom",
        name: "Loom",
        shape: Shape::Wide,
        group: Group::Video,
        id: |s| lower_hex(s, 32, 32),
        page: |id| format!("https://www.loom.com/share/{}", q(id)),
    },
    Site {
        key: "spotify",
        name: "Spotify",
        shape: Shape::Audio,
        group: Group::Audio,
        id: |s| {
            let (k, i) = two(s);
            ["track", "album", "playlist", "episode", "show", "artist"].contains(&k)
                && alnum(i, 22, 22)
        },
        page: |id| {
            let (k, i) = two(id);
            format!("https://open.spotify.com/{k}/{}", q(i))
        },
    },
    Site {
        key: "soundcloud",
        name: "SoundCloud",
        shape: Shape::Audio,
        group: Group::Audio,
        id: |s| {
            let p: Vec<&str> = s.split(':').collect();
            match p.as_slice() {
                [a, b] => all(a, word, 1, 100) && all(b, word, 1, 200),
                [a, "sets", b] => all(a, word, 1, 100) && all(b, word, 1, 200),
                _ => false,
            }
        },
        page: |id| {
            format!(
                "https://soundcloud.com/{}",
                id.split(':').map(q).collect::<Vec<_>>().join("/")
            )
        },
    },
    Site {
        key: "deezer",
        name: "Deezer",
        shape: Shape::Audio,
        group: Group::Audio,
        id: |s| {
            let (k, i) = two(s);
            ["track", "album", "playlist", "episode", "show"].contains(&k) && digits(i, 1, 15)
        },
        page: |id| {
            let (k, i) = two(id);
            format!("https://www.deezer.com/{k}/{}", q(i))
        },
    },
];

/// A video: a site of [`SITES`] and an id of its form.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Video {
    pub site: &'static str,
    pub id: String,
}

impl Video {
    fn site(&self) -> &'static Site {
        SITES
            .iter()
            .find(|s| s.key == self.site)
            .unwrap_or(&SITES[0])
    }
    /// `videoSiteName`
    pub fn name(&self) -> &'static str {
        self.site().name
    }
    /// `videoShape`
    pub fn shape(&self) -> Shape {
        self.site().shape
    }
    /// `videoOnSite`: the video's own page on the site
    pub fn on_site(&self) -> String {
        (self.site().page)(&self.id)
    }
    /// The video's picture where the site keeps it at a known address, the
    /// one that is always there first, a sharper one (not every video has
    /// it) over it.
    pub fn pictures(&self) -> Vec<String> {
        match self.site {
            "youtube" | "youtube-short" => ["hqdefault", "maxresdefault"]
                .iter()
                .map(|n| format!("https://i.ytimg.com/vi/{}/{n}.jpg", q(&self.id)))
                .collect(),
            "dailymotion" => vec![format!(
                "https://www.dailymotion.com/thumbnail/video/{}",
                q(&self.id)
            )],
            _ => vec![],
        }
    }
    /// Its player's name on the video page (ui/web_player)
    pub fn player_key(&self) -> String {
        format!("video:{}:{}", self.site, self.id)
    }
    /// `videoPath` as a route
    pub fn route(&self) -> Route {
        Route::Video {
            site: Some(self.site.to_owned()),
            id: Some(self.id.clone()),
        }
    }
    /// `videoPath`
    pub fn path(&self) -> String {
        crate::ui::tabs::route_path(&self.route())
    }
    /// `videoPlayer`: the player's address. `parent` is the host Twitch
    /// shows its player on; `play`: start at once (the person just asked
    /// for it), else it waits for a press on play.
    pub fn player(&self, parent: &str, play: bool) -> String {
        let id = self.id.as_str();
        let yes = if play { "true" } else { "false" };
        let one = if play { "1" } else { "0" };
        let parent = if parent.is_empty() {
            "localhost"
        } else {
            parent
        };
        match self.site {
            "youtube" => format!(
                "https://www.youtube-nocookie.com/embed/{}?modestbranding=1&autoplay={one}&rel=0&hl={}",
                q(id),
                crate::ui::web_player::player_language()
            ),
            "youtube-short" => format!(
                "https://www.youtube-nocookie.com/embed/{0}?modestbranding=1&autoplay={one}&rel=0&loop=1&playlist={0}&hl={1}",
                q(id),
                crate::ui::web_player::player_language()
            ),
            "twitch" => format!(
                "https://player.twitch.tv/?channel={}&parent={}&autoplay={yes}",
                q(id),
                q(parent)
            ),
            "twitch-video" => format!(
                "https://player.twitch.tv/?video={}&parent={}&autoplay={yes}",
                q(id),
                q(parent)
            ),
            "twitch-clip" => format!(
                "https://clips.twitch.tv/embed?clip={}&parent={}&autoplay={yes}",
                q(id),
                q(parent)
            ),
            "kick" => format!("https://player.kick.com/{}?autoplay={yes}", q(id)),
            "vimeo" => {
                let (video, key) = two(id);
                let key = if key.is_empty() {
                    String::new()
                } else {
                    format!("&h={}", q(key))
                };
                format!(
                    "https://player.vimeo.com/video/{}?dnt=1&autoplay={one}{key}",
                    q(video)
                )
            }
            "dailymotion" => format!(
                "https://www.dailymotion.com/embed/video/{}?autoplay={one}&queue-enable=false",
                q(id)
            ),
            "facebook" => format!(
                "https://www.facebook.com/plugins/video.php?href={}&show_text=false&autoplay={yes}",
                q(&format!("https://www.facebook.com/watch/?v={id}"))
            ),
            "facebook-reel" => format!(
                "https://www.facebook.com/plugins/video.php?href={}&show_text=false&autoplay={yes}",
                q(&format!("https://www.facebook.com/reel/{id}"))
            ),
            "instagram" => format!("https://www.instagram.com/p/{}/embed/", q(id)),
            "tiktok" => format!(
                "https://www.tiktok.com/player/v1/{}?autoplay={one}&rel=0&description=1",
                q(id)
            ),
            "snapchat" => format!("https://www.snapchat.com/spotlight/{}/embed", q(id)),
            "douyin" => format!(
                "https://open.douyin.com/player/video?vid={}&autoplay={one}",
                q(id)
            ),
            "x" => format!(
                "https://platform.twitter.com/embed/Tweet.html?id={}&dnt=true&theme=dark",
                q(id)
            ),
            "streamable" => format!("https://streamable.com/e/{}?autoplay={one}", q(id)),
            "bilibili" => {
                let which = match id.strip_prefix("av") {
                    Some(n) => format!("aid={}", q(n)),
                    None => format!("bvid={}", q(id)),
                };
                format!(
                    "https://player.bilibili.com/player.html?{which}&autoplay={one}&high_quality=1&danmaku=0"
                )
            }
            "youku" => format!("https://player.youku.com/embed/{}", q(id)),
            "tencent" => format!(
                "https://v.qq.com/txp/iframe/player.html?vid={}&autoplay={yes}",
                q(id)
            ),
            "niconico" => format!("https://embed.nicovideo.jp/watch/{}?autoplay={one}", q(id)),
            "naver-tv" => format!("https://tv.naver.com/embed/{}?autoPlay={yes}", q(id)),
            "chzzk-clip" => format!("https://chzzk.naver.com/embed/clip/{}", q(id)),
            "soop" => format!(
                "https://vod.sooplive.co.kr/player/{}/embed?autoPlay={yes}&showChat=false",
                q(id)
            ),
            "ted" => format!("https://embed.ted.com/talks/{}", q(id)),
            "loom" => format!("https://www.loom.com/embed/{}?autoplay={one}", q(id)),
            "spotify" => {
                let (kind, item) = two(id);
                crate::ui::web_player::spotify_address(kind, &q(item), play)
            }
            "soundcloud" => format!(
                "https://w.soundcloud.com/player/?url={}&visual=true&auto_play={yes}",
                q(&format!(
                    "https://soundcloud.com/{}",
                    id.split(':').collect::<Vec<_>>().join("/")
                ))
            ),
            "deezer" => {
                let (kind, item) = two(id);
                format!("https://widget.deezer.com/widget/dark/{kind}/{}", q(item))
            }
            _ => self.on_site(),
        }
    }
}

/// `videoFromEmbed`: a message's player as a video (the link service read
/// the link: YouTube, Twitch), or the message's own link is one of [`SITES`].
pub fn video_from_embed(
    special: &zrzur_core::models::Special,
    link: Option<&str>,
) -> Option<Video> {
    use zrzur_core::models::{Special, TwitchType};
    match special {
        Special::YouTube { id, .. } => link
            .and_then(video_from_link)
            .or_else(|| clean_video("youtube", id)),
        Special::Twitch { content_type, id } => clean_video(
            match content_type {
                TwitchType::Channel => "twitch",
                TwitchType::Video => "twitch-video",
                TwitchType::Clip => "twitch-clip",
            },
            id,
        ),
        _ => link.and_then(video_from_link),
    }
}

/// `startVideo` / `videoStarted`: videos asked for in this run (only these
/// start by themselves; a tab brought back after a restart waits for play).
static STARTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn start_video(path: &str) {
    if let Ok(mut s) = STARTED.lock()
        && !s.iter().any(|p| p == path)
    {
        s.push(path.to_owned());
    }
}

pub fn video_started(path: &str) -> bool {
    STARTED.lock().is_ok_and(|s| s.iter().any(|p| p == path))
}

/// `cleanVideo`: a site and an id, only when both are known and well formed.
pub fn clean_video(name: &str, id: &str) -> Option<Video> {
    let site = SITES.iter().find(|s| s.key == name)?;
    (site.id)(id).then(|| Video {
        site: site.key,
        id: id.to_owned(),
    })
}

/// `videoSitesByGroup`: the names of the sites, each once, by group.
pub fn sites_by_group(group: Group) -> Vec<&'static str> {
    let mut seen: Vec<&str> = vec![];
    let mut out = vec![];
    for s in SITES {
        if seen.contains(&s.name) {
            continue;
        }
        seen.push(s.name);
        if s.group == group {
            out.push(s.name);
        }
    }
    out
}

const TWITCH_PAGES: &[&str] = &[
    "directory",
    "downloads",
    "settings",
    "search",
    "videos",
    "p",
    "jobs",
    "turbo",
    "subscriptions",
    "wallet",
    "inventory",
    "drops",
];
const KICK_PAGES: &[&str] = &[
    "browse",
    "categories",
    "following",
    "search",
    "settings",
    "dashboard",
    "terms-of-service",
    "privacy-policy",
];
const NO_PLAYER: &[(&str, &str)] = &[
    ("netflix.com", "Netflix"),
    ("shahid.mbc.net", "Shahid"),
    ("osnplus.com", "OSN+"),
    ("starzplay.com", "STARZPLAY"),
    ("watchit.com", "WATCH IT"),
    ("tod.tv", "TOD"),
    ("weyyak.com", "Weyyak"),
    ("anghami.com", "Anghami"),
    ("primevideo.com", "Prime Video"),
    ("disneyplus.com", "Disney+"),
    ("max.com", "Max"),
    ("hulu.com", "Hulu"),
    ("tv.apple.com", "Apple TV+"),
    ("crunchyroll.com", "Crunchyroll"),
    ("iq.com", "iQIYI"),
    ("iqiyi.com", "iQIYI"),
    ("wetv.vip", "WeTV"),
    ("viu.com", "Viu"),
    ("mgtv.com", "Mango TV"),
    ("tving.com", "TVING"),
    ("wavve.com", "Wavve"),
    ("coupangplay.com", "Coupang Play"),
    ("abema.tv", "ABEMA"),
    ("huya.com", "Huya"),
    ("douyu.com", "Douyu"),
    ("live.bilibili.com", "Bilibili Live"),
    ("chzzk.naver.com", "CHZZK"),
    ("play.sooplive.co.kr", "SOOP"),
    ("music.apple.com", "Apple Music"),
];
const SHORT_LINKS: &[&str] = &[
    "vm.tiktok.com",
    "vt.tiktok.com",
    "v.douyin.com",
    "b23.tv",
    "fb.watch",
    "on.soundcloud.com",
    "spotify.link",
    "dai.ly",
    "t.co",
    "naver.me",
];

/// `LinkVerdict`
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Verdict {
    Video(Video),
    NoPlayer(&'static str),
    Short,
    Unknown,
}

fn strip_prefixes<'a>(host: &'a str, prefixes: &[&str]) -> &'a str {
    for p in prefixes {
        if let Some(rest) = host.strip_prefix(p) {
            return rest;
        }
    }
    host
}

/// `readVideoLink`: a video, or why not.
pub fn read_video_link(link: &str) -> Verdict {
    if let Some(v) = video_from_link(link) {
        return Verdict::Video(v);
    }
    let Ok(url) = Url::parse(link.trim()) else {
        return Verdict::Unknown;
    };
    if url.scheme() != "https" && url.scheme() != "http" {
        return Verdict::Unknown;
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let host = strip_prefixes(&host, &["www.", "m."]);
    if SHORT_LINKS.contains(&host) {
        return Verdict::Short;
    }
    for (domain, name) in NO_PLAYER {
        if host == *domain || host.ends_with(&format!(".{domain}")) {
            return Verdict::NoPlayer(name);
        }
    }
    Verdict::Unknown
}

/// `videoFromLink`: the video a link of one of the sites is about.
pub fn video_from_link(link: &str) -> Option<Video> {
    let url = Url::parse(link.trim()).ok()?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return None;
    }
    let host_full = url.host_str()?.to_ascii_lowercase();
    let host = strip_prefixes(&host_full, &["www.", "m.", "music.", "mobile."]);
    let parts: Vec<String> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).map(percent_decode).collect())
        .unwrap_or_default();
    let param = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    };
    let at = |n: usize| parts.get(n).map(String::as_str).unwrap_or("");
    let find = |f: &dyn Fn(&str) -> bool| parts.iter().position(|p| f(p));
    match host {
        "youtube.com" | "youtube-nocookie.com" => match at(0) {
            "watch" => clean_video("youtube", &param("v")),
            "shorts" => clean_video("youtube-short", at(1)),
            "live" | "embed" | "v" => clean_video("youtube", at(1)),
            _ => None,
        },
        "youtu.be" => clean_video("youtube", at(0)),
        "clips.twitch.tv" => {
            if at(0) == "embed" {
                clean_video("twitch-clip", &param("clip"))
            } else {
                clean_video("twitch-clip", at(0))
            }
        }
        "twitch.tv" => {
            if at(0) == "videos" {
                clean_video("twitch-video", at(1))
            } else if at(1) == "clip" {
                clean_video("twitch-clip", at(2))
            } else if parts.len() == 1
                && !TWITCH_PAGES.contains(&at(0).to_ascii_lowercase().as_str())
            {
                clean_video("twitch", at(0))
            } else {
                None
            }
        }
        "player.twitch.tv" => {
            let v = param("video");
            if !v.is_empty() {
                return clean_video("twitch-video", v.strip_prefix('v').unwrap_or(&v));
            }
            let c = param("clip");
            if !c.is_empty() {
                return clean_video("twitch-clip", &c);
            }
            clean_video("twitch", &param("channel"))
        }
        "kick.com" => {
            if parts.len() == 1 && !KICK_PAGES.contains(&at(0).to_ascii_lowercase().as_str()) {
                clean_video("kick", at(0))
            } else {
                None
            }
        }
        "player.kick.com" => clean_video("kick", at(0)),
        "vimeo.com" => {
            let n = find(&|p| digits(p, 4, 12))?;
            let key = if lower_hex(at(n + 1), 6, 20) {
                format!(":{}", at(n + 1))
            } else {
                String::new()
            };
            clean_video("vimeo", &format!("{}{key}", at(n)))
        }
        "player.vimeo.com" => {
            if at(0) != "video" {
                return None;
            }
            let key = param("h");
            if key.is_empty() {
                clean_video("vimeo", at(1))
            } else {
                clean_video("vimeo", &format!("{}:{key}", at(1)))
            }
        }
        "dailymotion.com" => {
            if at(0) == "video" {
                clean_video("dailymotion", at(1).split('_').next().unwrap_or(""))
            } else if at(0) == "embed" && at(1) == "video" {
                clean_video("dailymotion", at(2))
            } else {
                None
            }
        }
        "geo.dailymotion.com" => clean_video("dailymotion", &param("video")),
        "facebook.com" | "web.facebook.com" => {
            if at(0) == "reel" {
                return clean_video("facebook-reel", at(1));
            }
            if at(0) == "watch" {
                return clean_video("facebook", &param("v"));
            }
            if at(0) == "plugins" {
                let inner = param("href");
                return if !inner.is_empty() && !inner.contains("/plugins/") {
                    video_from_link(&inner)
                } else {
                    None
                };
            }
            let n = find(&|p| p == "videos")?;
            let id = parts[n + 1..].iter().find(|p| digits(p, 6, 20))?;
            clean_video("facebook", id)
        }
        "instagram.com" => {
            let n = find(&|p| ["p", "reel", "reels", "tv"].contains(&p))?;
            clean_video("instagram", at(n + 1))
        }
        "tiktok.com" => match at(0) {
            "embed" => clean_video("tiktok", if at(1) == "v2" { at(2) } else { at(1) }),
            "player" => clean_video("tiktok", at(2)),
            "v" => clean_video("tiktok", at(1).strip_suffix(".html").unwrap_or(at(1))),
            _ => {
                let n = find(&|p| p == "video" || p == "photo")?;
                clean_video("tiktok", at(n + 1))
            }
        },
        "snapchat.com" => {
            let n = find(&|p| p == "spotlight")?;
            clean_video("snapchat", at(n + 1))
        }
        "x.com" | "twitter.com" | "fxtwitter.com" | "vxtwitter.com" | "fixupx.com" => {
            let n = find(&|p| p == "status")?;
            clean_video("x", at(n + 1))
        }
        "platform.twitter.com" => clean_video("x", &param("id")),
        "streamable.com" => clean_video(
            "streamable",
            if at(0) == "e" || at(0) == "o" {
                at(1)
            } else {
                at(0)
            },
        ),
        "bilibili.com" => (at(0) == "video")
            .then(|| clean_video("bilibili", at(1)))
            .flatten(),
        "player.bilibili.com" => {
            let b = param("bvid");
            if !b.is_empty() {
                return clean_video("bilibili", &b);
            }
            let a = param("aid");
            if a.is_empty() {
                None
            } else {
                clean_video("bilibili", &format!("av{a}"))
            }
        }
        "v.youku.com" => {
            if at(0) != "v_show" {
                return None;
            }
            let id = at(1).strip_prefix("id_")?;
            let id = id.strip_suffix(".html").unwrap_or(id);
            if id.is_empty() {
                None
            } else {
                clean_video("youku", id)
            }
        }
        "player.youku.com" => (at(0) == "embed")
            .then(|| clean_video("youku", at(1)))
            .flatten(),
        "v.qq.com" => {
            let vid = param("vid");
            if !vid.is_empty() {
                return clean_video("tencent", &vid);
            }
            let last = at(parts.len().saturating_sub(1));
            let last = last.strip_suffix(".html").unwrap_or(last);
            if at(0) == "x" && (at(1) == "page" || parts.len() == 4) {
                clean_video("tencent", last)
            } else {
                None
            }
        }
        "douyin.com" | "iesdouyin.com" => {
            if let Some(n) = find(&|p| p == "video") {
                return clean_video("douyin", at(n + 1));
            }
            let m = param("modal_id");
            if m.is_empty() {
                None
            } else {
                clean_video("douyin", &m)
            }
        }
        "open.douyin.com" => clean_video("douyin", &param("vid")),
        "nicovideo.jp" | "sp.nicovideo.jp" | "embed.nicovideo.jp" => (at(0) == "watch")
            .then(|| clean_video("niconico", at(1)))
            .flatten(),
        "nico.ms" => clean_video("niconico", at(0)),
        "tv.naver.com" => ["v", "h", "embed"]
            .contains(&at(0))
            .then(|| clean_video("naver-tv", at(1)))
            .flatten(),
        "chzzk.naver.com" => {
            if at(0) == "clips" {
                clean_video("chzzk-clip", at(1))
            } else if at(0) == "embed" && at(1) == "clip" {
                clean_video("chzzk-clip", at(2))
            } else {
                None
            }
        }
        "vod.sooplive.co.kr" | "vod.afreecatv.com" => (at(0) == "player")
            .then(|| clean_video("soop", at(1)))
            .flatten(),
        "ted.com" | "embed.ted.com" => (at(0) == "talks")
            .then(|| clean_video("ted", at(1)))
            .flatten(),
        "loom.com" => (at(0) == "share" || at(0) == "embed")
            .then(|| clean_video("loom", at(1)))
            .flatten(),
        "open.spotify.com" => {
            let rest: Vec<&String> = parts
                .iter()
                .filter(|p| *p != "embed" && !p.starts_with("intl-"))
                .collect();
            let a = rest.first().map(|s| s.as_str()).unwrap_or("");
            let b = rest.get(1).map(|s| s.as_str()).unwrap_or("");
            clean_video("spotify", &format!("{a}:{b}"))
        }
        "soundcloud.com" => {
            if parts.len() == 2 {
                clean_video("soundcloud", &format!("{}:{}", at(0), at(1)))
            } else if parts.len() == 3 && at(1) == "sets" {
                clean_video("soundcloud", &format!("{}:sets:{}", at(0), at(2)))
            } else {
                None
            }
        }
        "w.soundcloud.com" => {
            let inner = param("url");
            if !inner.is_empty() && !inner.contains("w.soundcloud.com") {
                video_from_link(&inner)
            } else {
                None
            }
        }
        "deezer.com" => {
            let skip = at(0).len() == 2 && at(0).chars().all(|c| c.is_ascii_lowercase());
            let rest = if skip { &parts[1..] } else { &parts[..] };
            let a = rest.first().map(|s| s.as_str()).unwrap_or("");
            let b = rest.get(1).map(|s| s.as_str()).unwrap_or("");
            clean_video("deezer", &format!("{a}:{b}"))
        }
        _ => None,
    }
}

/// `decodeURIComponent` of a path part (a bad escape keeps the text as it is).
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

// -------------------------------------------------------------- page

/// `VideoPage` (`/video/:site?/:id?`).
pub struct Page {
    state: Entity<AppState>,
    link: Entity<InputState>,
    verdict: Option<Verdict>,
}

impl Page {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        cx.subscribe_in(
            &link,
            window,
            |this: &mut Self, input, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => {
                    this.verdict = None;
                    // a pasted link plays at once, no second click
                    let text = input.read(cx).value().to_string();
                    if matches!(read_video_link(&text), Verdict::Video(_)) {
                        this.watch(&text, cx);
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value().to_string();
                    if !text.trim().is_empty() {
                        this.watch(&text, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            link,
            verdict: None,
        }
    }

    /// `watch`: play it, or say why not.
    fn watch(&mut self, text: &str, cx: &mut Context<Self>) {
        match read_video_link(text) {
            Verdict::Video(v) => {
                self.verdict = None;
                let route = v.route();
                self.state.update(cx, |s, cx| s.navigate(route, cx));
            }
            other => self.verdict = Some(other),
        }
        cx.notify();
    }

    /// `video [site] [id]`, or `video <link>`
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        if name != "video" {
            return false;
        }
        let mut it = arg.split_whitespace();
        let a = it.next();
        let b = it.next();
        let route = match (a, b) {
            (Some(link), None) if link.contains("://") => match read_video_link(link) {
                Verdict::Video(v) => v.route(),
                other => {
                    self.verdict = Some(other);
                    Route::Video {
                        site: None,
                        id: None,
                    }
                }
            },
            (a, b) => Route::Video {
                site: a.map(str::to_owned),
                id: b.map(str::to_owned),
            },
        };
        self.state.update(cx, |s, cx| s.navigate(route, cx));
        true
    }

    /// The video's picture over the whole stage, under a shade that keeps
    /// the words readable. Through our media proxy, as in chat: the site
    /// does not see this computer.
    fn cover(&self, video: &Video, cx: &gpui::App) -> Option<AnyElement> {
        use gpui::StyledImage as _;
        let state = self.state.read(cx);
        let layers: Vec<_> = video
            .pictures()
            .iter()
            .filter_map(|u| super::super::avatar::proxy_file(state, u))
            .map(|u| {
                gpui::img(gpui::SharedString::from(crate::image_cache::fit_shown(
                    &u, 1280., 720.,
                )))
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
            })
            .collect();
        (!layers.is_empty()).then(|| {
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .bg(gpui::black())
                .children(layers)
                .child(div().absolute().inset_0().bg(gpui::black().opacity(0.62)))
                .into_any_element()
        })
    }

    fn render_video(&self, video: Video, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let name = video.name();
        let page = video.on_site();
        let shape = video.shape();
        // Spotify draws one song or episode as a single row, never higher
        let one_song = video.site == "spotify" && matches!(two(&video.id).0, "track" | "episode");
        // music is not a video: its own sign, on the page's surface
        let audio = shape == Shape::Audio;
        let sign = if audio { L::Music } else { L::Play };
        // (0058) this video was asked for here ("Play here"), or players are on
        let key = video.player_key();
        let supported = crate::ui::web_player::supported();
        let plays = supported
            && crate::ui::web_player::loads(&key, false)
            && !crate::ui::web_player::failed(&key);
        // while it plays the way to the site stays at hand, in the header
        let open = if plays {
            parts::button(
                &p,
                "video-open",
                t("Open in your browser").into_owned(),
                Variant::Text,
            )
        } else {
            parts::icon_button(
                &p,
                "video-open",
                L::SquareArrowOutUpRight,
                t("Open in your browser").into_owned(),
                if supported {
                    Variant::Outlined
                } else {
                    Variant::Filled
                },
            )
        }
        .on_click(move |_, window, cx| crate::ui::interactions::open_link(&page, window, cx));
        // the site's own player plays here (Windows: a web view, as the
        // web's frame); elsewhere the stage opens the site in the browser
        if plays {
            let origin = crate::ui::modals::app_origin();
            let parent = Url::parse(&origin)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_else(|| "zrzur.com".into());
            let address = video.player(
                &parent,
                crate::ui::web_player::pressed(&key) || video_started(&video.path()),
            );
            // the picture stays until the player has drawn itself
            let cover = (!crate::ui::web_player::painted(&key))
                .then(|| self.cover(&video, cx))
                .flatten();
            return v_flex()
                .size_full()
                .child(
                    header(
                        Icon::new(sign.clone())
                            .size(px(22.))
                            .text_color(tok::icon_muted())
                            .into_any_element(),
                        name.to_owned(),
                    )
                    .child(div().flex_1())
                    .child(open),
                )
                .child(
                    // the player has the whole page: a wide one letterboxes
                    // itself, a tall one is as high as the page
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|d| match shape {
                            Shape::Wide | Shape::Tall => d.bg(gpui::black()),
                            Shape::Audio => d.p(px(16.)),
                            // a post is as high as it likes: the page has the
                            // player's own ground, so no empty box shows
                            Shape::Post => d.p(px(16.)).bg(gpui::rgb(0x080a10)),
                        })
                        .children(cover)
                        .child(
                            div()
                                .relative()
                                .h_full()
                                .map(|d| match shape {
                                    Shape::Wide => d.w_full(),
                                    // YouTube centres any shape itself, and
                                    // some of its shorts are wide
                                    Shape::Tall if video.site == "youtube-short" => d.w_full(),
                                    // one song is a row of at most 352
                                    Shape::Audio if one_song => {
                                        d.w_full().max_w(px(960.)).max_h(px(352.))
                                    }
                                    Shape::Tall => d.aspect_ratio(9. / 16.).max_w_full(),
                                    Shape::Audio => d.w_full().max_w(px(960.)),
                                    Shape::Post => d.w_full().max_w(px(560.)),
                                })
                                .child(crate::ui::web_player::surface(key, address, None)),
                        ),
                )
                .into_any_element();
        }
        // players are off by default (memory): a press here loads this one and
        // no other; away from the page it closes again
        let here = (supported && !crate::ui::web_player::failed(&key)).then(|| {
            parts::button(
                &p,
                "video-here",
                t("Play here").into_owned(),
                Variant::Filled,
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                crate::ui::web_player::press_here(&key);
                cx.notify();
            }))
        });
        let cover = self.cover(&video, cx);
        let pictured = cover.is_some();
        // the big sign plays too, as anyone expects of it
        let sign_key = here.is_some().then(|| video.player_key());
        v_flex()
            .size_full()
            .child(header(Icon::new(sign.clone()).size(px(22.)).text_color(tok::icon_muted()).into_any_element(), name.to_owned()))
            .child(
                // `Stage`: the whole page, on the video's own picture when
                // its site has one at a known address
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .children(cover)
                    .child(
                        v_flex()
                            .relative()
                            .size_full()
                            .p(px(24.))
                            .items_center()
                            .justify_center()
                            .gap(px(16.))
                            .child(
                                div()
                                    .id("video-sign")
                                    .when_some(sign_key, |d, key| {
                                        d.cursor_pointer().on_click(cx.listener(move |_, _, _, cx| {
                                            crate::ui::web_player::press_here(&key);
                                            cx.notify();
                                        }))
                                    })
                                    .child(Icon::new(sign).size(px(56.)).text_color(if pictured { gpui::white().into() } else { tok::fg_muted() })),
                            )
                            .child(
                                div()
                                    .text_size(px(22.))
                                    .font_weight(FontWeight(650.))
                                    .text_color(if pictured { gpui::white().into() } else { tok::header_primary() })
                                    .child(crate::ui::dir_text::says_line(if audio { name.to_owned() } else { crate::ui::tf("{0} video", &[name.into()]) })),
                            )
                            .child(hrow().flex_wrap().justify_center().gap(px(8.)).children(here).child(
                                // on the dark picture its dark words need a ground of their own
                                open.when(pictured && !crate::ui::frame::tok::current().dark, |d| d.bg(p.field)),
                            ))
                            .children(supported.then(|| {
                                div()
                                    .max_w(px(460.))
                                    .text_center()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(if pictured { gpui::white().opacity(0.8).into() } else { tok::fg_muted() })
                                    .child(crate::ui::dir_text::says(t("Playing here loads the site's own player: it uses more memory, and the site sees your visit.")))
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_ask(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let typed = !self.link.read(cx).value().trim().is_empty();
        let this = cx.entity().downgrade();
        let link = self.link.clone();
        let watch = parts::button(&p, "video-watch", t("Watch").into_owned(), Variant::Filled)
            .h(px(40.)) // the field's height beside it
            .when(!typed, |d| d.opacity(0.5))
            .on_click(move |_, _, cx| {
                let text = link.read(cx).value().to_string();
                if text.trim().is_empty() {
                    return;
                }
                let _ = this.update(cx, |v, cx| v.watch(&text, cx));
            });
        let verdict = self.verdict.as_ref().map(|v| match v {
            Verdict::NoPlayer(name) => crate::ui::tf(
                "{0} does not let other apps play its videos. Watch it on the site itself.",
                &[(*name).into()],
            ),
            Verdict::Short => {
                t("This is a short link. Open it once, then paste the full address.").into_owned()
            }
            _ => t("This link is not from a site that can play here.").into_owned(),
        });
        let ask = v_flex()
            .w_full()
            .max_w(px(720.))
            .items_center()
            .gap(px(12.))
            .p(px(24.))
            .child(Icon::new(L::Play).size(px(40.)).text_color(tok::fg_muted()))
            .child(div().text_size(px(20.)).font_weight(FontWeight(650.)).text_color(tok::header_primary()).child(t("Watch a video here").into_owned()))
            .child(
                div()
                    .text_center()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(crate::ui::dir_text::says(t("Paste a link to a video, a live channel or a song. It plays here, and the chat stays beside it."))),
            )
            .child(hrow().w_full().gap(px(8.)).items_center().child(div().flex_1().min_w_0().child(crate::ui::kit::TextField::new("video-link", &self.link))).child(watch))
            .children(verdict.map(|v| super::super::home_kit::start(div()).w_full().text_size(px(13.)).text_color(tok::danger()).child(v)));
        let column = |d: gpui::Div| d.flex_1().min_w(px(300.)).gap(px(28.));
        let sites = hrow()
            .w_full()
            .max_w(px(960.))
            .flex_wrap()
            .items_start()
            .gap(px(32.))
            .child(
                column(v_flex())
                    .child(site_group(
                        t("Videos").into_owned(),
                        sites_by_group(Group::Video),
                        L::Play,
                    ))
                    .child(site_group(
                        t("Music and podcasts").into_owned(),
                        sites_by_group(Group::Audio),
                        L::Music,
                    )),
            )
            .child(
                column(v_flex())
                    .child(site_group(
                        t("Live and clips").into_owned(),
                        sites_by_group(Group::Live),
                        L::Tv,
                    ))
                    .child(site_group(
                        t("Short videos").into_owned(),
                        sites_by_group(Group::Short),
                        L::Smartphone,
                    )),
            );
        v_flex()
            .size_full()
            .child(header(
                Icon::new(L::Play)
                    .size(px(22.))
                    .text_color(tok::icon_muted())
                    .into_any_element(),
                t("Video").into_owned(),
            ))
            .child(
                div()
                    .id("video-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .gap(px(24.))
                            .py(px(32.))
                            .px(px(24.))
                            .child(ask)
                            .child(sites),
                    ),
            )
            .into_any_element()
    }
}

/// `SiteGroup`: a heading and the names, as they are spelled.
fn site_group(title: String, names: Vec<&'static str>, icon: L) -> impl IntoElement {
    let mut list = hrow().flex_wrap().gap(px(6.));
    for n in names {
        list = list.child(
            div()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(999.))
                .bg(tok::rgba(240, 241, 248, 0.06))
                .text_size(px(13.))
                .text_color(tok::fg_primary())
                .child(n),
        );
    }
    v_flex()
        .gap(px(8.))
        .child(
            hrow()
                .gap(px(6.))
                .items_center()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .child(Icon::new(icon).size(px(16.)).text_color(tok::fg_muted()))
                .child(title),
        )
        .child(list)
}

/// `Header` of the page: the icon and a title.
pub fn header(icon: AnyElement, title: String) -> gpui::Div {
    hrow()
        .flex_none()
        .h(px(56.))
        .px(px(20.))
        .gap(px(10.))
        .items_center()
        .bg(tok::bg_page())
        .border_b_1()
        .border_color(tok::border_subtle())
        .child(icon)
        .child(
            super::super::home_kit::auto_dir(&title)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::header_primary()),
        )
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx));
        let video = match route {
            Route::Video {
                site: Some(s),
                id: Some(i),
            } => clean_video(&s, &percent_decode(&i)),
            _ => None,
        };
        let body = match video {
            Some(v) => self.render_video(v, cx),
            None => self.render_ask(cx),
        };
        super::page().child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert_eq!(
            video_from_link("https://youtu.be/dQw4w9WgXcQ").map(|v| v.site),
            Some("youtube")
        );
        assert_eq!(video_from_link("https://www.twitch.tv/directory"), None);
        assert_eq!(
            video_from_link("https://open.spotify.com/intl-de/track/4cOdK2wGLETKBW3PvgPWqT")
                .map(|v| v.id),
            Some("track:4cOdK2wGLETKBW3PvgPWqT".into())
        );
        assert_eq!(
            read_video_link("https://www.netflix.com/title/1"),
            Verdict::NoPlayer("Netflix")
        );
        assert_eq!(read_video_link("https://vm.tiktok.com/x"), Verdict::Short);
        // a picture only where its address is known, over https
        let of = |l: &str| video_from_link(l).unwrap().pictures();
        assert_eq!(of("https://youtu.be/dQw4w9WgXcQ").len(), 2);
        assert!(
            of("https://youtu.be/dQw4w9WgXcQ")
                .iter()
                .all(|u| u.starts_with("https://i.ytimg.com/vi/dQw4w9WgXcQ/"))
        );
        assert!(of("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT").is_empty());
    }
}

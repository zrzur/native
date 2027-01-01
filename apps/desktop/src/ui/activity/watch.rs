//! "Watch together" without a window: where everybody is right now, the page
//! that plays the video, and what it may tell the app. The server keeps the
//! list and the moment; each app plays the video itself and stays with it
//! (proposal 0067). Nobody's picture is sent through the call.

use serde_json::{Value, json};
use zrzur_core::room_activity::{WatchItem, WatchSource, WatchState};

const YOUTUBE: &str = "https://www.youtube-nocookie.com";
/// What YouTube's player needs to load and play.
const YOUTUBE_HOSTS: [&str; 9] = [
    "*.youtube-nocookie.com",
    "*.youtube.com",
    "*.ytimg.com",
    "*.googlevideo.com",
    "*.ggpht.com",
    "*.gstatic.com",
    "*.google.com",
    "*.googleapis.com",
    "*.doubleclick.net",
];

/// The moment everybody is at, in the server's clock.
pub fn moment(w: &WatchState, server_now: u64) -> u64 {
    w.position_ms
        + if w.playing {
            server_now.saturating_sub(w.at)
        } else {
            0
        }
}

/// `1:02:03`, `2:03`
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn title(item: &WatchItem) -> String {
    if let Some(t) = item.title.as_ref().filter(|t| !t.trim().is_empty()) {
        return t.clone();
    }
    match item.source {
        WatchSource::Youtube => format!("youtu.be/{}", item.media),
        WatchSource::File => item.media.rsplit('/').next().unwrap_or_default().to_owned(),
    }
}

/// A YouTube id, letter by letter: it becomes part of an address.
fn plain_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `<id>/<name>` on the file server and nothing else.
fn plain_path(media: &str) -> bool {
    let Some((id, name)) = media.split_once('/') else {
        return false;
    };
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~%!*'()+,;=:@&$".contains(&b))
}

/// The state as the page gets it (`null`: nothing is on).
pub fn for_page(
    w: &WatchState,
    server_now: u64,
    may_steer: bool,
    files: Option<&str>,
    language: &str,
    volume: f32,
) -> Value {
    let on = w.current.as_ref().and_then(|c| {
        let address = match c.source {
            WatchSource::Youtube => plain_id(&c.media).then(|| c.media.clone())?,
            WatchSource::File => plain_path(&c.media).then(|| {
                format!(
                    "{}/attachments/{}",
                    files.unwrap_or_default().trim_end_matches('/'),
                    c.media
                )
            })?,
        };
        Some(json!({
            "id": c.id, "youtube": c.source == WatchSource::Youtube, "address": address,
            "playing": w.playing, "pos": moment(w, server_now) as f64 / 1000.,
        }))
    });
    json!({"t": "set", "on": on, "may": may_steer, "lang": language, "volume": volume})
}

/// What our page may tell the app.
#[derive(Debug, PartialEq)]
pub enum Said {
    Ready,
    /// length of the video in milliseconds
    Length(String, u64),
    /// the person used the video itself
    Play(u64),
    Pause(u64),
    Ended(String),
    /// this video does not play here
    Failed(String),
    /// how far from the others, in milliseconds
    Drift(i64),
}

pub fn heard(raw: &str) -> Option<Said> {
    if raw.len() > 1024 {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    let id = || {
        v["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
            .map(str::to_owned)
    };
    // a day is the longest
    let ms = |k: &str| {
        v[k].as_f64()
            .filter(|n| (0.0..=86_400.).contains(n))
            .map(|n| (n * 1000.) as u64)
    };
    Some(match v["t"].as_str()? {
        "ready" => Said::Ready,
        "length" => Said::Length(id()?, ms("s")?),
        "play" => Said::Play(ms("s")?),
        "pause" => Said::Pause(ms("s")?),
        "ended" => Said::Ended(id()?),
        "failed" => Said::Failed(id()?),
        "drift" => Said::Drift(
            (v["s"].as_f64().filter(|n| n.is_finite())?.clamp(-1e5, 1e5) * 1000.) as i64,
        ),
        _ => return None,
    })
}

/// Random enough for a page nobody else sees (std's own hash keys).
fn random() -> u64 {
    use std::hash::{BuildHasher as _, Hasher as _};
    std::hash::RandomState::new().build_hasher().finish()
}

/// A plain name: it goes into the engine's start line and into rules of the
/// page, where a comma, a quote or a semicolon would mean something else.
pub fn plain_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

/// The host as the engine itself reads the address; empty when there is
/// none, it is no plain name, or a name and password stand before it.
pub fn host_of(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .filter(|u| u.username().is_empty() && u.password().is_none())
        .and_then(|u| u.host_str().filter(|h| plain_host(h)).map(str::to_owned))
        .unwrap_or_default()
}

/// The page, its rules and the names it may reach.
pub fn page(files: Option<&str>) -> (String, String, Vec<String>) {
    let nonce = format!("{:016x}{:016x}", random(), random());
    // the file server's origin only, for the rules
    let files = files
        .and_then(|f| url::Url::parse(f).ok())
        .filter(|u| matches!(u.scheme(), "https" | "http") && !host_of(u.as_str()).is_empty());
    let origin = files
        .as_ref()
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|| "'none'".into());
    let csp = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; frame-src {YOUTUBE}; media-src {origin}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>html,body{{margin:0;height:100%;overflow:hidden;background:#0a0b12}}\
         iframe,video{{position:absolute;inset:0;width:100%;height:100%;border:0;display:block;background:#0a0b12}}</style></head>\
         <body><script nonce=\"{nonce}\">{}</script></body></html>",
        include_str!("watch.js")
    );
    let hosts = YOUTUBE_HOSTS
        .iter()
        .map(|h| (*h).to_owned())
        .chain(files.and_then(|u| u.host_str().map(str::to_owned)))
        .collect();
    (html, csp, hosts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(source: WatchSource, media: &str) -> WatchState {
        let item = WatchItem {
            id: "i".into(),
            source,
            media: media.into(),
            title: None,
            added_by: String::new(),
        };
        WatchState {
            current: Some(item),
            playing: true,
            position_ms: 5000,
            at: 1000,
            ..Default::default()
        }
    }

    #[test]
    fn everybody_at_one_moment() {
        let mut w = state(WatchSource::Youtube, "dQw4w9WgXcQ");
        assert_eq!(moment(&w, 3500), 7500);
        assert_eq!(moment(&w, 500), 5000, "a clock that runs behind");
        w.playing = false;
        assert_eq!(moment(&w, 99999), 5000);
        assert_eq!(
            (clock(0), clock(123_000), clock(3_723_999)),
            ("0:00".into(), "2:03".into(), "1:02:03".into())
        );
    }

    #[test]
    fn addresses_are_made_here() {
        let on = |s, m: &str| {
            for_page(
                &state(s, m),
                1000,
                true,
                Some("https://files.example/"),
                "ar",
                1.,
            )["on"]
                .clone()
        };
        assert_eq!(
            on(WatchSource::File, "AbC/my%20film.mp4")["address"],
            "https://files.example/attachments/AbC/my%20film.mp4"
        );
        for bad in [
            "../x",
            "a/../b",
            "a/..",
            "a",
            "a/b/c",
            "a/b?c",
            "a/\"b",
            "//evil.example/x",
            "a/",
        ] {
            assert!(on(WatchSource::File, bad).is_null(), "{bad}");
        }
        for bad in ["dQw4w9WgXc", "dQw4w9WgXcQ&x=1", "dQw4w9WgX\"Q"] {
            assert!(on(WatchSource::Youtube, bad).is_null(), "{bad}");
        }
    }

    #[test]
    fn the_page_says_only_this() {
        assert_eq!(heard(r#"{"t":"pause","s":4.5}"#), Some(Said::Pause(4500)));
        assert_eq!(
            heard(r#"{"t":"ended","id":"i"}"#),
            Some(Said::Ended("i".into()))
        );
        for bad in [
            "",
            "[]",
            r#"{"t":"pause"}"#,
            r#"{"t":"pause","s":-1}"#,
            r#"{"t":"pause","s":1e9}"#,
            r#"{"t":"ended","id":""}"#,
            r#"{"t":"open"}"#,
        ] {
            assert_eq!(heard(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_rules_name_two_places() {
        let (html, csp, hosts) = page(Some("http://localhost:14704/x"));
        assert!(
            csp.contains("media-src http://localhost:14704;")
                && csp.contains("frame-src https://www.youtube-nocookie.com;")
        );
        assert!(hosts.contains(&"localhost".to_owned()) && !html.contains("{nonce}"));
        assert!(page(None).1.contains("media-src 'none'"));
        assert!(
            page(Some("https://x.example; script-src *"))
                .1
                .contains("media-src 'none'")
        );
    }
}

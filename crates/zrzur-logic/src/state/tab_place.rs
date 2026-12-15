//! `components/state/stores/tabPlace.ts`: what place an address stands for,
//! so a tab can show a name, a picture and the activity of its channel
//! without drawing it (in-app tabs, P7-19).
//!
//! The video and browser places use `videoPlace.ts` / `browsePlace.ts`,
//! which are not ported here: [`tab_place_with`] takes their
//! `videoFromPath` / `browseFromPath` as functions. [`tab_place`] uses a
//! stand-in that reads the video address without checking the site's id
//! shape (`cleanVideo`) and leaves the browser page unread.

/// `Video` (`videoPlace.ts`): a site name and the video's id on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoRef {
    pub site: String,
    pub id: String,
}

/// `TabPlace`
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabPlace {
    Channel {
        channel_id: String,
        server_id: Option<String>,
    },
    Server {
        server_id: String,
    },
    Friends,
    Home,
    /// the video page (proposal 0040)
    Video {
        video: Option<VideoRef>,
    },
    /// the browser tab (proposal 0041): a web page, or the start page
    Browse {
        page: Option<String>,
    },
    Other {
        path: String,
    },
}

impl TabPlace {
    /// Whether this is `kind: "other"`.
    pub fn is_other(&self) -> bool {
        matches!(self, Self::Other { .. })
    }
}

/// `ID`: a ULID (`[0-9A-HJKMNP-TV-Z]{26}`).
fn is_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'H' | b'J' | b'K' | b'M' | b'N' | b'P'..=b'T' | b'V'..=b'Z'))
}

/// After a matched prefix: `(?:/|$)`.
fn boundary(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with('/')
}

/// `^/<prefix>/ID(?:/|$)`: the id and what follows it.
fn id_after<'a>(path: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let rest = path.strip_prefix(prefix)?;
    let id = rest.get(..26)?;
    let after = &rest[26..];
    (is_id(id) && (boundary(after))).then_some((id, after))
}

/// `^/<word>/?$`
fn is_word_path(path: &str, word: &str) -> bool {
    path.strip_prefix('/')
        .and_then(|p| p.strip_prefix(word))
        .is_some_and(|rest| rest.is_empty() || rest == "/")
}

/// `decodeURIComponent` (None on a malformed escape or invalid UTF-8).
fn decode_uri_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `videoFromPath` without `cleanVideo`'s check of the site and id shape:
/// `^/video/([a-z-]+)/([^/]+)/?$`, the id URI-decoded.
pub fn video_from_path_unchecked(path: &str) -> Option<VideoRef> {
    let rest = path.strip_prefix("/video/")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (site, id) = rest.split_once('/')?;
    if site.is_empty()
        || !site.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        || id.is_empty()
        || id.contains('/')
    {
        return None;
    }
    Some(VideoRef {
        site: site.to_owned(),
        id: decode_uri_component(id)?,
    })
}

/// `isBrowsePath`: whether an app address is the browser tab.
pub fn is_browse_path(path: &str) -> bool {
    path.strip_prefix("/browse").is_some_and(boundary)
}

/// `tabPlace(path)` with the stand-ins described in the module docs.
pub fn tab_place(path: &str) -> TabPlace {
    tab_place_with(path, &video_from_path_unchecked, &|_| None)
}

/// `tabPlace(path)`: the place of an address (pathname only).
pub fn tab_place_with(
    path: &str,
    video_from_path: &dyn Fn(&str) -> Option<VideoRef>,
    browse_from_path: &dyn Fn(&str) -> Option<String>,
) -> TabPlace {
    if let Some((server, after)) = id_after(path, "/server/") {
        if let Some((channel, _)) = id_after(after, "/channel/") {
            return TabPlace::Channel {
                channel_id: channel.to_owned(),
                server_id: Some(server.to_owned()),
            };
        }
    }
    if let Some((channel, _)) = id_after(path, "/channel/") {
        return TabPlace::Channel {
            channel_id: channel.to_owned(),
            server_id: None,
        };
    }
    if let Some((server, _)) = id_after(path, "/server/") {
        return TabPlace::Server {
            server_id: server.to_owned(),
        };
    }
    if is_word_path(path, "friends") {
        return TabPlace::Friends;
    }
    if path == "/" || is_word_path(path, "app") {
        return TabPlace::Home;
    }
    if is_word_path(path, "video") {
        return TabPlace::Video { video: None };
    }
    if let Some(video) = video_from_path(path) {
        return TabPlace::Video { video: Some(video) };
    }
    if is_browse_path(path) {
        return TabPlace::Browse {
            page: browse_from_path(path),
        };
    }
    TabPlace::Other {
        path: path.to_owned(),
    }
}

/// `scheme://host[:port]` of an absolute URL, lower-cased, and the rest.
fn split_origin(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty()
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = format!("{}://{}", scheme, &rest[..end]).to_ascii_lowercase();
    Some((origin, &rest[end..]))
}

/// `tabbablePath(href, origin)`: an address from a link that can open in a
/// tab: one of this app's own places, on this page's origin. Anything else
/// (another site, a file, a dialog address such as /settings or an invite)
/// is left to the link. Resolves absolute, protocol-relative and
/// root-relative links; a path relative to the current page resolves
/// against the origin's root.
pub fn tabbable_path(href: &str, origin: &str) -> Option<String> {
    let origin = origin.trim_end_matches('/').to_ascii_lowercase();
    let href = href.trim();
    let rest: String = if let Some(after) = href.strip_prefix("//") {
        let scheme = origin.split_once("://")?.0;
        let full = format!("{scheme}://{after}");
        let (o, rest) = split_origin(&full)?;
        if o != origin {
            return None;
        }
        rest.to_owned()
    } else if href.contains("://") || href.contains(':') && !href.starts_with('/') {
        // an absolute URL (or another scheme such as mailto:)
        let (o, rest) = split_origin(href)?;
        if o != origin {
            return None;
        }
        rest.to_owned()
    } else if href.starts_with('/') {
        href.to_owned()
    } else {
        format!("/{href}")
    };
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = if rest[..end].is_empty() {
        "/".to_owned()
    } else {
        rest[..end].to_owned()
    };
    (!tab_place(&path).is_other()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "01HZZZZZZZZZZZZZZZZZZZZZZA";
    const C: &str = "01HZZZZZZZZZZZZZZZZZZZZZZB";
    const ORIGIN: &str = "https://app.zrzur.com";

    // ---- tabsLogic.test.ts ("tabs: places") ----

    #[test]
    fn reads_the_place_of_an_address() {
        assert_eq!(
            tab_place(&format!("/server/{S}/channel/{C}")),
            TabPlace::Channel {
                channel_id: C.into(),
                server_id: Some(S.into())
            }
        );
        assert_eq!(
            tab_place(&format!("/channel/{C}/abc")),
            TabPlace::Channel {
                channel_id: C.into(),
                server_id: None
            }
        );
        assert_eq!(
            tab_place(&format!("/server/{S}/events")),
            TabPlace::Server {
                server_id: S.into()
            }
        );
        assert_eq!(tab_place("/friends"), TabPlace::Friends);
        assert_eq!(tab_place("/app"), TabPlace::Home);
        assert_eq!(
            tab_place("/discover"),
            TabPlace::Other {
                path: "/discover".into()
            }
        );
    }

    #[test]
    fn opens_only_our_own_places_from_a_link() {
        assert_eq!(
            tabbable_path(&format!("/channel/{C}"), ORIGIN),
            Some(format!("/channel/{C}"))
        );
        assert_eq!(
            tabbable_path(&format!("{ORIGIN}/server/{S}"), ORIGIN),
            Some(format!("/server/{S}"))
        );
        assert_eq!(
            tabbable_path(&format!("https://evil.example/channel/{C}"), ORIGIN),
            None
        );
        assert_eq!(tabbable_path("/settings/account", ORIGIN), None);
        assert_eq!(tabbable_path("/invite-dialog/abc", ORIGIN), None);
    }

    // ---- extra ----

    #[test]
    fn video_browse_and_edges() {
        assert_eq!(tab_place("/video"), TabPlace::Video { video: None });
        assert_eq!(
            tab_place("/video/youtube/a%20b/"),
            TabPlace::Video {
                video: Some(VideoRef {
                    site: "youtube".into(),
                    id: "a b".into()
                })
            }
        );
        assert_eq!(
            tab_place("/video/youtube/%zz"),
            TabPlace::Other {
                path: "/video/youtube/%zz".into()
            }
        );
        assert_eq!(tab_place("/browse"), TabPlace::Browse { page: None });
        assert_eq!(
            tab_place("/browser"),
            TabPlace::Other {
                path: "/browser".into()
            }
        );
        assert_eq!(tab_place("/"), TabPlace::Home);
        assert_eq!(
            tab_place(&format!("/server/{S}x")),
            TabPlace::Other {
                path: format!("/server/{S}x")
            }
        );
        assert_eq!(
            tab_place("/server/01hzzzzzzzzzzzzzzzzzzzzzza").is_other(),
            true
        );
        assert_eq!(
            tabbable_path(&format!("//app.zrzur.com/channel/{C}?x=1#y"), ORIGIN),
            Some(format!("/channel/{C}"))
        );
        assert_eq!(tabbable_path("mailto:a@b.c", ORIGIN), None);
        assert_eq!(
            tabbable_path("HTTPS://APP.ZRZUR.COM/friends", ORIGIN),
            Some("/friends".into())
        );
    }
}

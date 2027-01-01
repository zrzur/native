//! (lane pages) Watch links, ported from `src/interface/browse/BrowsePage.tsx`
//! and `components/state/stores/browsePlace.ts`.
//!
//! | web                                     | here                          |
//! |-----------------------------------------|-------------------------------|
//! | `BrowsePage` (bar, `Off`, `Gone`)       | [`Page::render`]              |
//! | `readable`, `rest`                      | [`readable`], [`rest`]        |
//! | `WATCH_HOSTS`, `isWatchHost`, `watchPage`, `webPage`, `browsePath`, `browseFromPath`, `pageHost` | [`is_watch_host`], [`watch_page`], [`web_page`], [`browse_route`], [`browse_from_code`], [`page_host`] |
//!
//! On the web the desktop shell lays a view of the watch site over the
//! page's stage once the person turns it on. This app has no web view (by
//! decision of this port), so the page draws what the web draws when the
//! view is not there: the bar and "Open in your browser", which opens the
//! page in the person's browser after the link warning.

use gpui::{
    ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use url::Url;
use zrzur_i18n::t;

use super::super::home_kit::{hrow, tok};
use crate::state::{AppState, Route};

/// `WATCH_HOSTS`
pub const WATCH_HOSTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "kick.com",
    "twitch.tv",
    "tiktok.com",
    "instagram.com",
    "facebook.com",
    "fb.watch",
    "x.com",
    "twitter.com",
    "snapchat.com",
    "douyin.com",
    "vimeo.com",
    "dailymotion.com",
    "dai.ly",
    "streamable.com",
    "bilibili.com",
    "b23.tv",
    "youku.com",
    "v.qq.com",
    "nicovideo.jp",
    "tv.naver.com",
    "chzzk.naver.com",
    "sooplive.co.kr",
    "ted.com",
    "loom.com",
    "spotify.com",
    "soundcloud.com",
    "deezer.com",
];

/// `isWatchHost`
pub fn is_watch_host(host: &str) -> bool {
    let name = host.to_ascii_lowercase();
    let name = name.trim_end_matches('.');
    WATCH_HOSTS
        .iter()
        .any(|site| name == *site || name.ends_with(&format!(".{site}")))
}

/// `webPage`: an http(s) address without a user name, at most 4000 long.
pub fn web_page(text: &str) -> Option<String> {
    let url = Url::parse(text.trim()).ok()?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return None;
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none_or(str::is_empty)
    {
        return None;
    }
    let href = url.to_string();
    (href.len() <= 4000).then_some(href)
}

/// `watchPage`: a page of a watch site, or nothing.
pub fn watch_page(text: &str) -> Option<String> {
    let page = web_page(text)?;
    let host = Url::parse(&page).ok()?.host_str()?.to_owned();
    is_watch_host(&host).then_some(page)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// `toBase64Url`
fn to_base64url(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::new();
    for chunk in b.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        let count = chunk.len() + 1;
        for i in 0..count {
            out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// `fromBase64Url`
fn from_base64url(code: &str) -> Option<String> {
    let mut bits = 0u32;
    let mut have = 0;
    let mut out = vec![];
    for c in code.bytes() {
        let v = B64.iter().position(|x| *x == c)? as u32;
        bits = (bits << 6) | v;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push(((bits >> have) & 0xff) as u8);
        }
    }
    String::from_utf8(out).ok()
}

/// `browsePath` as a route
pub fn browse_route(page: &str) -> Route {
    Route::Browse {
        page: Some(to_base64url(page)),
    }
}

/// `browseFromPath`: the page a route's code stands for.
pub fn browse_from_code(code: &str) -> Option<String> {
    if code.is_empty()
        || !code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return None;
    }
    web_page(&from_base64url(code)?)
}

/// `pageHost`
pub fn page_host(page: &str) -> String {
    match Url::parse(page)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
    {
        Some(h) => h.strip_prefix("www.").map(str::to_owned).unwrap_or(h),
        None => page.to_owned(),
    }
}

/// Marks that turn text around without being seen (`UNSEEN`)
fn unseen(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// `readable`: the address as people read it.
pub fn readable(page: &str) -> String {
    super::video::percent_decode(page)
        .chars()
        .filter(|c| !unseen(*c))
        .collect()
}

/// `rest`: the address without its site, for the bar.
pub fn rest(page: &str) -> String {
    let Ok(url) = Url::parse(page) else {
        return String::new();
    };
    let mut tail = url.path().to_owned();
    if let Some(q) = url.query() {
        tail.push('?');
        tail.push_str(q);
    }
    if let Some(f) = url.fragment() {
        tail.push('#');
        tail.push_str(f);
    }
    let tail = readable(&tail);
    if tail == "/" { String::new() } else { tail }
}

/// `BrowsePage` (`/browse/:page?`).
pub struct Page {
    state: Entity<AppState>,
}

impl Page {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }

    /// `browse [link | code]`
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        if name != "browse" {
            return false;
        }
        let arg = arg.trim();
        let route = if arg.is_empty() {
            Route::Browse { page: None }
        } else if arg.contains("://") {
            browse_route(arg)
        } else {
            Route::Browse {
                page: Some(arg.to_owned()),
            }
        };
        self.state.update(cx, |s, cx| s.navigate(route, cx));
        true
    }
}

/// `BarButton`: 32×32, radius 8, muted icon, hover lifts it.
fn bar_button(id: &'static str, icon: L, label: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(32.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(tok::fg_secondary())
        .hover(|d| {
            d.bg(tok::rgba(240, 241, 248, 0.07))
                .text_color(tok::fg_primary())
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .child(Icon::new(icon).size(px(18.)))
}

impl Render for Page {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match &crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx)) {
            Route::Browse { page: Some(code) } => browse_from_code(code),
            _ => None,
        };
        let Some(current) = page else {
            // `Gone`
            return super::page()
                .items_center()
                .justify_center()
                .child(Icon::new(L::Play).size(px(32.)).text_color(tok::fg_muted()))
                .into_any_element();
        };
        let host = page_host(&current);
        let tail = rest(&current);
        let copy = current.clone();
        let open = current.clone();
        let open2 = current.clone();
        // the address reads left to right in every language
        let address = hrow()
            .id("browse-address")
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .px(px(10.))
            .gap(px(6.))
            .items_center()
            .rounded(px(8.))
            .bg(tok::bg_input())
            .text_size(px(13.))
            .overflow_hidden()
            .whitespace_nowrap()
            .tooltip({
                let full = readable(&current);
                move |window, cx| crate::ui::kit::tooltip::tooltip(full.clone())(window, cx)
            })
            .child(Icon::new(L::Lock).size(px(14.)).text_color(tok::fg_muted()))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(host),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(tok::fg_muted())
                    .child(tail),
            );
        let bar = hrow()
            .flex_none()
            .h(px(56.))
            .px(px(12.))
            .gap(px(4.))
            .items_center()
            .bg(tok::bg_page())
            .border_b_1()
            .border_color(tok::border_subtle())
            .child(address)
            .child(
                bar_button("browse-copy", L::Copy, t("Copy link").into_owned()).on_click(
                    move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                    },
                ),
            )
            .child(
                bar_button(
                    "browse-open",
                    L::SquareArrowOutUpRight,
                    t("Open in your browser").into_owned(),
                )
                .on_click(move |_, window, cx| {
                    crate::ui::interactions::open_link(&open, window, cx)
                }),
            );
        // `Off`: watching here is not offered in this app; the person chooses
        let off = v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .p(px(24.))
            .child(
                hrow()
                    .id(SharedString::from("browse-off-open"))
                    .gap(px(8.))
                    .items_center()
                    .h(px(36.))
                    .px(px(14.))
                    .rounded(px(10.))
                    .bg(tok::rgba(240, 241, 248, 0.07))
                    .hover(|d| d.bg(tok::rgba(240, 241, 248, 0.12)))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tok::fg_primary())
                    .on_click(move |_, window, cx| {
                        crate::ui::interactions::open_link(&open2, window, cx)
                    })
                    .child(Icon::new(L::SquareArrowOutUpRight).size(px(16.)))
                    .child(t("Open in your browser").into_owned()),
            );
        super::page().child(bar).child(off).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let page = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let Route::Browse { page: Some(code) } = browse_route(page) else {
            panic!()
        };
        assert_eq!(browse_from_code(&code).as_deref(), Some(page));
        assert!(is_watch_host("m.youtube.com"));
        assert!(!is_watch_host("example.com"));
    }
}

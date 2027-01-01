//! `picker/CompositionMediaPicker.tsx` (the floating panel above the
//! message box, at its end) with its GIF and sticker sides:
//! `picker/GifPicker.tsx` (KLIPY through our own GIF service: category
//! tiles, then trending or search results in two balanced columns) and
//! `picker/StickerPicker.tsx` (your own stickers, then the server's,
//! searchable; choosing one sends it at once; your own can be removed with
//! a second press).
//!
//! The GIF service is the web's `VITE_DEV_GIFBOX_URL`: on Zrzur's own
//! server that is `https://api.zrzur.com/gifbox` (self-hosted/production
//! compose.yml), the API's own host, so the native app uses `<API>/gifbox`
//! there. A development build may point elsewhere with `ZRZUR_GIFBOX_URL`.
//! Another server, or none: "GIFs aren't available yet", as on the web
//! without a GIF service.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::Focusable as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ObjectFit, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, Task, Window, deferred, div,
    img, linear_color_stop, linear_gradient, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Escape, Input, InputEvent, InputState};
use gpui_component::v_flex;
use serde::Deserialize;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::chat::tokens;
use crate::ui::colors;
use crate::ui::menus::icons;
use crate::ui::{is_rtl, tf};

/// Which side of the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Gif,
    Sticker,
}

struct Open {
    channel: String,
    side: Side,
    view: Entity<MediaPicker>,
    closed_at: Option<Instant>,
}

#[derive(Default)]
struct Picker(Option<Open>, Option<Instant>);
impl gpui::Global for Picker {}

fn picker(cx: &mut App) -> &mut Picker {
    if !cx.has_global::<Picker>() {
        cx.set_global(Picker::default());
    }
    cx.global_mut::<Picker>()
}

/// Closes the panel (a pick, Escape, a click outside).
pub fn close(cx: &mut App) {
    let p = picker(cx);
    if p.0.take().is_some() {
        p.1 = Some(Instant::now());
    }
    cx.refresh_windows();
}

/// Whether the GIF or sticker side is open for `channel`.
pub fn is_open(channel: &str, side: Side, cx: &App) -> bool {
    cx.try_global::<Picker>()
        .and_then(|p| p.0.as_ref())
        .is_some_and(|o| o.channel == channel && o.side == side)
}

/// `onClickGif` / `onClickSticker`: opens that side, or closes it when it
/// is the one showing.
pub fn toggle(
    state: &Entity<AppState>,
    channel: &str,
    side: Side,
    window: &mut Window,
    cx: &mut App,
) {
    if is_open(channel, side, cx) {
        close(cx);
        return;
    }
    // the click outside that just closed it was on this button
    if picker(cx)
        .1
        .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
    {
        return;
    }
    let (st, ch) = (state.clone(), channel.to_owned());
    let view = cx.new(|cx| MediaPicker::new(st, ch, side, window, cx));
    picker(cx).0 = Some(Open {
        channel: channel.to_owned(),
        side,
        view,
        closed_at: None,
    });
    let _ = picker(cx).0.as_ref().map(|o| o.closed_at);
    cx.refresh_windows();
}

/// The panel, floating above the message box at its end, when open for
/// `channel` (drawn by the composer).
pub fn overlay(channel: &str, cx: &App) -> Option<AnyElement> {
    let open = cx.try_global::<Picker>()?.0.as_ref()?;
    if open.channel != channel {
        return None;
    }
    let rtl = is_rtl();
    Some(
        deferred(
            div()
                .absolute()
                .bottom_full()
                .mb_2()
                .when(rtl, |d| d.left(px(12.)))
                .when(!rtl, |d| d.right(px(12.)))
                // z-picker-pop 160ms standard: from 6px lower (and 0.96,
                // read as 1.6px more) and faded (lane motion)
                .child(crate::ui::kit::presence::css_once(
                    div().relative().child(open.view.clone()),
                    ("media-picker-pop", open.view.entity_id().as_u64() as usize),
                    160,
                    crate::ui::kit::presence::Curve::Standard,
                    |d, t| d.opacity(t).top(px(7.6 * (1. - t))),
                )),
        )
        .with_priority(1)
        .into_any_element(),
    )
}

// ------------------------------------------------------------ GIF service

/// The GIF service for the API at `api` (the signed-in server).
fn gifbox_for(api: Option<&str>) -> Option<String> {
    // (secfix) the token goes there: only a development build takes another address
    if cfg!(debug_assertions)
        && let Some(url) = std::env::var("ZRZUR_GIFBOX_URL")
            .ok()
            .and_then(|s| service_url(&s))
    {
        return Some(url);
    }
    // Zrzur's own server keeps it on the API's host (`handle_path /gifbox/*`
    // in production/Caddyfile): the session token goes to no host it does not
    // already go to. Other servers name theirs nowhere the app can read.
    let api = api?;
    zrzur_core::accounts::is_default_server(api)
        .then(|| format!("{}/gifbox", zrzur_core::accounts::origin_of(api)))
        .and_then(|u| service_url(&u))
}

/// A service that gets the session token: `https://`, or `http://` on this
/// computer only; never an upstream Stoat/Revolt host (`assertAllowedServiceUrl`).
pub(crate) fn service_url(raw: &str) -> Option<String> {
    let url = raw.trim().trim_end_matches('/');
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    let secure = match lower.strip_prefix("https://") {
        Some(rest) => {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            !authority.is_empty() && !authority.contains('@')
        }
        None => crate::platform::update::is_loopback_http(&lower),
    };
    let authority = lower
        .split("://")
        .nth(1)
        .and_then(|r| r.split(['/', '?', '#']).next())
        .unwrap_or_default();
    let host = authority.rsplit(':').last().unwrap_or_default();
    let upstream = ["stoat.chat", "revolt.chat", "gifbox.me", "revolt.wtf"]
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")));
    (secure && !upstream).then(|| url.to_owned())
}

#[derive(Clone, Debug, Deserialize, Default)]
struct Media {
    #[serde(default)]
    url: String,
    #[serde(default)]
    src: Option<String>,
    #[serde(default)]
    width: f32,
    #[serde(default)]
    height: f32,
}

#[derive(Clone, Debug, Deserialize, Default)]
struct Formats {
    gif: Option<Media>,
    webp: Option<Media>,
    jpg: Option<Media>,
}

#[derive(Clone, Debug, Deserialize, Default)]
struct Files {
    hd: Option<Formats>,
    md: Option<Formats>,
    sm: Option<Formats>,
    xs: Option<Formats>,
}

#[derive(Clone, Debug, Deserialize)]
struct Gif {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    file: Files,
}

impl Gif {
    /// `previewOf`
    fn preview(&self) -> Option<&Media> {
        let f = &self.file;
        f.sm.as_ref()
            .and_then(|s| s.webp.as_ref().or(s.gif.as_ref()))
            .or_else(|| f.xs.as_ref().and_then(|s| s.gif.as_ref()))
            .or_else(|| f.md.as_ref().and_then(|s| s.gif.as_ref()))
    }
    /// `stillOf`
    fn still(&self) -> Option<&Media> {
        self.file.sm.as_ref().and_then(|s| s.jpg.as_ref())
    }
    /// `sendUrlOf`
    fn send_url(&self) -> Option<String> {
        let f = &self.file;
        f.md.as_ref()
            .and_then(|s| s.gif.as_ref())
            .or_else(|| f.hd.as_ref().and_then(|s| s.gif.as_ref()))
            .or_else(|| f.sm.as_ref().and_then(|s| s.gif.as_ref()))
            .map(|m| m.url.clone())
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Category {
    category: String,
    query: String,
    #[serde(default)]
    preview_src: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<Gif>,
    #[serde(default)]
    current_page: u32,
    #[serde(default)]
    has_next: bool,
}

/// `mediaSrc`: the signed link on our GIF service.
fn media_src(base: &str, m: Option<&Media>) -> Option<String> {
    m.and_then(|m| m.src.as_ref()).map(|s| format!("{base}{s}"))
}

async fn gif_get<T: serde::de::DeserializeOwned>(
    url: String,
    token: Option<String>,
) -> Result<T, String> {
    // (lane infra) the client lives in the core: no redirects (the token must
    // never follow one to another host), timeouts, `{ result: false }` check
    let data = zrzur_core::routes_ui::gif_service_get(&url, token).await?;
    serde_json::from_value(data).map_err(|e| e.to_string())
}

fn locale_code() -> String {
    zrzur_i18n::locale()
        .code()
        .split(['-', '_'])
        .next()
        .unwrap_or("en")
        .to_owned()
}

// ------------------------------------------------------------ stickers

use zrzur_core::routes_core::StickerOwner;

#[derive(Clone, Debug, Deserialize)]
struct StickerLike {
    #[serde(rename = "_id")]
    id: String,
    name: String,
    #[serde(default)]
    emoji: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct StickerList {
    stickers: Vec<StickerLike>,
}

/// `matchStickers`: name, emoji or description containing the filter.
fn matches(s: &StickerLike, filter: &str) -> bool {
    let f = filter.trim().to_lowercase();
    f.is_empty()
        || s.name.to_lowercase().contains(&f)
        || s.emoji
            .as_deref()
            .is_some_and(|e| e.contains(filter.trim()))
        || s.description
            .as_deref()
            .is_some_and(|d| d.to_lowercase().contains(&f))
}

#[derive(Clone, PartialEq)]
enum Remove {
    Confirm(String),
    Busy(String),
    Failed(String),
}

// ------------------------------------------------------------ the view

enum Load<T> {
    Loading,
    Failed,
    Ready(T),
}

pub struct MediaPicker {
    state: Entity<AppState>,
    channel: String,
    side: Side,
    search: Entity<InputState>,
    focus: FocusHandle,
    // GIFs
    query: String,
    trending: bool,
    categories: Load<Vec<Category>>,
    cover: Option<String>,
    gifs: Load<Vec<Gif>>,
    next_page: Option<u32>,
    more_busy: bool,
    // stickers
    mine: Load<Vec<StickerLike>>,
    theirs: Load<Vec<StickerLike>>,
    removing: Option<Remove>,
    /// the panel's scroll: only tiles on screen or near it load their
    /// moving picture (the web's lazy images and on-screen videos)
    scroll: gpui::ScrollHandle,
    /// the window's scale: previews are decoded at their drawn size
    scale: f32,
    _debounce: Task<()>,
    _subs: Vec<Subscription>,
}

pub(crate) const WIDTH: f32 = 360.;
pub(crate) const HEIGHT: f32 = 420.;

impl MediaPicker {
    fn new(
        state: Entity<AppState>,
        channel: String,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match side {
            Side::Gif => t("Search KLIPY").into_owned(),
            Side::Sticker => t("Search stickers").into_owned(),
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subs = vec![
            cx.subscribe(&search, |this: &mut Self, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.on_filter(cx);
                }
            }),
        ];
        search.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            state,
            channel,
            side,
            search,
            focus: cx.focus_handle(),
            query: String::new(),
            trending: false,
            categories: Load::Loading,
            cover: None,
            gifs: Load::Loading,
            next_page: None,
            more_busy: false,
            mine: Load::Loading,
            theirs: Load::Loading,
            removing: None,
            scroll: gpui::ScrollHandle::new(),
            scale: window.scale_factor(),
            _debounce: Task::ready(()),
            _subs: subs,
        };
        match side {
            Side::Gif => this.load_categories(cx),
            Side::Sticker => this.load_stickers(cx),
        }
        this
    }

    /// Whether a tile at `y`..`y + h` of the scrolled content is on screen or
    /// within 120 px of it. Animated previews are many frames each
    /// (all of them decoded): 24 GIFs and 30 categories at once took the
    /// picker past 2 GB.
    fn near(&self, y: f32, h: f32) -> bool {
        let top = -f32::from(self.scroll.offset().y);
        let view = f32::from(self.scroll.bounds().size.height).max(HEIGHT);
        // the web's `rootMargin: "120px"`
        y + h >= top - 120. && y <= top + view + 120.
    }

    fn filter(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }

    fn browsing(&self) -> bool {
        self.query.is_empty() && !self.trending
    }

    fn token(&self, cx: &App) -> Option<String> {
        self.state
            .read(cx)
            .api
            .as_ref()
            .and_then(|a| a.token().map(str::to_owned))
    }

    fn gifbox(&self, cx: &App) -> Option<String> {
        gifbox_for(self.state.read(cx).api.as_ref().map(|a| a.base()))
    }

    /// GIF search waits 300 ms after the last key (`setTimeout(…, 300)`).
    fn on_filter(&mut self, cx: &mut Context<Self>) {
        if self.side == Side::Sticker {
            cx.notify();
            return;
        }
        self.trending = false;
        let value = self.filter(cx).trim().to_owned();
        self._debounce = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.query != value {
                    this.query = value;
                    this.load_gifs(1, cx);
                }
            });
        });
        cx.notify();
    }

    fn load_categories(&mut self, cx: &mut Context<Self>) {
        let Some(base) = self.gifbox(cx) else { return };
        self.categories = Load::Loading;
        let token = self.token(cx);
        let loc = locale_code();
        let (b1, b2, t2) = (base.clone(), base.clone(), token.clone());
        cx.spawn(async move |this, cx| {
            #[derive(Deserialize)]
            struct Cats {
                #[serde(default)]
                categories: Vec<Category>,
            }
            let cats = crate::runtime::run(gif_get::<Cats>(
                format!("{b1}/klipy/categories?locale={loc}"),
                token,
            ))
            .await;
            let loc2 = locale_code();
            let cover = crate::runtime::run(gif_get::<Page>(
                format!("{b2}/klipy/gifs?query=&page=1&per_page=24&locale={loc2}"),
                t2,
            ))
            .await;
            let _ = this.update(cx, |this, cx| {
                this.categories = match cats {
                    Ok(Ok(c)) => Load::Ready(c.categories),
                    _ => Load::Failed,
                };
                this.cover = cover.ok().and_then(|r| r.ok()).and_then(|p| {
                    p.data
                        .first()
                        .and_then(|g| media_src(&base, g.preview().or(g.still())))
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn load_gifs(&mut self, page: u32, cx: &mut Context<Self>) {
        let Some(base) = self.gifbox(cx) else { return };
        if page == 1 {
            self.gifs = Load::Loading;
            self.next_page = None;
        } else {
            self.more_busy = true;
        }
        let token = self.token(cx);
        let q: String = url::form_urlencoded::byte_serialize(self.query.as_bytes()).collect();
        let url = format!(
            "{base}/klipy/gifs?query={q}&page={page}&per_page=24&locale={}",
            locale_code()
        );
        let want = self.query.clone();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(gif_get::<Page>(url, token)).await;
            let _ = this.update(cx, |this, cx| {
                if this.query != want {
                    return;
                }
                this.more_busy = false;
                match r {
                    Ok(Ok(p)) => {
                        this.next_page = p.has_next.then_some(p.current_page + 1);
                        match &mut this.gifs {
                            Load::Ready(list) if page > 1 => list.extend(p.data),
                            _ => this.gifs = Load::Ready(p.data),
                        }
                    }
                    _ => {
                        if page == 1 {
                            this.gifs = Load::Failed;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_stickers(&mut self, cx: &mut Context<Self>) {
        let server = self
            .state
            .read(cx)
            .store
            .channels
            .get(&self.channel)
            .and_then(server_of);
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let api2 = api.clone();
        cx.spawn(async move |this, cx| {
            let mine =
                crate::runtime::run(
                    async move { api.stickers::<StickerList>(&StickerOwner::Me).await },
                )
                .await;
            let theirs = match server {
                Some(sv) => Some(
                    crate::runtime::run(async move {
                        api2.stickers::<StickerList>(&StickerOwner::Server(sv))
                            .await
                    })
                    .await,
                ),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.mine = match mine {
                    Ok(Ok(l)) => Load::Ready(l.stickers),
                    _ => Load::Failed,
                };
                this.theirs = match theirs {
                    None => Load::Ready(vec![]),
                    Some(Ok(Ok(l))) => Load::Ready(l.stickers),
                    _ => Load::Failed,
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn send_gif(&mut self, url: String, cx: &mut Context<Self>) {
        let ch = self.channel.clone();
        self.state
            .update(cx, |s, cx| s.send_message(&ch, &url, vec![], cx));
        close(cx);
    }

    fn send_sticker(&mut self, id: String, cx: &mut Context<Self>) {
        let channel = self.channel.clone();
        let state = self.state.clone();
        super::call(
            &state,
            cx,
            move |api| async move { api.send_sticker(&channel, &id).await },
            {
                let st = state.clone();
                move |r, cx| {
                    if let Err(e) = r {
                        st.update(cx, |s, cx| s.show_error(e, cx));
                    }
                }
            },
        );
        close(cx);
    }

    /// `RemoveSticker`: the first press asks, the second (within 4 s) removes.
    fn press_remove(&mut self, id: String, cx: &mut Context<Self>) {
        match &self.removing {
            Some(Remove::Busy(_)) => {}
            Some(Remove::Confirm(c)) if *c == id => {
                self.removing = Some(Remove::Busy(id.clone()));
                let sticker = id.clone();
                let Some(api) = self.state.read(cx).api.clone() else {
                    return;
                };
                cx.spawn(async move |this, cx| {
                    let r = crate::runtime::run(async move {
                        api.delete_sticker(&StickerOwner::Me, &sticker).await
                    })
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        match r {
                            Ok(Ok(())) => {
                                if let Load::Ready(list) = &mut this.mine {
                                    list.retain(|s| s.id != id);
                                }
                                this.removing = None;
                            }
                            _ => {
                                this.removing = Some(Remove::Failed(id.clone()));
                                this.reset_remove_later(cx);
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => {
                self.removing = Some(Remove::Confirm(id));
                self.reset_remove_later(cx);
            }
        }
        cx.notify();
    }

    fn reset_remove_later(&mut self, cx: &mut Context<Self>) {
        let was = self.removing.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                if this.removing == was {
                    this.removing = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.query.clear();
        self.trending = false;
        cx.notify();
    }
}

fn server_of(c: &zrzur_core::models::Channel) -> Option<String> {
    match c {
        zrzur_core::models::Channel::TextChannel { server, .. } => Some(server.clone()),
        _ => None,
    }
}

/// `PickerState`: the bare 30 px icon in a 48 px slot (no tile: Maher
/// 2026-12-15; the web still draws one), the title, the words.
pub(crate) fn picker_state(
    icon: &str,
    title: String,
    body: Option<String>,
    action: Option<AnyElement>,
    p: &crate::theme::Palette,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h(px(140.))
        .items_center()
        .justify_center()
        .gap(px(12.))
        .py(px(18.))
        .px(px(14.))
        .child(
            div()
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icon, 30., p.fg_muted)),
        )
        .child(
            div()
                .text_size(px(16.))
                .line_height(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_center()
                .child(title),
        )
        .children(body.map(|b| {
            let d = div()
                .max_w(px(290.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(p.fg_muted);
            // Arabic wraps through BidiText (plain text puts the lines in reverse order)
            if crate::ui::is_rtl() {
                d.child(crate::ui::bidi_text::BidiText::new("picker-state-body", b))
            } else {
                d.text_center().child(b)
            }
        }))
        .children(action)
        .into_any_element()
}

/// `.z-gif-skeleton`: 112 px raised blocks, two columns, pulsing
/// (`z-gif-pulse 1.2s ease-in-out infinite alternate`: to .35 and back in
/// 2.4 s; still with reduced motion).
fn skeletons(square: bool, p: &crate::theme::Palette) -> AnyElement {
    let cell = |i: usize| {
        let d = div().flex_1().rounded(px(8.)).bg(p.boxed);
        let d = if square { d.h(px(88.)) } else { d.h(px(112.)) };
        crate::ui::kit::skeleton::pulse_with(
            d,
            SharedString::from(format!("gif-skeleton:{i}")),
            2400,
            0.35,
        )
    };
    v_flex()
        .gap(px(6.))
        .children((0..4).map(|r| {
            crate::ui::kit::hrow()
                .gap(px(6.))
                .child(cell(r * 2))
                .child(cell(r * 2 + 1))
        }))
        .into_any_element()
}

impl Render for MediaPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let filter = self.filter(cx);
        let weak = cx.weak_entity();
        let available = self.side == Side::Sticker || self.gifbox(cx).is_some();

        // `.z-picker-search`
        let back = (self.side == Side::Gif && !self.browsing()).then(|| {
            let w = weak.clone();
            div()
                .id("gif-back")
                .size(px(28.))
                .flex_none()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|d| d.bg(p.boxed))
                .child(icons::icon(
                    if crate::ui::is_rtl() {
                        "arrow-right"
                    } else {
                        "arrow-left"
                    },
                    18.,
                    p.fg_muted,
                ))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Back to categories").into_owned(),
                ))
                .on_click(move |_, window, cx| {
                    w.update(cx, |this, cx| this.reset(window, cx)).ok();
                })
        });
        let clear = (!filter.is_empty()).then(|| {
            let w = weak.clone();
            div()
                .id("picker-clear")
                .size(px(28.))
                .flex_none()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|d| d.bg(p.boxed))
                .child(icons::icon("x", 16., p.fg_muted))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Clear search").into_owned(),
                ))
                .on_click(move |_, window, cx| {
                    w.update(cx, |this, cx| this.reset(window, cx)).ok();
                })
        });
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let search = available.then(|| {
            crate::ui::kit::hrow()
                .flex_none()
                .mt(px(12.))
                .mx(px(12.))
                .min_h(px(40.))
                .py(px(4.))
                .when(!rtl, |d| d.pl(px(12.)).pr(px(8.)))
                .when(rtl, |d| d.pr(px(12.)).pl(px(8.)))
                .gap(px(8.))
                .rounded(px(7.))
                .border_1()
                .border_color(if focused {
                    p.accent
                } else {
                    tokens::border_subtle()
                })
                .bg(p.bg_input)
                .when(back.is_none(), |d| {
                    d.child(icons::icon("magnifying-glass", 18., p.fg_muted))
                })
                .children(back)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.search).appearance(false).small()),
                )
                .children(clear)
        });

        let body: AnyElement = match self.side {
            Side::Gif => self.render_gifs(&p, cx),
            Side::Sticker => self.render_stickers(&filter, &p, cx),
        };

        let footer = (self.side == Side::Gif && available).then(|| {
            div()
                .flex_none()
                .py(px(6.))
                .text_center()
                .text_size(px(11.))
                .text_color(p.fg_muted)
                .child("Powered by KLIPY")
        });

        v_flex()
            .id("media-picker")
            .track_focus(&self.focus)
            .w(px(WIDTH))
            .when(available, |d| d.h(px(HEIGHT)))
            .overflow_hidden()
            .rounded(px(crate::ui::kit::shape::menu()))
            .border_1()
            .border_color(tokens::popover_border())
            .bg(tokens::popover_bg())
            .text_color(p.fg_primary)
            .text_size(px(14.))
            .shadow_lg()
            .occlude()
            .on_key_down(|ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    close(cx);
                }
            })
            .capture_action(|_: &Escape, _, cx| close(cx))
            .on_mouse_down_out(|_, _, cx| close(cx))
            .children(search)
            .child(
                div()
                    .id("picker-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
                    .px(px(8.))
                    .pb(px(8.))
                    .pt(px(8.))
                    .when(!available, |d| d.py(px(32.)))
                    .child(body),
            )
            .children(footer)
    }
}

impl MediaPicker {
    fn render_gifs(&mut self, p: &crate::theme::Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(base) = self.gifbox(cx) else {
            return picker_state(
                "gif",
                t("GIFs aren't available yet").into_owned(),
                Some(t("You can still send emoji in the meantime.").into_owned()),
                None,
                p,
            );
        };
        let weak = cx.weak_entity();
        let browsing = self.browsing();
        let retry = |w: gpui::WeakEntity<Self>, browsing: bool| {
            div()
                .id("gif-retry")
                .mt(px(16.))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(6.))
                .bg(tokens::accent_fill())
                .text_color(gpui::white())
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("Try again").into_owned())
                .on_click(move |_, _, cx| {
                    w.update(cx, |this, cx| {
                        if browsing {
                            this.load_categories(cx)
                        } else {
                            this.load_gifs(1, cx)
                        }
                    })
                    .ok();
                })
                .into_any_element()
        };
        let failed = |w| {
            picker_state(
                "arrow-clockwise",
                t("Couldn't load GIFs").into_owned(),
                Some(t("The GIF service couldn't be reached. Please try again.").into_owned()),
                Some(retry(w, browsing)),
                p,
            )
        };
        if browsing {
            match &self.categories {
                Load::Loading => skeletons(false, p),
                Load::Failed => failed(weak),
                Load::Ready(cats) => {
                    let mut tiles: Vec<AnyElement> = Vec::new();
                    let w = weak.clone();
                    tiles.push(category_tile(
                        "gif-trending".into(),
                        t("Trending GIFs").into_owned(),
                        self.cover
                            .clone()
                            .map(|s| crate::image_cache::fit(&s, WIDTH / 2., 84., self.scale)),
                        true,
                        p,
                        Rc::new(move |cx: &mut App| {
                            w.update(cx, |this, cx| {
                                this.trending = true;
                                this.query.clear();
                                this.load_gifs(1, cx);
                            })
                            .ok();
                        }),
                    ));
                    for (i, c) in cats.iter().enumerate() {
                        let (w, q) = (weak.clone(), c.query.clone());
                        // rows of two, 84 high with 6 between; the first
                        // row's start is Trending (`loading="lazy"` on the web)
                        let y = ((i + 1) / 2) as f32 * 90.;
                        tiles.push(category_tile(
                            SharedString::from(format!("gif-cat:{i}")),
                            c.category.clone(),
                            c.preview_src
                                .as_ref()
                                .filter(|_| self.near(y, 84.))
                                .map(|s| {
                                    crate::image_cache::fit(
                                        &format!("{base}{s}"),
                                        WIDTH / 2.,
                                        84.,
                                        self.scale,
                                    )
                                }),
                            false,
                            p,
                            Rc::new(move |cx: &mut App| {
                                let q = q.clone();
                                w.update(cx, |this, cx| {
                                    this.query = q.clone();
                                    this.load_gifs(1, cx);
                                    cx.notify();
                                })
                                .ok();
                                // the field shows the category's words
                                let _ = q;
                            }),
                        ));
                    }
                    let mut rows = Vec::new();
                    let mut it = tiles.into_iter();
                    while let Some(a) = it.next() {
                        let b = it.next();
                        rows.push(
                            crate::ui::kit::hrow()
                                .gap(px(6.))
                                .child(div().flex_1().min_w_0().child(a))
                                .child(div().flex_1().min_w_0().children(b))
                                .into_any_element(),
                        );
                    }
                    v_flex().gap(px(6.)).children(rows).into_any_element()
                }
            }
        } else {
            match &self.gifs {
                Load::Loading => skeletons(false, p),
                Load::Failed => failed(weak),
                Load::Ready(gifs) => {
                    // two columns, each GIF to the shorter one
                    let mut cols: [Vec<AnyElement>; 2] = [vec![], vec![]];
                    let mut heights = [0f32; 2];
                    let mut tops = [0f32; 2];
                    let col_w = (WIDTH - 16. - 8.) / 2.;
                    for (i, g) in gifs.iter().enumerate() {
                        let Some(media) = g.preview() else { continue };
                        let side = if heights[0] <= heights[1] { 0 } else { 1 };
                        let ratio = media.height / media.width.max(1.);
                        heights[side] += ratio;
                        let h = (col_w * ratio).max(72.);
                        let (y, scale) = (tops[side], self.scale);
                        tops[side] += h + 8.;
                        // the moving preview on screen, the still frame (a few
                        // KB) elsewhere, as the web's poster and on-screen video
                        let moving = self.near(y, h) || g.still().is_none();
                        let src = if moving {
                            media_src(&base, Some(media)).or_else(|| media_src(&base, g.still()))
                        } else {
                            media_src(&base, g.still())
                        };
                        let url = g.send_url();
                        let w = weak.clone();
                        let title = g
                            .title
                            .clone()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| t("Send GIF").into_owned());
                        let accent = p.accent;
                        let raised = p.boxed;
                        let muted = p.fg_muted;
                        let tile = div()
                            .id(SharedString::from(format!("gif:{i}")))
                            .group(SharedString::from(format!("gif:{i}")))
                            .relative()
                            .w_full()
                            .h(px(h))
                            .mb(px(8.))
                            .overflow_hidden()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .hover(move |d| d.border_color(accent))
                            .bg(raised)
                            // decoded at the tile's drawn size: KLIPY's animated
                            // previews kept whole took the picker past 2 GB
                            .children(src.map(|s| {
                                img(SharedString::from(crate::image_cache::fit(
                                    &s, col_w, h, scale,
                                )))
                                .size_full()
                                .rounded(px(8.))
                                .object_fit(ObjectFit::Cover)
                                .with_fallback(move || {
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icons::icon("gif", 28., muted))
                                        .into_any_element()
                                })
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .pt(px(12.))
                                    .px(px(8.))
                                    .pb(px(8.))
                                    // (lane detailA) the tile's bottom corners
                                    .rounded_b(px(7.))
                                    .bg(linear_gradient(
                                        180.,
                                        linear_color_stop(gpui::transparent_black(), 0.),
                                        linear_color_stop(gpui::black().opacity(0.75), 1.),
                                    ))
                                    .text_color(gpui::white())
                                    .text_size(px(11.))
                                    .opacity(0.)
                                    .group_hover(SharedString::from(format!("gif:{i}")), |s| {
                                        s.opacity(1.)
                                    })
                                    .truncate()
                                    .child(title.clone()),
                            )
                            .tooltip(crate::ui::kit::tooltip::tooltip(title.clone()))
                            .on_click(move |_, _, cx| {
                                if let Some(u) = url.clone() {
                                    w.update(cx, |this, cx| this.send_gif(u, cx)).ok();
                                }
                            });
                        cols[side].push(tile.into_any_element());
                    }
                    let [a, b] = cols;
                    let more = self.next_page.map(|page| {
                        let w = weak.clone();
                        let busy = self.more_busy;
                        div()
                            .id("gif-more")
                            .py(px(12.))
                            .text_center()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .cursor_pointer()
                            .child(if busy {
                                t("Loading GIFs").into_owned()
                            } else {
                                "…".to_owned()
                            })
                            .on_click(move |_, _, cx| {
                                w.update(cx, |this, cx| {
                                    if !this.more_busy {
                                        this.load_gifs(page, cx)
                                    }
                                })
                                .ok();
                            })
                    });
                    v_flex()
                        .child(
                            crate::ui::kit::hrow()
                                .items_start()
                                .gap(px(8.))
                                .child(v_flex().flex_1().min_w_0().children(a))
                                .child(v_flex().flex_1().min_w_0().children(b)),
                        )
                        .children(more)
                        .into_any_element()
                }
            }
        }
    }

    fn render_stickers(
        &mut self,
        filter: &str,
        p: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (mine, theirs) = match (&self.mine, &self.theirs) {
            (Load::Loading, _) | (_, Load::Loading) => return skeletons(true, p),
            (Load::Failed, _) | (_, Load::Failed) => {
                return picker_state(
                    "arrow-clockwise",
                    t("Couldn't load stickers").into_owned(),
                    None,
                    None,
                    p,
                );
            }
            (Load::Ready(a), Load::Ready(b)) => (a.clone(), b.clone()),
        };
        if mine.is_empty() && theirs.is_empty() {
            return picker_state(
                "sticker",
                t("No stickers yet").into_owned(),
                Some(t("Save a sticker you like from a chat, or add your own in Settings → Profile → My stickers.").into_owned()),
                None,
                p,
            );
        }
        let shown_mine: Vec<StickerLike> =
            mine.into_iter().filter(|s| matches(s, filter)).collect();
        let shown_theirs: Vec<StickerLike> =
            theirs.into_iter().filter(|s| matches(s, filter)).collect();
        if shown_mine.is_empty() && shown_theirs.is_empty() {
            return picker_state(
                "magnifying-glass",
                t("No stickers found").into_owned(),
                None,
                None,
                p,
            );
        }
        let server_name = {
            let s = self.state.read(cx);
            s.store
                .channels
                .get(&self.channel)
                .and_then(server_of)
                .and_then(|sv| s.store.servers.get(&sv))
                .map(|s| s.name.clone())
        };
        let weak = cx.weak_entity();
        let section = |title: String, first: bool| {
            div()
                .mx(px(4.))
                .mb(px(6.))
                .mt(px(if first { 4. } else { 14. }))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .when(is_rtl(), |d| d.text_right())
                .child(title)
        };
        let mut out = v_flex();
        if !shown_mine.is_empty() {
            out = out
                .child(section(t("Your stickers").into_owned(), true))
                .child(self.grid(&shown_mine, true, &weak, p, cx));
        }
        if !shown_theirs.is_empty() {
            out = out
                .child(section(
                    server_name.unwrap_or_default(),
                    shown_mine.is_empty(),
                ))
                .child(self.grid(&shown_theirs, false, &weak, p, cx));
        }
        out.into_any_element()
    }

    /// `StickerGrid`: cells of at least 88 px (three across), 6 px apart.
    fn grid(
        &self,
        stickers: &[StickerLike],
        own: bool,
        weak: &gpui::WeakEntity<Self>,
        p: &crate::theme::Palette,
        cx: &App,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let cells: Vec<AnyElement> = stickers
            .iter()
            .map(|st| {
                let url = super::sticker::sticker_url(s, &st.id, true);
                let (w, id) = (weak.clone(), st.id.clone());
                let accent = p.accent;
                let raised = p.boxed;
                let name = st.name.clone();
                let group = SharedString::from(format!("sticker-cell:{}", st.id));
                let tile = div()
                    .id(SharedString::from(format!("sticker-tile:{}", st.id)))
                    .size_full()
                    .p(px(6.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .cursor_pointer()
                    .hover(move |d| d.bg(raised).border_color(accent))
                    .children(url.map(|u| {
                        img(SharedString::from(u))
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                    }))
                    .tooltip(crate::ui::kit::tooltip::tooltip(name.clone()))
                    .on_click(move |_, _, cx| {
                        w.update(cx, |this, cx| this.send_sticker(id.clone(), cx))
                            .ok();
                    });
                let remove = own.then(|| {
                    let state = match &self.removing {
                        Some(Remove::Confirm(i)) if *i == st.id => "confirm",
                        Some(Remove::Busy(i)) if *i == st.id => "busy",
                        Some(Remove::Failed(i)) if *i == st.id => "failed",
                        _ => "idle",
                    };
                    let label = match state {
                        "confirm" => t("Press again to remove").into_owned(),
                        "failed" => t("Couldn't remove this sticker.").into_owned(),
                        _ => tf("Remove {0}", &[crate::ui::arg(st.name.clone())]),
                    };
                    let hot = state == "confirm" || state == "failed";
                    let danger = p.danger;
                    let (w, id) = (weak.clone(), st.id.clone());
                    div()
                        .id(SharedString::from(format!("sticker-remove:{}", st.id)))
                        .absolute()
                        .top(px(4.))
                        .when(!is_rtl(), |d| d.right(px(4.)))
                        .when(is_rtl(), |d| d.left(px(4.)))
                        .size(px(26.))
                        .rounded(px(6.)) // (lane buttons) no icon in a circle
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(if hot { danger } else { tokens::border_subtle() })
                        .bg(if hot { danger } else { p.boxed })
                        .when(!hot, |d| {
                            d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
                        })
                        .when(state == "busy", |d| d.opacity(0.6))
                        .child(icons::icon(
                            "trash",
                            16.,
                            if hot { gpui::white() } else { p.fg_muted },
                        ))
                        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            w.update(cx, |this, cx| this.press_remove(id.clone(), cx))
                                .ok();
                        })
                });
                div()
                    .group(group.clone())
                    .relative()
                    .flex_1()
                    .h(px(108.))
                    .child(tile)
                    .children(remove)
                    .into_any_element()
            })
            .collect();
        // three cells a row (360 − 16 padding, ≥ 88 each)
        let mut rows = Vec::new();
        let mut it = cells.into_iter().peekable();
        while it.peek().is_some() {
            let mut row = crate::ui::kit::hrow().gap(px(6.));
            for _ in 0..3 {
                row = match it.next() {
                    Some(c) => row.child(c),
                    None => row.child(div().flex_1()),
                };
            }
            rows.push(row);
        }
        v_flex().gap(px(6.)).children(rows).into_any_element()
    }
}

/// `CategoryTile`: 2:1, the picture under a dark fade, the name in bold
/// white; "Trending GIFs" on the accent gradient.
fn category_tile(
    id: SharedString,
    label: String,
    image: Option<String>,
    trending: bool,
    p: &crate::theme::Palette,
    on_click: Rc<dyn Fn(&mut App)>,
) -> AnyElement {
    let accent = p.accent;
    let side = p.bg_sidebar;
    let mix = |a: gpui::Hsla, b: gpui::Hsla, k: f32| crate::ui::frame::mix(a, b, k);
    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(84.))
        .overflow_hidden()
        .rounded(px(8.))
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(move |d| d.border_color(accent))
        .bg(p.boxed)
        .when(trending, |d| {
            d.bg(linear_gradient(
                130.,
                linear_color_stop(mix(accent, side, 0.75), 0.),
                linear_color_stop(mix(accent, side, 0.28), 1.),
            ))
        })
        .children(image.map(|s| {
            img(SharedString::from(s))
                .absolute()
                .inset_0()
                .size_full()
                .rounded(px(8.))
                .object_fit(ObjectFit::Cover)
        }))
        .child(div().absolute().inset_0().bg(linear_gradient(
            180.,
            linear_color_stop(gpui::transparent_black(), 0.1),
            linear_color_stop(
                gpui::black().opacity(if trending { 0.25 } else { 0.75 }),
                1.,
            ),
        )))
        .child(
            div()
                .absolute()
                .inset_0()
                .p(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .font_weight(FontWeight::BOLD)
                .text_color(gpui::white())
                .child(label),
        )
        .on_click(move |_, _, cx| on_click(cx))
        .into_any_element()
}

#[cfg(test)]
mod privacy_tests {
    use super::{gifbox_for, service_url};

    #[test]
    fn zrzurs_own_server_has_its_gif_service_on_the_api_host() {
        if std::env::var("ZRZUR_GIFBOX_URL").is_ok() {
            return;
        }
        assert_eq!(
            gifbox_for(Some("https://api.zrzur.com")).as_deref(),
            Some("https://api.zrzur.com/gifbox")
        );
        assert_eq!(
            gifbox_for(Some("https://api.zrzur.com/")).as_deref(),
            Some("https://api.zrzur.com/gifbox")
        );
        assert!(gifbox_for(Some("https://chat.example.org/api")).is_none());
        assert!(gifbox_for(None).is_none());
    }

    #[test]
    fn gif_service_must_be_https_or_this_computer() {
        assert_eq!(
            service_url("https://gif.example.org/").as_deref(),
            Some("https://gif.example.org")
        );
        assert!(service_url("http://127.0.0.1:14705").is_some());
        assert!(service_url("http://localhost:14705/").is_some());
        assert!(service_url("http://gif.example.org").is_none());
        assert!(service_url("http://127.0.0.1.evil.example").is_none());
        assert!(service_url("https://user@gif.example.org").is_none());
        assert!(service_url("https://gifbox.me").is_none());
        assert!(service_url("https://api.stoat.chat").is_none());
        assert!(service_url("ftp://x").is_none());
        assert!(service_url("").is_none());
    }
}

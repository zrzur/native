//! A message's embeds (lane chatfx): `channels/text/MessageEmbeds.tsx`,
//! `messaging/elements/Embed.tsx` and `TextEmbed.tsx`, with
//! `common/lib/gifs.ts` (`isGif`, `isOnlyGifLink`, `isOnlyMediaLink`).
//!
//! - an image embed (or a GIF site's picture) in `SizedContent`; a click
//!   opens the image viewer, a right click the file menu;
//! - a video (and a website's own video): `MediaPlayer` on the app's player
//!   engine (`messages::media::video_player`), played in place;
//! - a website or a bot's text embed: the card (`TextEmbed`), whose site
//!   player (YouTube, Spotify, …) shows as its picture with a play mark that
//!   opens the page, as there are no web frames here.
//!
//! With them: the remove-previews X (`MessageEmbeds` `Corner`) and Save
//! data's tap-to-load tiles (`HeldMedia`, `saveData.ts` `holdsLinkMedia`).

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit, ParentElement,
    Pixels, Point, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
    prelude::FluentBuilder, px,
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
        cx.set_global(SaveData { on: stored_save_data(), loaded: HashSet::new() });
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
    cx.try_global::<SaveData>().filter(|s| s.on).map(|s| &s.loaded)
}

/// Loads the stored Save data choice (the chat calls it once).
pub fn init_save_data(cx: &mut App) {
    ensure_save_data(cx);
}

/// `HeldMedia`'s placeholder: the media box (or `frame`) with the icon and,
/// unless `compact`, "Play GIF" / "Load picture"; a tap loads it.
fn held_tile(cx: &EmbedCtx, key: String, id: String, gif: bool, compact: bool, frame: Option<(f32, f32)>) -> AnyElement {
    held_media(cx.p, key, id, gif, compact, frame, None)
}

/// `shortSize`: "2.4 MB", "35 MB", "640 KB", "12 B".
pub fn short_size(bytes: u64) -> Option<String> {
    match bytes {
        0 => None,
        b if b >= 1_000_000 => {
            let mb = b as f64 / 1_000_000.;
            Some(if mb >= 10. { format!("{} MB", mb.round()) } else { format!("{} MB", (mb * 10.).round() / 10.) })
        }
        b if b >= 1_000 => Some(format!("{} KB", (b as f64 / 1_000.).round())),
        b => Some(format!("{b} B")),
    }
}

/// Whether Save data holds this item back (`held && !wasLoadedByTap(id)`).
pub fn holds(id: &str, cx: &App) -> bool {
    held_set(cx).is_some_and(|loaded| !loaded.contains(id))
}

/// `HeldMedia` (also for a message's pictures): fills its box, or `frame`.
pub fn held_media(p: &Palette, key: String, id: String, gif: bool, compact: bool, frame: Option<(f32, f32)>, size: Option<u64>) -> AnyElement {
    let size = size.and_then(short_size);
    let label = if gif { zrzur_i18n::t("Play GIF") } else { zrzur_i18n::t("Load picture") }.into_owned();
    let raised = tokens::bg_raised();
    let hover = p.hover;
    div()
        .id(SharedString::from(key))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .when_some(frame, |d, (w, h)| d.flex_none().w(px(w)).h(px(h)).max_w_full())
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
        .when(!compact && frame.is_none_or(|(w, h)| w >= 120. && h >= 88.), |d| {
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
                        d.child(div().text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::NORMAL).text_color(p.fg_secondary).child(size))
                    }),
            )
        })
        .into_any_element()
}

// ----------------------------------------------------------- gifs.ts

/// `embedUrl`: an https address without user, password or port.
fn embed_url(e: &v0::Embed) -> Option<url::Url> {
    let value = match e {
        v0::Embed::Website(w) => w.original_url.as_deref().filter(|u| !u.is_empty()).or(w.url.as_deref()),
        v0::Embed::Image(i) => Some(i.url.as_str()),
        v0::Embed::Video(v) => Some(v.url.as_str()),
        v0::Embed::Text(t) => t.url.as_deref(),
        v0::Embed::None => None,
    }?;
    let url = url::Url::parse(value).ok()?;
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none()).then_some(url)
}

fn one_segment(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix).is_some_and(|rest| {
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        !rest.is_empty() && !rest.contains('/')
    })
}

/// `isGif`: only known GIF pages and media.
pub fn is_gif(e: &v0::Embed) -> bool {
    let Some(url) = embed_url(e) else { return false };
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
            let media_host = giphy || host == "i.giphy.com" || host == "media.tenor.com" || host == "static.klipy.com";
            let lower = path.to_ascii_lowercase();
            media_host && [".gif", ".mp4", ".webm", ".webp"].iter().any(|x| lower.ends_with(x))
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
    let Some(url) = embed_url(e) else { return false };
    let gif_link = is_gif(e) && !matches!(e, v0::Embed::Website(w) if w.video.is_none() && w.image.is_none());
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

/// `isPlayerEmbed`: the site plays in its own frame.
fn is_player(special: Option<&v0::Special>) -> bool {
    matches!(
        special,
        Some(
            v0::Special::YouTube { .. }
                | v0::Special::Twitch { .. }
                | v0::Special::Lightspeed { .. }
                | v0::Special::Spotify { .. }
                | v0::Special::Soundcloud
                | v0::Special::Bandcamp { .. }
                | v0::Special::AppleMusic { .. }
                | v0::Special::Streamable { .. }
                | v0::Special::Player { .. }
        )
    )
}

/// The own-link rule: our invite links show their card instead.
fn own_link(url: &str) -> bool {
    crate::ui::invite_card::message_invite_code(url).is_some()
}

/// `shownEmbeds`
fn shown(embeds: &[v0::Embed]) -> impl Iterator<Item = &v0::Embed> {
    embeds.iter().filter(|e| match e {
        v0::Embed::Website(w) => {
            let posted = w.original_url.as_deref().filter(|u| !u.is_empty()).or(w.url.as_deref());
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
    let (fw, fh) = fit(w, h);
    let viewer = if gif {
        Viewer::gif(shown_url.clone(), link.clone(), w, h, Some(cx.channel))
    } else {
        Viewer::embed(shown_url.clone(), link.clone(), w, h, Some(cx.channel))
    };
    let (on_view, on_menu) = (cx.on_view.clone(), cx.on_menu.clone());
    // Save data: nothing loads before a tap (`HeldMedia`, the link as id)
    let held = cx.holds(&link).then(|| held_tile(cx, format!("{id}:held"), link.clone(), gif, false, None));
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
        .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            on_menu(MenuFile::Embed(link.clone()), ev.position, window, cx);
        })
        .map(|d| match held {
            Some(tile) => d.child(tile),
            None => d.child(img(SharedString::from(shown_url)).size_full().rounded(px(10.)).object_fit(ObjectFit::Contain)),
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
        return link_text(format!("{id}:link"), link.clone(), Some(link), 14., FontWeight::NORMAL, cx.p.link);
    };
    let (fw, fh) = fit(w, h);
    let on_menu = cx.on_menu.clone();
    div()
        .id(SharedString::from(id))
        .flex_none()
        .w(px(fw))
        .h(px(fh))
        .max_w_full()
        .rounded(px(10.))
        .overflow_hidden()
        .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            on_menu(MenuFile::Embed(link.clone()), ev.position, window, cx);
        })
        .child(super::messages::media::video_player(&src, fw, fh, cx.p, cx.app))
        .into_any_element()
}

/// A site player (YouTube, Vimeo, Spotify, …): the web shows the site's own
/// frame; here its picture with the play mark, and a click opens the page
/// through the link rules (no web frames in the native app).
fn player_box(cx: &EmbedCtx, id: String, shown_url: String, image: String, page: String, (w, h): (f32, f32)) -> AnyElement {
    let (fw, fh) = fit(w, h);
    let on_menu = cx.on_menu.clone();
    let held = cx.holds(&image).then(|| held_tile(cx, format!("{id}:held"), image.clone(), false, false, None));
    let open = page.clone();
    div()
        .id(SharedString::from(id))
        .relative()
        .flex_none()
        .w(px(fw))
        .h(px(fh))
        .max_w_full()
        .rounded(px(10.))
        .overflow_hidden()
        .bg(gpui::black())
        .cursor_pointer()
        .on_click(move |_, window, cx| super::link_open::open_user_link(&open, &open, window, cx))
        .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            on_menu(MenuFile::Embed(image.clone()), ev.position, window, cx);
        })
        .map(|d| match held {
            Some(tile) => d.child(tile),
            None => d.child(img(SharedString::from(shown_url)).size_full().rounded(px(10.)).object_fit(ObjectFit::Cover)).child(
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div()
                        .size(px(56.))
                        .rounded(px(12.)) // (lane buttons) no icon in a circle
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::black().opacity(0.55))
                        .child(Icon::new(L::Play).size(px(26.)).text_color(gpui::white())),
                ),
            ),
        })
        .into_any_element()
}

// --------------------------------------------------------------- Embed

/// `MessageEmbeds`: every embed the message shows, in order.
pub fn message_embeds(cx: &EmbedCtx, embeds: Option<&[v0::Embed]>) -> Vec<AnyElement> {
    // each sits at the start side of the message (the right in Arabic),
    // whatever direction its own words take
    let rtl = super::is_rtl();
    shown(embeds.unwrap_or(&[]))
        .enumerate()
        .filter_map(|(ix, e)| {
            let (el, card_rtl) = embed(cx, ix, e)?;
            let corner = (cx.can_remove && !matches!(e, v0::Embed::Text(_))).then(|| remove_corner(cx, ix, card_rtl.is_some_and(|r| r != rtl)));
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
fn remove_corner(cx: &EmbedCtx, ix: usize, at_start: bool) -> (AnyElement, bool) {
    let p = cx.p;
    let group = SharedString::from(format!("embed-frame:{}:{ix}", cx.key));
    let (state, channel, message) = (cx.state.clone(), cx.channel.to_owned(), cx.key.to_owned());
    let rtl = super::is_rtl();
    // margin-inline-start -38 (end side) or margin-inline-end -38 (start side)
    let pull_left = at_start == rtl;
    let (muted, primary) = (p.fg_muted, p.fg_primary);
    let el = div()
        .relative()
        .flex_none()
        .mt(px(6.))
        .when(pull_left, |d| d.ml(px(-38.)).mr(px(6.)))
        .when(!pull_left, |d| d.mr(px(-38.)).ml(px(6.)))
        .child(
            div()
                .id(SharedString::from(format!("embed-remove:{}:{ix}", cx.key)))
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(tokens::bg_raised())
                .border_1()
                .border_color(tokens::border_subtle())
                .cursor_pointer()
                .opacity(0.)
                .group_hover(group, |d| d.opacity(1.))
                .tooltip(crate::ui::kit::tooltip::tooltip(zrzur_i18n::t("Remove link previews").into_owned()))
                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if ev.modifiers.shift {
                        let Some(api) = state.read(cx).api.clone() else { return };
                        let (ch, m) = (channel.clone(), message.clone());
                        cx.spawn(async move |_| {
                            let _ = crate::runtime::run(async move { api.remove_embeds(&ch, &m).await }).await;
                        })
                        .detach();
                    } else {
                        crate::ui::modals::message::open_remove_link_previews(window, cx, &state, &channel, &message);
                    }
                })
                .child(Icon::new(L::X).size(px(16.)).text_color(muted))
                .hover(move |d| d.text_color(primary)),
        )
        .into_any_element();
    (el, at_start)
}

/// `Embed`
fn embed(cx: &EmbedCtx, ix: usize, e: &v0::Embed) -> Option<(AnyElement, Option<bool>)> {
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
        return Some((media_box(cx, key, shown, i.url.clone(), (i.width as f32, i.height as f32), gif && video.is_some()), None));
    }
    if let Some(v) = video {
        return Some((video_box(cx, key, v.url.clone(), (v.width as f32, v.height as f32)), None));
    }
    match e {
        v0::Embed::Website(_) | v0::Embed::Text(_) => Some(text_embed(cx, &key, e)),
        _ => None,
    }
}

// ----------------------------------------------------------- TextEmbed

/// `direction`: the card reads in the direction of its first strong letter.
fn card_rtl(text: &str) -> Option<bool> {
    text.chars().find_map(|c| {
        let u = c as u32;
        let latin = c.is_ascii_alphabetic() || (0xC0..=0x24F).contains(&u) || (0x370..=0x3FF).contains(&u) || (0x400..=0x4FF).contains(&u);
        let rtl = (0x590..=0x8FF).contains(&u) || (0xFB1D..=0xFDFF).contains(&u) || (0xFE70..=0xFEFF).contains(&u);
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

fn link_text(id: String, text: String, url: Option<String>, size: f32, weight: FontWeight, colour: gpui::Hsla) -> AnyElement {
    let el = div().id(SharedString::from(id)).min_w_0().truncate().text_size(px(size)).font_weight(weight).text_color(colour);
    match url {
        Some(u) => {
            let shown = text.clone();
            el.cursor_pointer()
                .on_click(move |_, window, cx| super::link_open::open_user_link(&u, &shown, window, cx))
                .child(text)
                .into_any_element()
        }
        None => el.child(text).into_any_element(),
    }
}

/// The card and the direction its own words read in (`dir`).
fn text_embed(cx: &EmbedCtx, key: &str, e: &v0::Embed) -> (AnyElement, Option<bool>) {
    let p = cx.p;
    let (website, rich) = match e {
        v0::Embed::Website(w) => (Some(w), None),
        v0::Embed::Text(t) => (None, Some(t)),
        _ => (None, None),
    };
    let title = website.and_then(|w| w.title.clone()).or_else(|| rich.and_then(|r| r.title.clone()));
    let description = website.and_then(|w| w.description.clone()).or_else(|| rich.and_then(|r| r.description.clone()));
    let url = website.and_then(|w| w.url.clone()).or_else(|| rich.and_then(|r| r.url.clone()));
    let colour = website.and_then(|w| w.colour.clone()).or_else(|| rich.and_then(|r| r.colour.clone()));
    let icon = website.and_then(|w| w.icon_url.clone()).or_else(|| rich.and_then(|r| r.icon_url.clone()));
    let icon = icon.and_then(|u| proxied(cx.s, &u));
    let fields = rich.and_then(|r| r.fields.clone()).unwrap_or_default();
    let rows = field_rows(&fields);

    let words = [
        title.clone(),
        Some(fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(" ")),
        rich.and_then(|r| r.footer.as_ref().map(|f| f.text.clone())),
        description.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let dir = card_rtl(&words);
    let rtl = dir.unwrap_or_else(super::is_rtl);
    let row = move || h_flex().when(rtl, |d| d.flex_row_reverse()); // ltr-ok: the card's own direction (dir=auto)
    let align = move |d: gpui::Div| if rtl { d.text_right() } else { d.text_left() };

    let mut content = v_flex().flex_1().min_w_0().gap(px(8.)).when(rtl, |d| d.items_end());

    // `Author`
    if let Some(author) = rich.and_then(|r| r.author.as_ref()) {
        let pic = author.icon_url.as_deref().and_then(|u| proxied(cx.s, u));
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .when_some(pic, |d, src| d.child(img(SharedString::from(src)).flex_none().size(px(20.)).rounded_full().object_fit(ObjectFit::Cover)))
                .child(link_text(format!("{key}:author"), author.name.clone(), author.url.clone(), 13., FontWeight::SEMIBOLD, p.fg_primary)),
        );
    }

    // the site's name and favicon (`InformationRow`, label small)
    if let Some(site) = website.and_then(|w| w.site_name.clone()) {
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(px(8.))
                .when_some(icon.clone(), |d, src| d.child(img(SharedString::from(src)).flex_none().size(px(14.))))
                .child(div().min_w_0().truncate().text_size(px(11.)).line_height(px(14.)).font_weight(FontWeight::MEDIUM).child(site)),
        );
    }

    // `Title`: 15/600, the link colour only for a link
    if let Some(title) = title.clone() {
        let colour = if url.is_some() { p.link } else { p.fg_primary };
        let text = if rich.is_some() { markdown_shortcodes(&title) } else { title };
        content = content.child(
            row()
                .w_full()
                .items_center()
                .gap(px(8.))
                .when_some(icon.clone().filter(|_| website.is_none()), |d, src| d.child(img(SharedString::from(src)).flex_none().size(px(14.))))
                .child(link_text(format!("{key}:title"), text, url.clone(), 15., FontWeight::SEMIBOLD, colour)),
        );
    }

    // `Description`: 14/20; a bot's is Markdown
    if let Some(d) = description.clone().filter(|d| !d.is_empty()) {
        let el = if rich.is_some() {
            let doc = zrzur_markdown::parse(&d);
            let ctx = Ctx { store: &cx.s.store, server: cx.server, p, key: &format!("{key}:desc") };
            div().w_full().text_size(px(14.)).line_height(px(20.)).child(markdown::with_block_dir(rtl, || markdown::render(&ctx, &doc))).into_any_element()
        } else {
            align(div().w_full().text_size(px(14.)).line_height(px(20.))).child(d).into_any_element()
        };
        content = content.child(el);
    }

    // `FieldRow`s: gap 8 between rows, 16 between fields
    for (r, fs) in rows.iter().enumerate() {
        let mut line = row().w_full().items_start().gap(px(16.));
        for (i, f) in fs.iter().enumerate() {
            let doc = zrzur_markdown::parse(&f.value);
            let ctx = Ctx { store: &cx.s.store, server: cx.server, p, key: &format!("{key}:f{r}:{i}") };
            // one direction for the field (name and value), from its
            // first strong letter, else the card's
            let frtl = card_rtl(&format!("{} {}", f.name, f.value)).unwrap_or(rtl);
            let name = div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary);
            let name = if frtl { name.text_right() } else { name.text_left() };
            line = line.child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(name.child(markdown_shortcodes(&f.name)))
                    .child(div().text_size(px(14.)).line_height(px(20.)).child(markdown::with_fixed_dir(frtl, || markdown::render(&ctx, &doc)))),
            );
        }
        content = content.child(line);
    }

    // `Attachment` for a bot's uploaded file (`embed.media`): the web shows
    // it in the card; here the card stayed empty (Sanad's posts on Zrzur
    // Team, Maher 2026-12-17). A picture opens the viewer, a song or video
    // plays, anything else is a row that opens the file.
    if let Some(file) = rich.and_then(|r| r.media.as_ref())
        && let Some(src) = crate::ui::avatar::file_url(cx.s, file)
    {
        let el: AnyElement = if matches!(file.metadata, v0::Metadata::Image { .. }) || file.content_type.starts_with("image/") {
            let (w, h) = super::chat::fit_message_media(&file.metadata);
            let viewer = Viewer::file(cx.s, file, Some(cx.channel));
            let on_view = cx.on_view.clone();
            div()
                .id(SharedString::from(format!("{key}:media")))
                .flex_none()
                .w(px(w))
                .h(px(h))
                .max_w_full()
                .rounded(px(10.))
                .overflow_hidden()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(v) = viewer.clone() {
                        on_view(v, window, cx);
                    }
                })
                .child(img(SharedString::from(src)).size_full().rounded(px(10.)).object_fit(ObjectFit::Contain))
                .into_any_element()
        } else if let Some(player) = super::messages::media::attachment(file, &src, p, cx.app) {
            player
        } else {
            let open = format!("{src}/original");
            row()
                .id(SharedString::from(format!("{key}:media")))
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .cursor_pointer()
                .text_size(px(14.))
                .text_color(p.fg_primary)
                .child(div().flex_none().child(super::chat::icons::icon("file", 20., p.fg_muted)))
                .child(div().min_w_0().truncate().child(file.filename.clone()))
                .on_click(move |_, window, cx| super::link_open::open_file_link(&open, window, cx))
                .into_any_element()
        };
        content = content.child(el);
    }

    // a bot's picture (`EmbedImage`: at most 320 high, radius 10)
    if let Some(src) = rich.and_then(|r| r.image_url.as_deref()).and_then(|u| proxied(cx.s, u)) {
        content = content.child(if cx.holds(&src) {
            held_tile(cx, format!("{key}:image"), src, false, false, Some((320., 120.)))
        } else {
            img(SharedString::from(src)).max_w_full().max_h(px(320.)).rounded(px(10.)).into_any_element()
        });
    }

    // the site's media
    if let Some(w) = website {
        if is_player(w.special.as_ref()) || w.video.is_some() || w.image.as_ref().is_some_and(|i| matches!(i.size, v0::ImageSize::Large)) {
            if let Some(i) = w.image.as_ref().filter(|i| is_player(w.special.as_ref()) || matches!(i.size, v0::ImageSize::Large) || w.video.is_some())
                && let Some(shown) = proxied(cx.s, &i.url)
                && (w.video.is_none() || is_player(w.special.as_ref()))
            {
                let dims = (i.width as f32, i.height as f32);
                content = content.child(match w.url.clone().filter(|_| is_player(w.special.as_ref())) {
                    Some(page) => player_box(cx, format!("{key}:player"), shown, i.url.clone(), page, dims),
                    None => media_box(cx, format!("{key}:media"), shown, i.url.clone(), dims, false),
                });
            } else if let Some(v) = w.video.as_ref() {
                content = content.child(video_box(cx, format!("{key}:video"), v.url.clone(), (v.width as f32, v.height as f32)));
            }
        }
    }

    // `Footer`: 12px, icon 20, "text · time"
    if let Some(r) = rich
        && (r.footer.is_some() || r.timestamp.is_some())
    {
        let mut words = r.footer.as_ref().map(|f| f.text.clone()).unwrap_or_default();
        if let Some(ts) = &r.timestamp {
            if !words.is_empty() {
                words.push_str(" · ");
            }
            words.push_str(&super::chat::calendar_ms(ts.to_unix_timestamp_ms()).unwrap_or_default());
        }
        let pic = r.footer.as_ref().and_then(|f| f.icon_url.as_deref()).and_then(|u| proxied(cx.s, u));
        content = content.child(
            row()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(p.fg_muted)
                .w_full()
                .min_w_0()
                .when_some(pic, |d, src| d.child(img(SharedString::from(src)).flex_none().size(px(20.)).rounded_full().object_fit(ObjectFit::Cover)))
                // a long footer wraps inside the card (it ran off its edge)
                // in its own direction: "الأذكار: حصن المسلم" keeps its colon
                .child(align(div().flex_1().min_w_0()).child(crate::ui::dir_text::auto(&words))),
        );
    }

    // the small picture beside the words (`PreviewImage`, at most 88)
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
                .child(img(SharedString::from(src)).max_w(px(88.)).max_h(px(88.)).rounded(px(6.)).object_fit(ObjectFit::Cover))
                .into_any_element()
        })
    } else if let Some(src) = rich.and_then(|r| r.thumbnail_url.as_deref()).and_then(|u| proxied(cx.s, u)) {
        Some(if cx.holds(&src) {
            held_tile(cx, format!("{key}:thumb"), src, false, true, Some((48., 48.)))
        } else {
            img(SharedString::from(src)).flex_none().max_w(px(88.)).max_h(px(88.)).rounded(px(6.)).object_fit(ObjectFit::Cover).into_any_element()
        })
    } else if let Some(w) = website
        && let Some(i) = w.image.as_ref().filter(|i| matches!(i.size, v0::ImageSize::Preview))
        && w.video.is_none()
        && !is_player(w.special.as_ref())
        && let Some(src) = proxied(cx.s, &i.url)
    {
        Some(if cx.holds(&i.url) {
            held_tile(cx, format!("{key}:thumb"), i.url.clone(), false, true, Some((48., 48.)))
        } else {
            img(SharedString::from(src)).flex_none().max_w(px(88.)).max_h(px(88.)).rounded(px(6.)).object_fit(ObjectFit::Cover).into_any_element()
        })
    } else {
        None
    };

    let accent = colour.as_deref().and_then(super::chat::css_colour);
    let wide = !rows.is_empty();
    let radius = px(crate::ui::kit::shape::card());
    // (Maher 2026-12-16: in the narrow side chat a card ran off the right
    // edge) as wide as its content up to 420 / 520, never wider than the
    // message column: it shrinks with it and its fields wrap
    let card = row()
        .flex_shrink(1.)
        .min_w_0()
        .max_w(px(if wide { 520. } else { 420. }))
        .items_start()
        .gap(px(12.))
        .p(px(12.))
        .bg(tokens::box_bg())
        .border_color(tokens::box_border())
        .text_color(p.fg_secondary)
        .text_size(px(13.))
        .line_height(px(20.))
        .child(content)
        .children(thumb);
    let Some(c) = accent else {
        return (card.rounded(radius).border_1().into_any_element(), dir);
    };
    // the colour on the start edge, as Discord's embeds: the card sits on a
    // box of that colour, 4 px in from its start, so the colour follows the
    // rounded corners top and bottom instead of a straight bar inside them
    let inner = if rtl {
        card.rounded_l(radius).border_l_1().border_t_1().border_b_1()
    } else {
        card.rounded_r(radius).border_r_1().border_t_1().border_b_1()
    };
    let framed = div()
        .flex_shrink(1.)
        .min_w_0()
        .max_w(px(if wide { 524. } else { 424. }))
        .flex()
        .rounded(radius)
        .bg(c)
        .when(!rtl, |d| d.pl(px(4.)))
        .when(rtl, |d| d.pr(px(4.)))
        .child(inner);
    (framed.into_any_element(), dir)
}

/// `renderSimpleMarkdown` for titles and field names: emoji shortcodes.
fn markdown_shortcodes(text: &str) -> String {
    markdown::shortcodes(&zrzur_markdown::parse(text).plain_text()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(url: &str) -> v0::Embed {
        v0::Embed::Image(v0::Image { url: url.into(), width: 10, height: 10, size: v0::ImageSize::Large })
    }

    #[test]
    fn gifs() {
        assert!(is_gif(&image("https://media.tenor.com/abc/x.gif")));
        assert!(is_gif(&image("https://media2.giphy.com/media/x/giphy.gif")));
        assert!(!is_gif(&image("https://example.com/x.gif")));
        assert!(is_only_media("https://example.com/x.png", Some(&[image("https://example.com/x.png")])));
        assert!(!is_only_media("look https://example.com/x.png", Some(&[image("https://example.com/x.png")])));
    }
}

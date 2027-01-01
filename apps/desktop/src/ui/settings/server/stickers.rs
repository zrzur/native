//! Stickers, ported from the web's `pages.tsx` `StickersPage`,
//! `stickers/StickerList.tsx` (upload a picture with a name, a description
//! and an emoji, see the stickers, remove one) and
//! `messaging/stickers/stickerFile.ts` (the checks before upload).
//!
//! Routes (`stoat.js/src/solid/stickers.ts`): `GET /servers/:id/stickers`
//! (`{ stickers, limit }`), `PUT /servers/:id/stickers/:file` (upload tag
//! `stickers`), `DELETE /servers/:id/stickers/:sticker`; pictures at
//! `{files}/stickers/:id`.

use std::path::PathBuf;

use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde::Deserialize;
use serde_json::json;
use zrzur_i18n::{t, t_args};

use super::layout::{Need, anchor, bits, field, have, page_stack, upload_limit};
use super::soundboard::{empty_line, hint, is_one_emoji, remove_confirm};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, section};
use crate::ui::{api_call, colors};

/// Longest side of a sticker, in pixels (`STICKER_MAX_SIDE`)
pub const STICKER_MAX_SIDE: u32 = 320;
/// Largest sticker file when the server names no limit
pub const STICKER_DEFAULT_BYTES: u64 = 512_000;
/// Own stickers without Zrzur Plus (backend `USER_STICKERS_FREE`, owner 2026-12-12)
pub const USER_STICKERS_FREE: u64 = 15;
/// Own stickers with Zrzur Plus (backend `USER_STICKERS_PLUS`)
pub const USER_STICKERS_PLUS: u64 = 120;

/// How many own stickers you may keep: the number the server sends
/// (`GET /users/@me/stickers` `limit`), else 15, or 120 with Plus.
pub fn own_sticker_limit(server: u64, plus: bool) -> u64 {
    match server {
        0 if plus => USER_STICKERS_PLUS,
        0 => USER_STICKERS_FREE,
        n => n,
    }
}

/// Whether to say what Plus gives: your own stickers, below the Plus number.
pub fn offers_plus(own: bool, limit: u64) -> bool {
    own && limit > 0 && limit < USER_STICKERS_PLUS
}

/// A sticker of a server
#[derive(Clone, Debug, Deserialize)]
pub struct Sticker {
    #[serde(rename = "_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub emoji: Option<String>,
}

#[derive(Deserialize)]
struct List {
    stickers: Vec<Sticker>,
    #[serde(default)]
    limit: u64,
}

/// `StickerProblem`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickerProblem {
    Type,
    Size,
    AnimatedTooBig,
    Unreadable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Png,
    Gif,
    Webp,
}

fn kind_of(bytes: &[u8]) -> Option<Kind> {
    if bytes.len() >= 8 && bytes[0] == 0x89 && &bytes[1..4] == b"PNG" {
        Some(Kind::Png)
    } else if bytes.starts_with(b"GIF8") {
        Some(Kind::Gif)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Kind::Webp)
    } else {
        None
    }
}

/// `isAnimatedPicture`: APNG, animated WebP, or a GIF of more than one frame.
pub fn is_animated(bytes: &[u8]) -> bool {
    match kind_of(bytes) {
        Some(Kind::Png) => {
            let mut at = 8;
            while at + 8 <= bytes.len() {
                let len =
                    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                        as usize;
                match &bytes[at + 4..at + 8] {
                    b"acTL" => return true,
                    b"IDAT" => return false,
                    _ => {}
                }
                at += 12 + len;
            }
            false
        }
        Some(Kind::Webp) => bytes.len() > 20 && &bytes[12..16] == b"VP8X" && bytes[20] & 0x02 != 0,
        Some(Kind::Gif) => bytes
            .windows(2)
            .skip(13)
            .filter(|w| w[0] == 0x21 && w[1] == 0xF9)
            .nth(1)
            .is_some(),
        None => false,
    }
}

/// Width and height from the picture's header.
fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let le24 = |b: &[u8]| b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16;
    match kind_of(bytes)? {
        Kind::Png => {
            let b = bytes.get(16..24)?;
            Some((
                u32::from_be_bytes(b[0..4].try_into().ok()?),
                u32::from_be_bytes(b[4..8].try_into().ok()?),
            ))
        }
        Kind::Gif => {
            let b = bytes.get(6..10)?;
            Some((
                u16::from_le_bytes([b[0], b[1]]) as u32,
                u16::from_le_bytes([b[2], b[3]]) as u32,
            ))
        }
        Kind::Webp => match bytes.get(12..16)? {
            b"VP8X" => {
                let b = bytes.get(24..30)?;
                Some((le24(&b[0..3]) + 1, le24(&b[3..6]) + 1))
            }
            b"VP8 " => {
                let b = bytes.get(26..30)?;
                Some((
                    (u16::from_le_bytes([b[0], b[1]]) & 0x3FFF) as u32,
                    (u16::from_le_bytes([b[2], b[3]]) & 0x3FFF) as u32,
                ))
            }
            b"VP8L" => {
                let b = bytes.get(21..25)?;
                let v = u32::from_le_bytes(b.try_into().ok()?);
                Some(((v & 0x3FFF) + 1, ((v >> 14) & 0x3FFF) + 1))
            }
            _ => None,
        },
    }
}

/// `fitWithin`: width and height that fit in a square of `max`.
pub fn fit_within(width: u32, height: u32, max: u32) -> (u32, u32) {
    let scale = (max as f64 / width.max(height) as f64).min(1.);
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

/// `prepareStickerFile`: the bytes to upload (as they are, or a still
/// picture scaled down to 320 px as PNG) and their file name.
pub fn prepare_sticker(
    name: &str,
    bytes: Vec<u8>,
    max_bytes: u64,
) -> Result<(String, Vec<u8>), StickerProblem> {
    if kind_of(&bytes).is_none() {
        return Err(StickerProblem::Type);
    }
    let (width, height) = picture_size(&bytes).ok_or(StickerProblem::Unreadable)?;
    if width.max(height) <= STICKER_MAX_SIDE {
        return if bytes.len() as u64 > max_bytes {
            Err(StickerProblem::Size)
        } else {
            Ok((name.to_owned(), bytes))
        };
    }
    if is_animated(&bytes) {
        return Err(StickerProblem::AnimatedTooBig);
    }
    // a still picture: drawn again at 320 px, as PNG (keeps transparency)
    let picture = image::load_from_memory(&bytes).map_err(|_| StickerProblem::Unreadable)?;
    let (w, h) = fit_within(width, height, STICKER_MAX_SIDE);
    let smaller = picture.resize_exact(w, h, image::imageops::FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    smaller
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|_| StickerProblem::Unreadable)?;
    let out = out.into_inner();
    if out.len() as u64 > max_bytes {
        return Err(StickerProblem::Size);
    }
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    Ok((format!("{stem}.png"), out))
}

/// `stickerNameFromFile`: no extension, separators as spaces, 2-30 characters.
pub fn sticker_name_from_file(file: &str) -> String {
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    let spaced: String = stem
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = joined
        .chars()
        .take(30)
        .collect::<String>()
        .trim()
        .to_owned();
    if name.chars().count() >= 2 {
        name
    } else {
        String::new()
    }
}

fn sticker_mime(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".apng") {
        "image/apng"
    } else {
        "image/png"
    }
}

pub struct StickersPage {
    state: Entity<AppState>,
    server: String,
    loading: bool,
    stickers: Vec<Sticker>,
    limit: u64,
    name: Entity<InputState>,
    emoji: Entity<InputState>,
    description: Entity<InputState>,
    /// The picked picture, ready to upload: shown from disk until then.
    file: Option<(PathBuf, String, Vec<u8>)>,
    busy: bool,
    error: Option<String>,
    confirming: Option<String>,
    clear_fields: bool,
}

impl StickersPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let emoji = cx.new(|cx| InputState::new(window, cx));
        let description = cx.new(|cx| InputState::new(window, cx));
        for input in [&name, &emoji, &description] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `sticker-file <path>`, `sticker-name <text>`,
        // `sticker-emoji <e>`, `sticker-description <text>`, `sticker-add`,
        // `sticker-remove` (asks), `sticker-remove-confirm` (the first one)
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let set = |input: &Entity<InputState>,
                               window: &mut Window,
                               cx: &mut Context<Self>| {
                        let v = cmd.arg.clone();
                        input.update(cx, |i, cx| i.set_value(v, window, cx));
                    };
                    match cmd.name.as_str() {
                        "sticker-file" => this.picked(PathBuf::from(cmd.arg.trim()), window, cx),
                        "sticker-name" => set(&this.name.clone(), window, cx),
                        "sticker-emoji" => set(&this.emoji.clone(), window, cx),
                        "sticker-description" => set(&this.description.clone(), window, cx),
                        "sticker-add" => this.add(cx),
                        "sticker-remove" => {
                            this.confirming = this.stickers.first().map(|s| s.id.clone());
                            cx.notify();
                        }
                        "sticker-remove-confirm" => {
                            if let Some(s) = this.stickers.first().cloned() {
                                this.remove(s.id, cx);
                            }
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut page = Self {
            state,
            server,
            loading: true,
            stickers: vec![],
            limit: 0,
            name,
            emoji,
            description,
            file: None,
            busy: false,
            error: None,
            confirming: None,
            clear_fields: false,
        };
        page.load(cx);
        page
    }

    /// (lane routes) `StickerList own`: an empty server is your own stickers
    /// (`/users/@me/stickers`, User settings > Profile > My stickers).
    fn own(&self) -> bool {
        self.server.is_empty()
    }

    /// The stickers' route: the server's, or your own.
    fn base(&self) -> zrzur_core::routes_core::StickerOwner {
        zrzur_core::routes_core::StickerOwner::of_server(&self.server)
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let path = self.base();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.stickers::<List>(&path).await },
            |this: &mut Self, r, cx| {
                this.loading = false;
                match r {
                    Ok(list) => {
                        this.stickers = list.stickers;
                        this.limit = if this.own() {
                            own_sticker_limit(list.limit, crate::ui::modals::plus::plus_active(cx))
                        } else {
                            list.limit
                        };
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn max_bytes(&self, cx: &gpui::App) -> u64 {
        match upload_limit(self.state.read(cx), "stickers") {
            0 => STICKER_DEFAULT_BYTES,
            n => n,
        }
    }

    fn max_kb(&self, cx: &gpui::App) -> i64 {
        (self.max_bytes(cx) as f64 / 1000.).round() as i64
    }

    fn is_full(&self) -> bool {
        self.limit > 0 && self.stickers.len() as u64 >= self.limit
    }

    fn problem_text(&self, problem: StickerProblem, cx: &gpui::App) -> String {
        let side = || -> Vec<(&str, zrzur_i18n::Arg<'static>)> {
            vec![("STICKER_MAX_SIDE", (STICKER_MAX_SIDE as i64).into())]
        };
        match problem {
            StickerProblem::Type => t("Pick a PNG, APNG, GIF or WebP picture.").into_owned(),
            StickerProblem::Size => t_args(
                "This picture is too big. Stickers can be up to {0} KB.",
                &[("0", self.max_kb(cx).into())],
            ),
            StickerProblem::AnimatedTooBig => t_args(
                "This moving picture is larger than {STICKER_MAX_SIDE} × {STICKER_MAX_SIDE} pixels. Make it smaller first, so it keeps moving.",
                &side(),
            ),
            StickerProblem::Unreadable => t("This file can't be read as a picture.").into_owned(),
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.picked(path, window, cx));
            }
        })
        .detach();
    }

    /// `pick(file)`: check and prepare it, and name it after the file.
    fn picked(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.file = None;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let prepared = match std::fs::read(&path) {
            Ok(bytes) => prepare_sticker(&file_name, bytes, self.max_bytes(cx)),
            Err(_) => Err(StickerProblem::Unreadable),
        };
        match prepared {
            Ok((name, bytes)) => {
                self.file = Some((path, name, bytes));
                if self.name.read(cx).value().is_empty() {
                    let v = sticker_name_from_file(&file_name);
                    self.name.update(cx, |i, cx| i.set_value(v, window, cx));
                }
            }
            Err(problem) => self.error = Some(self.problem_text(problem, cx)),
        }
        cx.notify();
    }

    fn emoji_valid(&self, cx: &gpui::App) -> bool {
        let e = self.emoji.read(cx).value().trim().to_owned();
        e.is_empty() || is_one_emoji(&e)
    }

    fn can_add(&self, cx: &gpui::App) -> bool {
        let n = self.name.read(cx).value().trim().chars().count();
        self.emoji_valid(cx)
            && (2..=30).contains(&n)
            && self.file.is_some()
            && !self.busy
            && !self.is_full()
    }

    /// `add()`: upload to `stickers`, then `PUT /servers/:id/stickers/:file`.
    fn add(&mut self, cx: &mut Context<Self>) {
        if !self.can_add(cx) {
            return;
        }
        let Some((_, filename, bytes)) = self.file.clone() else {
            return;
        };
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let name = self.name.read(cx).value().trim().to_owned();
        let description = self.description.read(cx).value().trim().to_owned();
        let emoji = self.emoji.read(cx).value().trim().to_owned();
        let stickers = self.base();
        self.busy = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let id = api
                    .upload(
                        &base,
                        "stickers",
                        &filename,
                        &bytes,
                        sticker_mime(&filename),
                    )
                    .await?;
                let mut body = json!({ "name": name });
                if !description.is_empty() {
                    body["description"] = description.into();
                }
                if !emoji.is_empty() {
                    body["emoji"] = emoji.into();
                }
                // the server's refusal when every place is taken, with its number
                match api.create_sticker::<Sticker>(&stickers, &id, &body).await {
                    Ok(sticker) => Ok(Ok(sticker)),
                    Err(e) if e.kind().as_deref() == Some("TooManyStickers") => {
                        Ok(Err(e.number("max")))
                    }
                    Err(e) => Err(e),
                }
            },
            |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(Ok(sticker)) => {
                        this.stickers.retain(|s| s.id != sticker.id);
                        this.stickers.push(sticker);
                        this.file = None;
                        this.clear_fields = true;
                    }
                    Ok(Err(max)) => {
                        if let Some(max) = max {
                            this.limit = max;
                        }
                        this.error = Some(too_many_text(this.own(), this.limit));
                        // the server counts more than this page shows: read them again
                        this.load(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `remove(id)`: `DELETE /servers/:id/stickers/:sticker`.
    fn remove(&mut self, id: String, cx: &mut Context<Self>) {
        self.confirming = None;
        self.error = None;
        let owner = self.base();
        let sticker = id.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.delete_sticker(&owner, &sticker).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(()) => this.stickers.retain(|s| s.id != id),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// The server's `TooManyStickers`, as words (`errors.tsx`)
fn too_many_text(own: bool, max: u64) -> String {
    let args = [("0", (max as i64).into())];
    if own {
        t_args("You keep {0} stickers already. Remove one first.", &args)
    } else {
        t_args(
            "This server has {0} stickers already. Remove one first.",
            &args,
        )
    }
}

impl Render for StickersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.clear_fields {
            self.clear_fields = false;
            for input in [
                self.name.clone(),
                self.emoji.clone(),
                self.description.clone(),
            ] {
                input.update(cx, |i, cx| i.set_value("", window, cx));
            }
        }
        let p = colors(cx);
        let s = self.state.read(cx);
        // Manage Customisation (emoji) covers stickers too
        let needs = (!self.own()
            && !have(s, &self.server, bits::MANAGE_CUSTOMISATION)
            && !have(s, &self.server, bits::MANAGE_STICKERS))
        .then_some(Need::ManageStickers);
        let files = s.config.as_ref().and_then(|c| c.files_url());
        let full = self.is_full();
        let can_add = self.can_add(cx);
        let emoji_valid = self.emoji_valid(cx);
        let max_kb = self.max_kb(cx);

        // [tile] [Name ..............] [Emoji]   (tile: Name top to Description bottom)
        // [tile] [Description ...............]
        // [hint ...................] [Add sticker]
        let tile_disabled = full || self.busy;
        let tip = if self.file.is_some() {
            t("Choose another")
        } else {
            t("Choose a picture")
        }
        .into_owned();
        let (accent, hover_fg) = (p.accent, p.fg_primary);
        let tile = div()
            .id("sticker-file")
            .flex_none()
            .mt(px(28.))
            .size(px(if crate::ui::screens::phone() {
                96.
            } else {
                128.
            }))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.field)
            .flex()
            .items_center()
            .justify_center()
            .text_color(p.fg_muted)
            .child(match &self.file {
                Some((path, _, _)) => img(path.clone())
                    .size_full()
                    .rounded(px(12.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                None => Icon::new(L::Image).size(px(28.)).into_any_element(),
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            .when(tile_disabled, |d| d.opacity(0.5))
            .when(!tile_disabled, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.text_color(hover_fg).border_1().border_color(accent))
                    .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
            });
        let add_label = if self.busy {
            t("Uploading…")
        } else {
            t("Add sticker")
        };
        let add = parts::button(&p, "sticker-add", add_label.into_owned(), Variant::Filled)
            .w(px(160.))
            .h(px(44.))
            .when(!can_add, |d| d.opacity(0.5))
            .when(can_add, |d| {
                d.on_click(cx.listener(|this, _, _, cx| this.add(cx)))
            });
        let hint_line = match &self.error {
            Some(e) => hint(&p, e.clone(), true),
            None if full && self.own() => {
                hint(&p, t("All your sticker places are used. Remove a sticker, or get Zrzur Plus for more.").into_owned(), false)
            }
            None if full => hint(&p, t("All sticker slots are used. Remove a sticker, or add Wings to the server for more.").into_owned(), false),
            None if !emoji_valid => hint(&p, t("Use a single emoji.").into_owned(), false),
            None => hint(
                &p,
                t_args(
                    "A PNG, APNG, GIF or WebP picture of up to {0} KB and {STICKER_MAX_SIDE} × {STICKER_MAX_SIDE} pixels, then a name of at least 2 characters.",
                    &[("0", max_kb.into()), ("STICKER_MAX_SIDE", (STICKER_MAX_SIDE as i64).into())],
                ),
                false,
            ),
        };
        // a narrow window: the fields and the button one under another
        let phone = crate::ui::screens::phone();
        let upload = v_flex()
            .w_full()
            .gap(px(12.))
            .p(px(20.))
            .child(
                hrow()
                    .w_full()
                    .items_start()
                    .gap(px(16.))
                    .child(tile)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(12.))
                            .child(
                                hrow()
                                    .w_full()
                                    .items_end()
                                    .gap(px(16.))
                                    .when(phone, |d| d.flex_col().gap(px(12.)))
                                    .child(
                                        div()
                                            .map(|d| if phone { d.w_full() } else { d.flex_1() })
                                            .min_w_0()
                                            .child(field(
                                                &p,
                                                "sticker-name",
                                                Some(t("Name").into_owned().into()),
                                                &self.name,
                                                Some(30),
                                                window,
                                                cx,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .map(|d| if phone { d.w_full() } else { d.w(px(160.)) })
                                            .child(field(
                                                &p,
                                                "sticker-emoji",
                                                Some(t("Emoji (optional)").into_owned().into()),
                                                &self.emoji,
                                                None,
                                                window,
                                                cx,
                                            )),
                                    ),
                            )
                            .child(field(
                                &p,
                                "sticker-description",
                                Some(t("Description (optional)").into_owned().into()),
                                &self.description,
                                Some(100),
                                window,
                                cx,
                            )),
                    ),
            )
            .child(
                hrow()
                    .w_full()
                    .items_center()
                    .gap(px(16.))
                    .when(phone, |d| {
                        if crate::ui::is_rtl() {
                            d.flex_col().items_start()
                        } else {
                            d.flex_col().items_end()
                        }
                    })
                    .child(
                        div()
                            .map(|d| if phone { d.w_full() } else { d.flex_1() })
                            .min_w_0()
                            .child(hint_line),
                    )
                    .child(add),
            )
            // without Plus: what Plus gives, and the way to it
            .when(offers_plus(self.own(), self.limit), |d| {
                let st = self.state.clone();
                d.child(
                    hrow()
                        .w_full()
                        .items_center()
                        .gap(px(16.))
                        .child(div().flex_1().min_w_0().child(hint(
                            &p,
                            t_args(
                                "With Zrzur Plus you can keep up to {0} stickers.",
                                &[("0", (USER_STICKERS_PLUS as i64).into())],
                            ),
                            false,
                        )))
                        .child(
                            parts::button(
                                &p,
                                "sticker-plus",
                                t("See Feather").into_owned(),
                                Variant::Outlined,
                            )
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.open_settings(
                                        crate::state::SettingsTarget::User("plus".into()),
                                        cx,
                                    )
                                })
                            }),
                        ),
                )
            });
        let description = if self.limit > 0 {
            t_args(
                "{0} of {1} stickers left.",
                &[
                    (
                        "0",
                        (self.limit.saturating_sub(self.stickers.len() as u64) as i64).into(),
                    ),
                    ("1", (self.limit as i64).into()),
                ],
            )
        } else if self.own() {
            t("Your own stickers: send them in any chat, larger than emoji.").into_owned()
        } else {
            t("Pictures members send on their own, larger than emoji.").into_owned()
        };
        let add_section = section(t("Add a sticker").into_owned())
            .description(description)
            .child(upload)
            .render(&p);

        let mut list = section(t("Stickers").into_owned());
        if self.loading {
            list = list.child(empty_line(&p, t("Loading…").into_owned()));
        } else if self.stickers.is_empty() {
            list = list.child(empty_line(&p, t("No stickers yet.").into_owned()));
        } else {
            let mut grid = hrow()
                .w_full()
                .flex_wrap()
                .gap(px(12.))
                .py(px(16.))
                .px(px(20.));
            for sticker in &self.stickers {
                let sid = sticker.id.clone();
                let picture = match &files {
                    Some(base) => img(SharedString::from(format!(
                        "{}/stickers/{}",
                        base.trim_end_matches('/'),
                        sticker.id
                    )))
                    .size(px(96.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                    None => div().size(px(96.)).into_any_element(),
                };
                let label = match &sticker.emoji {
                    Some(e) if !e.is_empty() => format!("{e} {}", sticker.name),
                    _ => sticker.name.clone(),
                };
                let control = if self.confirming.as_deref() == Some(sid.as_str()) {
                    let entity = cx.entity().downgrade();
                    let (e2, a) = (entity.clone(), sid.clone());
                    remove_confirm(
                        &p,
                        &format!("sticker-remove-{sid}"),
                        move |_, cx| {
                            let a = a.clone();
                            let _ = entity.update(cx, |this, cx| this.remove(a, cx));
                        },
                        move |_, cx| {
                            let _ = e2.update(cx, |this, cx| {
                                this.confirming = None;
                                cx.notify();
                            });
                        },
                    )
                    .flex_wrap()
                    .justify_center()
                    .into_any_element()
                } else {
                    let (b, name) = (sid.clone(), sticker.name.clone());
                    parts::toolbar_button(
                        &p,
                        SharedString::from(format!("sticker-remove-{sid}")),
                        L::Trash,
                        18.,
                    )
                    .tooltip(move |w, cx| {
                        crate::ui::kit::tooltip::tooltip(t_args(
                            "Remove {0}",
                            &[("0", name.clone().into())],
                        ))(w, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.confirming = Some(b.clone());
                        cx.notify();
                    }))
                    .into_any_element()
                };
                let alt = sticker
                    .description
                    .clone()
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| sticker.name.clone());
                grid = grid.child(
                    v_flex()
                        .id(SharedString::from(format!("sticker-{sid}")))
                        .tooltip(move |w, cx| crate::ui::kit::tooltip::tooltip(alt.clone())(w, cx))
                        .w(px(132.))
                        .items_center()
                        .gap(px(8.))
                        .py(px(12.))
                        .px(px(8.))
                        .rounded(px(12.))
                        .bg(p.field)
                        .child(picture)
                        .child(
                            div()
                                .max_w_full()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(13.))
                                .text_color(p.fg_primary)
                                .font_weight(FontWeight::NORMAL)
                                .child(label),
                        )
                        .child(control),
                );
            }
            list = list.child(grid);
        }

        page_stack().child(anchor(
            &p,
            "stickers",
            None,
            None,
            needs,
            v_flex()
                .w_full()
                .gap(px(24.))
                .child(add_section)
                .child(list.render(&p)),
        ))
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;

    #[test]
    fn own_limit_is_the_servers_else_by_plus() {
        // the server's number wins (free account: 15)
        assert_eq!(own_sticker_limit(15, false), 15);
        assert_eq!(own_sticker_limit(15, true), 15);
        assert_eq!(own_sticker_limit(120, true), 120);
        // no number from the server: 15 without Plus, 120 with it
        assert_eq!(own_sticker_limit(0, false), USER_STICKERS_FREE);
        assert_eq!(own_sticker_limit(0, true), USER_STICKERS_PLUS);
    }

    #[test]
    fn plus_offer_only_for_own_stickers_without_plus() {
        assert!(offers_plus(true, USER_STICKERS_FREE));
        assert!(!offers_plus(true, USER_STICKERS_PLUS));
        assert!(!offers_plus(false, 50)); // a server's stickers go by Wings
        assert!(!offers_plus(true, 0));
    }
}

//! (lane tall) The widgets of the arrangement, as on a phone's home screen:
//! the clock, a picture of one's own, shortcuts, who is in voice, friends
//! online, the conversations and the coming events. Each draws from what the
//! app already knows; none of them does anything while it is not drawn.
//!
//! - the clock wakes once a minute, and stops when nobody drew it since;
//! - the picture is one small copy in the app's folder, decoded at the size
//!   it is shown in, in the app's own picture cache;
//! - long lists are virtual: only the rows in sight are made;
//! - the events are asked for when the widget appears, then at most every
//!   ten minutes while it is drawn.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px, relative,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::grid::Rect;
use crate::state::{AppState, Route};
use crate::ui::frame::tok;
use crate::ui::kit::hrow;
use crate::ui::menus::icons::icon;
use crate::ui::pages::events;
use crate::ui::settings::screen_layout::{self as store, Part};

/// The body of the widget `part` in a box as large as `at`
pub fn render(state: &Entity<AppState>, part: &Part, at: Rect, cx: &mut App) -> AnyElement {
    match part.kind.as_str() {
        "clock" => clock(at, cx),
        "picture" => picture(part, at, cx),
        "shortcuts" => shortcuts(state, part, at, cx),
        "voice" => voice(state, at, cx),
        "friends" => friends(state, at, cx),
        "chats" => chats(state, at, cx),
        "events" => coming(state, cx),
        _ => div().into_any_element(),
    }
}

/// Lets go of what the widgets no longer in the arrangement held
pub fn keep(parts: &[Part]) {
    let has = |kind: &str| parts.iter().any(|p| p.kind == kind);
    if !has("clock") {
        CLOCK.with(|c| c.borrow_mut().take());
    }
    if !has("events") {
        forget_coming();
    }
}

// ---------------------------------------------------------------- shared

/// A widget's small heading: what it is, and how many
fn heading(glyph: &'static str, name: String, count: Option<usize>) -> AnyElement {
    hrow()
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .gap(px(6.))
        .child(icon(glyph, 14., tok::fg_muted()))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::fg_muted())
                .child(name),
        )
        .children(count.map(|n| {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(tok::fg_muted())
                .child(n.to_string())
        }))
        .into_any_element()
}

fn quiet(text: String) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .px(px(16.))
        .pb(px(8.))
        .text_center()
        .text_size(px(13.))
        .text_color(tok::fg_muted())
        .child(crate::ui::dir_text::says(text))
        .into_any_element()
}

/// How many columns of at least `least` fit
fn columns(width: f32, least: f32) -> usize {
    ((width / least).floor() as usize).max(1)
}

/// `count` things in columns, a virtual list of rows `h` high
fn grid_list(
    id: &'static str,
    count: usize,
    cols: usize,
    h: f32,
    cell: impl Fn(usize, &mut App) -> AnyElement + 'static,
) -> AnyElement {
    let list = gpui::uniform_list(id, count.div_ceil(cols), move |range, _, cx| {
        let rows = range
            .map(|r| {
                hrow()
                    .w_full()
                    .h(px(h))
                    .px(px(6.))
                    .children((0..cols).map(|c| {
                        let i = r * cols + c;
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(i < count, |d| d.child(cell(i, cx)))
                    }))
                    .into_any_element()
            })
            .collect();
        crate::ui::kit::image_cache::held_rows(rows, cx)
    });
    div()
        .flex_1()
        .min_h_0()
        .pb(px(6.))
        .child(list.size_full())
        .into_any_element()
}

fn row(id: SharedString, h: f32) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .w_full()
        .h(px(h))
        .px(px(8.))
        .gap(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .active(|d| d.bg(tok::nav_selected()))
}

fn two_lines(name: String, sub: String) -> gpui::Div {
    let sub = crate::ui::dir_text::auto_one(&sub).into_any_element();
    two_lines_of(name, sub)
}

fn two_lines_of(name: String, sub: AnyElement) -> gpui::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .when(crate::ui::is_rtl(), |d| d.items_end())
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(px(14.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(crate::ui::dir_text::auto_one(&name)),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(tok::fg_muted())
                .child(sub),
        )
}

/// Unread: the count of mentions, else a dot
fn news(mentions: usize, unread: bool) -> Option<AnyElement> {
    if mentions > 0 {
        let n = if mentions > 99 {
            "99+".to_owned()
        } else {
            mentions.to_string()
        };
        return Some(
            crate::ui::kit::badge::count_pill(n, tok::mention_badge(), 18., 5., 10.5)
                .into_any_element(),
        );
    }
    unread.then(|| {
        div()
            .flex_none()
            .size(px(7.))
            .rounded_full()
            .bg(tok::fg_primary())
            .into_any_element()
    })
}

// ---------------------------------------------------------------- the clock

/// Milliseconds from `now` (since 1970) to just past the next minute
pub fn to_next_minute(now: i64) -> u64 {
    (60_000 - now.rem_euclid(60_000)) as u64 + 20
}

/// The digits' and the date's size in a box
pub fn clock_sizes(w: f32, h: f32) -> (f32, f32, bool) {
    // low boxes have the date beside the time, others under it
    let beside = h < 112. && w >= 300.;
    let digits = if beside {
        (h * 0.56).min(w * 0.17)
    } else {
        (h * 0.44).min(w * 0.3)
    }
    .clamp(26., 132.);
    (digits, (digits * 0.3).clamp(13., 24.), beside)
}

struct Clock {
    awake: bool,
}

impl Clock {
    fn wake(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(to_next_minute(events::now_ms())))
                    .await;
                // drawn since the last minute? else it sleeps until it is
                let on = this.update(cx, |c, cx| {
                    c.awake = SEEN.with(|s| s.replace(false));
                    cx.notify();
                    c.awake
                });
                if !matches!(on, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

thread_local! {
    static CLOCK: RefCell<Option<Entity<Clock>>> = const { RefCell::new(None) };
    static SEEN: Cell<bool> = const { Cell::new(false) };
    static BOX: Cell<(f32, f32)> = const { Cell::new((0., 0.)) };
}

impl Render for Clock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        SEEN.with(|s| s.set(true));
        if !self.awake {
            self.awake = true;
            self.wake(cx);
        }
        let (w, h) = BOX.with(Cell::get);
        let (digits, small, beside) = clock_sizes(w, h);
        let now = events::now_ms();
        let time = div()
            .flex_none()
            .text_size(px(digits))
            .line_height(px(digits * 1.1))
            .font_weight(FontWeight::BOLD)
            .text_color(tok::fg_primary())
            .child(events::fmt(now, "%H:%M"));
        let day = crate::ui::pages::calendar::long_day(events::local(now).date_naive());
        let date = div()
            .min_w_0()
            .truncate()
            .text_size(px(small))
            .line_height(px(small * 1.35))
            .text_color(tok::fg_secondary())
            .child(day);
        if beside {
            hrow()
                .size_full()
                .px(px(18.))
                .gap(px(18.))
                .justify_center()
                .child(time)
                .child(date)
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .px(px(12.))
                .items_center()
                .justify_center()
                .child(time)
                .child(date.max_w_full())
                .into_any_element()
        }
    }
}

fn clock(at: Rect, cx: &mut App) -> AnyElement {
    let view = CLOCK.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| cx.new(|_| Clock { awake: false }))
            .clone()
    });
    let changed = BOX.with(|b| b.replace((at.w, at.h))) != (at.w, at.h);
    if changed {
        view.update(cx, |_, cx| cx.notify());
    }
    view.into_any_element()
}

// ---------------------------------------------------------------- the picture

/// The longest side a kept copy has: enough for a part as wide as a 1440
/// screen, and never the camera's whole picture
const LONGEST: u32 = 1600;

pub fn pictures_dir() -> PathBuf {
    store::folder().join("pictures")
}

/// The name of a kept copy may only be a plain file name of ours
pub fn own_file(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 80
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !name.starts_with('.')
}

fn copy_small(from: &std::path::Path, to: &std::path::Path, name: &str) -> Option<String> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::open(from)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let turned = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    if picture.width().max(picture.height()) > LONGEST {
        picture = picture.resize(LONGEST, LONGEST, image::imageops::FilterType::Triangle);
    }
    std::fs::create_dir_all(to).ok()?;
    let clear = picture.color().has_alpha();
    let file = format!("{name}.{}", if clear { "png" } else { "jpg" });
    let path = to.join(&file);
    if clear {
        picture
            .save_with_format(path, image::ImageFormat::Png)
            .ok()?;
    } else {
        picture
            .to_rgb8()
            .save_with_format(path, image::ImageFormat::Jpeg)
            .ok()?;
    }
    Some(file)
}

/// Choose the picture of the part `id`
pub fn choose_picture(id: String, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t("Choose a picture").into_owned().into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        set_picture(id, path, cx).await;
    })
    .detach();
}

pub async fn set_picture(id: String, path: PathBuf, cx: &mut gpui::AsyncApp) {
    // a name of its own each time: the cache keeps pictures by their place
    let name = format!("{id}-{}", events::now_ms());
    let dir = pictures_dir();
    let made = cx
        .background_executor()
        .spawn(async move { copy_small(&path, &dir, &name) })
        .await;
    let _ = cx.update(|cx| {
        match made {
            Some(file) => {
                store::change(|l| {
                    if let Some(p) = l.parts.iter_mut().find(|p| p.id == id) {
                        p.file = Some(file);
                    }
                });
                FAILED.with(|f| f.borrow_mut().take());
            }
            None => FAILED.with(|f| *f.borrow_mut() = Some(id)),
        }
        cx.refresh_windows();
    });
}

thread_local! {
    /// the picture part whose last choice could not be read
    static FAILED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Copies no arrangement shows any more go (only files of our own names)
pub fn sweep_pictures() {
    let used = store::pictures_used();
    let Ok(list) = std::fs::read_dir(pictures_dir()) else {
        return;
    };
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if own_file(&name)
            && !used.contains(&name)
            && !used.iter().any(|kept| is_cut_of(&name, kept))
        {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn picture(part: &Part, at: Rect, cx: &App) -> AnyElement {
    let id = part.id.clone();
    let Some(file) = part.file.as_deref().filter(|f| own_file(f)) else {
        let failed = FAILED.with(|f| f.borrow().as_deref() == Some(part.id.as_str()));
        let text = if failed {
            t("This picture could not be opened.")
        } else {
            t("A picture of your own.")
        };
        return super::empty(
            text.into_owned(),
            Some((
                t("Choose a picture").into_owned(),
                Box::new(move |_: &mut Window, cx: &mut App| choose_picture(id.clone(), cx)),
            )),
            cx,
        );
    };
    let path = pictures_dir().join(file);
    let fitted = crate::ui::kit::image_cache::fit_shown(&path.to_string_lossy(), at.w, at.h);
    let Some(size) = fitted
        .rsplit_once('=')
        .and_then(|(_, s)| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
    else {
        return div().into_any_element();
    };
    match cut(file, size, cx) {
        Some(cut) => img(pictures_dir().join(cut))
            .size_full()
            .object_fit(ObjectFit::Cover)
            .rounded(px(9.))
            .into_any_element(),
        None => div().size_full().into_any_element(),
    }
}

/// The name of the piece of `file` that a box of this many device pixels
/// shows. A picture is never opened whole on screen: a tall one in a low
/// strip would keep some 30 MB for the tenth of it that is seen.
fn cut_name(file: &str, (w, h): (u32, u32)) -> String {
    let (stem, kind) = file.rsplit_once('.').unwrap_or((file, "jpg"));
    format!("{stem}.{w}x{h}.{kind}")
}

/// Is `name` a piece ([`cut_name`]) of the kept copy `file`?
fn is_cut_of(name: &str, file: &str) -> bool {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    name != file
        && name
            .strip_prefix(stem)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// The middle of the picture in the box's shape, no larger than the box
fn cut_out(file: &str, (w, h): (u32, u32)) -> Option<()> {
    let dir = pictures_dir();
    let whole = image::open(dir.join(file)).ok()?;
    let (iw, ih) = (whole.width().max(1), whole.height().max(1));
    let scale = (iw as f32 / w as f32).min(ih as f32 / h as f32);
    let (cw, ch) = (
        ((w as f32 * scale) as u32).clamp(1, iw),
        ((h as f32 * scale) as u32).clamp(1, ih),
    );
    let mut piece = whole.crop_imm((iw - cw) / 2, (ih - ch) / 2, cw, ch);
    drop(whole);
    if cw > w {
        piece = piece.resize_exact(w, h, image::imageops::FilterType::Triangle);
    }
    let name = cut_name(file, (w, h));
    // written aside first: a half-written piece is never shown
    let aside = dir.join(format!("{name}.part"));
    if file.ends_with(".png") {
        piece
            .save_with_format(&aside, image::ImageFormat::Png)
            .ok()?;
    } else {
        piece
            .to_rgb8()
            .save_with_format(&aside, image::ImageFormat::Jpeg)
            .ok()?;
    }
    std::fs::rename(&aside, dir.join(&name)).ok()?;
    // the pieces of earlier sizes
    for f in std::fs::read_dir(&dir).ok()?.flatten() {
        let other = f.file_name().to_string_lossy().into_owned();
        if other != name && is_cut_of(&other, file) {
            let _ = std::fs::remove_file(f.path());
        }
    }
    Some(())
}

/// What is known of one picture's piece
#[derive(Default)]
struct Cut {
    /// the piece on screen
    shown: Option<(u32, u32)>,
    /// the size being made
    making: Option<(u32, u32)>,
}

thread_local! {
    static CUTS: RefCell<std::collections::HashMap<String, Cut>> = RefCell::new(Default::default());
}

/// The piece to show now. While the box is being resized the last one stays,
/// and a new one is made once its size has rested for a moment.
fn cut(file: &str, size: (u32, u32), cx: &App) -> Option<String> {
    let (shown, make) = CUTS.with(|c| {
        let mut c = c.borrow_mut();
        let cut = c.entry(file.to_owned()).or_default();
        if cut.shown.is_none() && pictures_dir().join(cut_name(file, size)).is_file() {
            cut.shown = Some(size);
        }
        let make = cut.shown != Some(size) && cut.making != Some(size);
        if make {
            cut.making = Some(size);
        }
        (cut.shown, make)
    });
    if make {
        let file = file.to_owned();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(if shown.is_some() {
                    250
                } else {
                    0
                }))
                .await;
            let wanted = |file: &str| {
                CUTS.with(|c| c.borrow().get(file).and_then(|c| c.making) == Some(size))
            };
            if !wanted(&file) {
                return;
            }
            let f = file.clone();
            let made = cx
                .background_executor()
                .spawn(async move { cut_out(&f, size) })
                .await;
            CUTS.with(|c| {
                if let Some(cut) = c.borrow_mut().get_mut(&file) {
                    if made.is_some() {
                        cut.shown = Some(size);
                        if cut.making == Some(size) {
                            cut.making = None;
                        }
                    }
                }
            });
            // a size that could not be made is not tried again and again
            if made.is_some() {
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }
    shown.map(|size| cut_name(file, size))
}

#[cfg(test)]
mod cut_tests {
    use super::*;

    #[test]
    fn pieces_belong_to_their_picture() {
        let name = cut_name("p3-1766.jpg", (1088, 256));
        assert_eq!(name, "p3-1766.1088x256.jpg");
        assert!(own_file(&name));
        assert!(is_cut_of(&name, "p3-1766.jpg"));
        assert!(is_cut_of("p3-1766.64x64.jpg.part", "p3-1766.jpg"));
        assert!(!is_cut_of("p3-1766.jpg", "p3-1766.jpg"));
        assert!(!is_cut_of("p3-17661.64x64.jpg", "p3-1766.jpg"));
    }
}

// ---------------------------------------------------------------- shortcuts

/// The picture (or icon) of a place, and its name
pub fn place_face(
    s: &AppState,
    p: &crate::theme::Palette,
    path: &str,
    size: f32,
) -> (AnyElement, String, usize, bool) {
    let l = crate::ui::tabs::label(s, path, true);
    let route = crate::ui::tabs::path_route(path);
    let (mentions, unread) = match &route {
        Route::Channel { channel, .. } | Route::Conversation(channel) => {
            (s.store.mention_count(channel), s.store.is_unread(channel))
        }
        Route::Server(server) => {
            let (u, m) = s.store.server_unread(server);
            (m, u)
        }
        _ => (0, false),
    };
    let person = matches!(&route, Route::Conversation(c) if matches!(s.store.channels.get(c), Some(v0::Channel::DirectMessage { .. })));
    let pic = match (l.image, &route) {
        (Some(url), _) if person => crate::ui::avatar::avatar(url, size, p, None),
        (Some(url), Route::Conversation(c)) => {
            crate::ui::avatar::chat_picture(s, c, url, &l.name, size)
        }
        (Some(url), _) => {
            crate::ui::frame::server_icon(url, l.server_name.as_deref().unwrap_or(&l.name), size)
        }
        (None, _) => div()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(
                l.icon.unwrap_or("compass"),
                size * 0.62,
                tok::fg_secondary(),
            ))
            .into_any_element(),
    };
    (pic, l.name, mentions, unread)
}

fn shortcuts(state: &Entity<AppState>, part: &Part, at: Rect, cx: &App) -> AnyElement {
    let s = state.read(cx);
    if part.items.is_empty() {
        let (st, id) = (state.clone(), part.id.clone());
        return super::empty(
            t("The places you go to most, one click away.").into_owned(),
            Some((
                t("Choose shortcuts").into_owned(),
                Box::new(move |window: &mut Window, cx: &mut App| {
                    super::gallery::open_shortcuts(&st, &id, window, cx)
                }),
            )),
            cx,
        );
    }
    // low boxes: a line of pictures with the name beside; else the name under
    let low = at.h < 92.;
    let mut grid = hrow()
        .id(SharedString::from(format!("shortcuts-{}", part.id)))
        .size_full()
        .p(px(8.))
        // arranging: the end belongs to the part's own two buttons
        .when(super::arrange::on() && at.h < 120., |d| {
            if crate::ui::is_rtl() {
                d.pl(px(80.))
            } else {
                d.pr(px(80.))
            }
        })
        .gap(px(4.))
        .flex_wrap()
        .overflow_y_scroll()
        .items_center()
        .content_center()
        .justify_center();
    for path in &part.items {
        let (pic, name, mentions, unread) =
            place_face(s, &crate::ui::colors(cx), path, if low { 28. } else { 40. });
        let (st, go) = (state.clone(), path.clone());
        let full = crate::ui::tabs::label(s, path, true)
            .server_name
            .map(|sv| format!("{name} · {sv}"))
            .unwrap_or_else(|| name.clone());
        let tile = div()
            .id(SharedString::from(format!("shortcut-{path}")))
            .flex()
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .active(|d| d.bg(tok::nav_selected()))
            .tooltip(crate::ui::kit::tooltip::tooltip(full))
            .on_click(move |_, _, cx| go_to(&st, &go, cx));
        let label = div()
            .min_w_0()
            .max_w_full()
            .truncate()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_secondary())
            .child(crate::ui::dir_text::auto_one(&name));
        grid = grid.child(if low {
            let rtl = crate::ui::is_rtl();
            tile.when(rtl, |d| d.flex_row_reverse())
                .h(px(44.))
                .max_w(px(190.))
                .px(px(8.))
                .gap(px(8.))
                .child(div().flex_none().child(pic))
                .child(label)
                .children(news(mentions, unread))
        } else {
            tile.flex_col()
                .w(px(84.))
                .h(px(74.))
                .px(px(4.))
                .pt(px(6.))
                .gap(px(4.))
                .child(div().relative().flex_none().child(pic).children(
                    news(mentions, unread).map(|n| {
                        div()
                            .absolute()
                            .top(px(-4.))
                            .when(crate::ui::is_rtl(), |d| d.left(px(-6.)))
                            .when(!crate::ui::is_rtl(), |d| d.right(px(-6.)))
                            .child(n)
                    }),
                ))
                .child(label)
        });
    }
    grid.into_any_element()
}

/// Goes there in the main page (a voice room is opened, never joined)
fn go_to(state: &Entity<AppState>, path: &str, cx: &mut App) {
    let route = crate::ui::tabs::path_route(path);
    state.update(cx, |s, cx| match route {
        Route::Server(server) => s.open_server(&server, cx),
        route => s.navigate(route, cx),
    });
}

// ---------------------------------------------------------------- voice

fn voice(state: &Entity<AppState>, at: Rect, cx: &App) -> AnyElement {
    let s = state.read(cx);
    // in the order of the servers, then the calls in conversations
    let mut rooms: Vec<(String, String, Option<String>)> = vec![];
    for server in s.store.ordered_servers() {
        for id in crate::ui::sidebar::visible_channels(s, &server.id) {
            if s.store.voice.get(&id).is_some_and(|l| !l.is_empty())
                && let Some(v0::Channel::TextChannel { name, .. }) = s.store.channels.get(&id)
            {
                rooms.push((id, name.clone(), Some(server.id.clone())));
            }
        }
    }
    for c in s.store.conversations() {
        let (v0::Channel::DirectMessage { id, .. } | v0::Channel::Group { id, .. }) = c else {
            continue;
        };
        if s.store.voice.get(id).is_some_and(|l| !l.is_empty()) {
            rooms.push((
                id.clone(),
                crate::ui::tabs::label(s, &format!("/channel/{id}"), false).name,
                None,
            ));
        }
    }
    let people: usize = rooms
        .iter()
        .filter_map(|(id, ..)| s.store.voice.get(id))
        .map(Vec::len)
        .sum();
    let body = v_flex().size_full().child(heading(
        "speaker-high",
        t("In voice now").into_owned(),
        (people > 0).then_some(people),
    ));
    if rooms.is_empty() {
        return body
            .child(quiet(t("Nobody is in voice right now.").into_owned()))
            .into_any_element();
    }
    // a wide one shows the rooms beside each other
    let share = relative(1. / columns(at.w, 330.).min(rooms.len()) as f32);
    let mut list = hrow().w_full().flex_wrap().items_start();
    for (id, name, server) in rooms {
        let route = match &server {
            Some(sv) => Route::Channel {
                server: sv.clone(),
                channel: id.clone(),
            },
            None => Route::Conversation(id.clone()),
        };
        let sub = server
            .as_deref()
            .and_then(|sv| s.store.servers.get(sv))
            .map(|sv| sv.name.clone());
        let st = state.clone();
        let room = v_flex().w(share).min_w_0().pb(px(4.)).child(
            row(SharedString::from(format!("widget-room-{id}")), 32.)
                .child(icon("speaker-high", 18., tok::presence_online()))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(crate::ui::dir_text::auto_one(&name)),
                )
                .children(sub.map(|x| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(tok::fg_muted())
                        .child(crate::ui::dir_text::auto_one(&x))
                }))
                .on_click(move |_, _, cx| {
                    let r = route.clone();
                    st.update(cx, |s, cx| s.navigate(r, cx));
                }),
        );
        list = list.child(
            room.children(crate::ui::voice_channel::sidebar_participants(
                state, &id, cx,
            )),
        );
    }
    body.child(
        div()
            .id("widget-voice")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(6.))
            .pb(px(8.))
            .child(list),
    )
    .into_any_element()
}

// ---------------------------------------------------------------- friends

fn friends(state: &Entity<AppState>, at: Rect, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let mut online: Vec<(String, String)> = s
        .store
        .friends()
        .into_iter()
        .filter(|u| u.online)
        .map(|u| {
            (
                crate::ui::people::name_in(&s.store, &u.id, None),
                u.id.clone(),
            )
        })
        .collect();
    online.sort_by_cached_key(|(name, _)| name.to_lowercase());
    let body = v_flex().size_full().child(heading(
        "users",
        t("Friends online").into_owned(),
        (!online.is_empty()).then_some(online.len()),
    ));
    if online.is_empty() {
        return body
            .child(quiet(
                t("None of your friends is online right now.").into_owned(),
            ))
            .into_any_element();
    }
    let st = state.clone();
    let count = online.len();
    body.child(grid_list(
        "widget-friends",
        count,
        columns(at.w, 230.),
        46.,
        move |i, cx| {
            let p = crate::ui::colors(cx);
            let s = st.read(cx);
            let (name, id) = &online[i];
            let user = s.store.user(id);
            let sub = user
                .map(crate::ui::sidebar::status_text)
                .unwrap_or_default();
            let (st2, uid) = (st.clone(), id.clone());
            row(SharedString::from(format!("widget-friend-{id}")), 44.)
                .child(crate::ui::profile::worn::person(
                    s,
                    user.and_then(|u| u.style.as_ref()),
                    32.,
                    &format!("widget-friend:{id}"),
                    crate::ui::avatar::user_avatar(s, id, None),
                    Some(crate::ui::avatar::presence_of(&p, user)),
                    crate::ui::avatar::Ring::on(p.bg_sidebar),
                    &p,
                    cx,
                ))
                .child(two_lines_of(
                    name.clone(),
                    crate::ui::sidebar::status_words(s, user, &sub, 14.),
                ))
                .on_click(move |_, _, cx| st2.update(cx, |s, cx| s.open_dm(&uid, cx)))
                .into_any_element()
        },
    ))
    .into_any_element()
}

// ---------------------------------------------------------------- conversations

fn chats(state: &Entity<AppState>, at: Rect, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let list: Vec<String> = s
        .store
        .conversations()
        .into_iter()
        .filter_map(|c| match c {
            v0::Channel::DirectMessage { id, .. } | v0::Channel::Group { id, .. } => {
                Some(id.clone())
            }
            _ => None,
        })
        .collect();
    let new = list.iter().filter(|id| s.store.is_unread(id)).count();
    let body = v_flex().size_full().child(heading(
        "chat-circle",
        t("Conversations").into_owned(),
        (new > 0).then_some(new),
    ));
    if list.is_empty() {
        return body
            .child(quiet(t("No conversations yet.").into_owned()))
            .into_any_element();
    }
    let st = state.clone();
    let count = list.len();
    body.child(grid_list(
        "widget-chats",
        count,
        columns(at.w, 230.),
        42.,
        move |i, cx| {
            let s = st.read(cx);
            let id = &list[i];
            let path = format!("/channel/{id}");
            let (pic, name, mentions, unread) = place_face(s, &crate::ui::colors(cx), &path, 28.);
            let open = matches!(&s.route, Route::Conversation(c) if c == id);
            let (st2, go) = (st.clone(), id.clone());
            row(SharedString::from(format!("widget-chat-{id}")), 40.)
                .when(open, |d| d.bg(tok::nav_selected()))
                .child(div().flex_none().child(pic))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .when(crate::ui::is_rtl(), |d| d.text_right())
                        .when(unread, |d| {
                            d.font_weight(FontWeight::BOLD)
                                .text_color(tok::fg_primary())
                        })
                        .when(!unread, |d| d.text_color(tok::fg_secondary()))
                        .child(crate::ui::dir_text::auto_one(&name)),
                )
                .children(news(mentions, unread))
                .on_click(move |_, _, cx| {
                    st2.update(cx, |s, cx| s.navigate(Route::Conversation(go.clone()), cx))
                })
                .into_any_element()
        },
    ))
    .into_any_element()
}

// ---------------------------------------------------------------- events

const AGAIN: Duration = Duration::from_secs(600);

#[derive(Default)]
struct Coming {
    list: Vec<Value>,
    asked: Option<Instant>,
    done: bool,
    failed: bool,
}

thread_local! {
    static COMING: RefCell<Coming> = RefCell::new(Coming::default());
}

/// The list belongs to the account being left, and so does an answer still on its way
pub fn forget_coming() {
    COMING.with(|c| *c.borrow_mut() = Coming::default());
}

/// What is on now or ahead, the nearest first
pub fn ahead(list: &[Value], now: i64) -> Vec<Value> {
    let mut out: Vec<Value> = list
        .iter()
        .filter(|v| events::is_upcoming(v))
        .filter(|v| {
            let end = events::parse_ms(events::js(v, "ends_at"))
                .unwrap_or_else(|| events::starts_ms(v) + 3_600_000);
            end > now || events::status(v) == "Active"
        })
        .cloned()
        .collect();
    out.sort_by_key(events::starts_ms);
    out.truncate(20);
    out
}

fn ask_coming(state: &Entity<AppState>, cx: &mut App) {
    if COMING.with(|c| c.borrow().asked.is_some_and(|a| a.elapsed() < AGAIN)) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let asked = Some(Instant::now());
    COMING.with(|c| c.borrow_mut().asked = asked);
    cx.spawn(async move |cx| {
        let answer = crate::runtime::run(async move { api.my_upcoming_events(40).await }).await;
        COMING.with(|c| {
            let mut c = c.borrow_mut();
            // forgotten since (another account signed in): not this list's answer
            if c.asked != asked {
                return;
            }
            c.done = true;
            match answer {
                Ok(Ok(v)) => {
                    c.list = v
                        .get("events")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    c.failed = false;
                }
                _ => c.failed = true,
            }
        });
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

fn coming(state: &Entity<AppState>, cx: &mut App) -> AnyElement {
    ask_coming(state, cx);
    let s = state.read(cx);
    let (list, done, failed) = COMING.with(|c| {
        let c = c.borrow();
        (ahead(&c.list, events::now_ms()), c.done, c.failed)
    });
    let st = state.clone();
    let body = v_flex().size_full().child(
        div()
            .id("widget-events-all")
            .flex_none()
            .cursor_pointer()
            .child(heading("calendar", t("Coming events").into_owned(), None))
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| s.navigate(Route::MyEvents, cx));
            }),
    );
    if list.is_empty() {
        let text = match (done, failed) {
            (false, _) => return body.into_any_element(),
            (_, true) => t("The events could not be loaded."),
            _ => t("Nothing is planned in your servers."),
        };
        return body.child(quiet(text.into_owned())).into_any_element();
    }
    let mut rows = v_flex()
        .id("widget-events")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(6.))
        .pb(px(8.))
        .gap(px(2.));
    for v in list {
        let server = events::js(&v, "server").unwrap_or_default().to_owned();
        let id = events::js(&v, "_id").unwrap_or_default().to_owned();
        let name = events::js(&v, "title").unwrap_or_default().to_owned();
        let of = s
            .store
            .servers
            .get(&server)
            .map(|sv| sv.name.clone())
            .unwrap_or_default();
        let (day, month) = events::event_day(&v);
        let st = state.clone();
        let live = events::status(&v) == "Active";
        rows = rows.child(
            row(SharedString::from(format!("widget-event-{id}")), 52.)
                .child(events::date_mark(day, month, false))
                .child(two_lines(
                    name,
                    if of.is_empty() {
                        events::event_when(&v)
                    } else {
                        format!("{} · {of}", events::event_when(&v))
                    },
                ))
                .when(live, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .size(px(8.))
                            .rounded_full()
                            .bg(crate::ui::colors(cx).live),
                    )
                })
                .on_click(move |_, _, cx| events::open_event(&st, &server, Some(&id), cx)),
        );
    }
    body.child(rows).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_wakes_once_a_minute() {
        assert_eq!(to_next_minute(0), 60_020);
        assert_eq!(to_next_minute(59_999), 21);
        assert_eq!(to_next_minute(120_500), 59_520);
    }

    #[test]
    fn the_clock_fits_its_box() {
        for (w, h) in [
            (160., 64.),
            (400., 64.),
            (1064., 160.),
            (260., 500.),
            (1400., 700.),
        ] {
            let (digits, small, beside) = clock_sizes(w, h);
            let high = if beside {
                digits * 1.1
            } else {
                digits * 1.1 + small * 1.35
            };
            assert!(high <= h, "{w}x{h}: {high}");
            // five signs of about 0.6 of their height
            assert!(digits * 3. <= w, "{w}x{h}: {digits}");
        }
    }

    #[test]
    fn only_our_own_file_names() {
        assert!(own_file("p18f-1700000000000.jpg"));
        for bad in ["", "../x.png", "a/b.png", "C:\\x.png", ".hidden", "a b.png"] {
            assert!(!own_file(bad), "{bad}");
        }
    }

    #[test]
    fn another_account_starts_without_events() {
        COMING.with(|c| {
            *c.borrow_mut() = Coming {
                list: vec![serde_json::json!({ "_id": "theirs" })],
                asked: Some(Instant::now()),
                done: true,
                failed: false,
            }
        });
        crate::accounts::forget_ui();
        COMING.with(|c| {
            let c = c.borrow();
            assert!(c.list.is_empty() && c.asked.is_none() && !c.done);
        });
    }

    #[test]
    fn past_events_are_not_coming() {
        let e = |id: &str, start: &str, status: &str| serde_json::json!({ "_id": id, "starts_at": start, "status": status });
        let now = events::parse_ms(Some("2026-12-23T12:00:00Z")).unwrap();
        let list = [
            e("later", "2026-12-30T12:00:00Z", "Scheduled"),
            e("soon", "2026-12-24T12:00:00Z", "Scheduled"),
            e("past", "2026-12-20T12:00:00Z", "Scheduled"),
            e("gone", "2026-12-25T12:00:00Z", "Cancelled"),
            e("live", "2026-12-23T09:00:00Z", "Active"),
        ];
        let ids: Vec<String> = ahead(&list, now)
            .iter()
            .map(|v| events::js(v, "_id").unwrap().to_owned())
            .collect();
        assert_eq!(ids, ["live", "soon", "later"]);
    }
}

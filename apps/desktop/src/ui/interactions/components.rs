//! `MessageComponents.tsx`, `MediaBlocks.tsx` and `restriction.ts`: the
//! buttons, menus and blocks a bot puts under its message.
//!
//! Buttons send a `Component` interaction; a link button opens its site
//! after the link warning; a menu opens its list under it and sends the
//! chosen value(s). Text blocks are markdown (never HTML); pictures load
//! only from `https` addresses or the message's own files.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{store, use_component};
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::panels::{self, icon, z};

/// The widest a bot's card gets
const CARD: f32 = 600.;
/// The widest a piece gets: a full card inside its edges and its 16 px, so a
/// button or a line of a card ends where the card does
const INNER: f32 = CARD - 2. * (16. + 1.);

thread_local! {
    /// Parsed text blocks, by content (parsing is the slow part)
    static DOCS: RefCell<HashMap<String, Rc<zrzur_markdown::Document>>> = RefCell::new(HashMap::new());
    /// The direction of the message being drawn ([`with_dir`]).
    static MESSAGE_RTL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// (Maher 2026-12-18) Draws a message's components from the message's side
/// (`crate::ui::embeds::message_rtl`): an English bot's buttons, cards and
/// words from the left, an Arabic one's from the right, whatever the
/// interface's language.
pub fn with_dir<R>(rtl: bool, f: impl FnOnce() -> R) -> R {
    let before = MESSAGE_RTL.with(|d| d.replace(Some(rtl)));
    let out = f();
    MESSAGE_RTL.with(|d| d.set(before));
    out
}

/// The message's direction while [`with_dir`] runs, else the interface's.
fn rtl() -> bool {
    MESSAGE_RTL.with(|d| d.get()).unwrap_or_else(panels::rtl)
}

/// A row from the start side ([`rtl`]).
fn row() -> gpui::Div {
    gpui_component::h_flex().when(rtl(), |d| d.flex_row_reverse()) // ltr-ok: mirrored by the message (rtl)
}

/// Text from the start side ([`rtl`]).
fn start_text(d: gpui::Div) -> gpui::Div {
    d.when(rtl(), |d| d.text_right())
}

/// A block narrower than the message (at most 400 / 520) on its start side.
fn at_start(d: gpui::Div) -> gpui::Div {
    d.w_full().when(rtl(), |d| d.self_end())
}

fn doc(content: &str) -> Rc<zrzur_markdown::Document> {
    DOCS.with(|d| {
        let mut d = d.borrow_mut();
        if d.len() > 256 {
            d.clear();
        }
        d.entry(content.to_owned())
            .or_insert_with(|| Rc::new(zrzur_markdown::parse(content)))
            .clone()
    })
}

/// Which menu is open, by `messageId:customId`, and what is ticked in it.
#[derive(Default)]
struct Menus {
    open: Option<String>,
    /// in the order they were picked (sent so, as the web's array)
    picked: HashMap<String, Vec<String>>,
    /// what was last sent per field: closing a list without Confirm goes
    /// back to it, so the field never shows unsent picks (`committed`)
    committed: HashMap<String, Vec<String>>,
    /// the menu each field's picks belong to ([`hash_of`] the component): a
    /// bot that changes the menu starts it over from its own defaults
    made_for: HashMap<String, u64>,
    /// the open list's search words and its highlighted row (`active`)
    query: String,
    active: usize,
    /// the open list takes the keyboard (arrows, Enter, typing)
    focus: Option<gpui::FocusHandle>,
    /// the open list's rows, scrolled to the highlighted one
    scroll: gpui::ScrollHandle,
    /// when a click outside closed a list: the same click on its field
    /// must not open it again
    closed_at: Option<(String, std::time::Instant)>,
    /// room under each field down to the window's bottom, from its last
    /// paint: a list that does not fit below opens above, as Discord's
    room: HashMap<String, f32>,
}

/// A choice's row, from the message's side ([`with_dir`]); its words keep
/// their own order ([`crate::ui::dir_text::auto_line`]).
fn text_row(_text: &str) -> (gpui::Div, bool) {
    let r = rtl();
    (
        div()
            .flex()
            .when(r, |d| d.flex_row_reverse())
            .when(!r, |d| d.flex_row()),
        r,
    )
}

/// One choice of a select menu, as Discord draws it: an emoji, a member's
/// picture, a role's colour or a channel's sign at the start.
#[derive(Clone)]
pub(super) struct Opt {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    pub mark: Mark,
}

#[derive(Clone)]
pub(super) enum Mark {
    None,
    /// a unicode emoji or a custom emoji's id
    Emoji(String),
    /// a member's picture
    Picture(Option<String>),
    /// a role's colour (a small dot)
    Colour(Option<gpui::Hsla>),
    /// a text channel
    Channel,
}

impl Opt {
    pub fn plain(value: String, label: String, description: Option<String>) -> Self {
        Opt {
            value,
            label,
            description,
            mark: Mark::None,
        }
    }
}

/// A unicode emoji as text, a custom emoji (its 26-letter id) as its
/// picture, at `size` px.
pub(crate) fn emoji_element(e: &str, size: f32) -> Option<AnyElement> {
    let e = e.trim();
    if e.is_empty() {
        return None;
    }
    if e.len() == 26 && e.chars().all(|c| c.is_ascii_alphanumeric()) {
        let url = crate::ui::markdown::custom_emoji_url(e)?;
        return Some(
            gpui::StyledImage::object_fit(img(SharedString::from(url)), gpui::ObjectFit::Contain)
                .size(px(size))
                .flex_none()
                .into_any_element(),
        );
    }
    // a square of `size`: labels after emoji of other widths line up
    Some(crate::ui::emoji_box::unicode(e, size))
}

pub(super) fn mark_element(mark: &Mark) -> Option<AnyElement> {
    match mark {
        Mark::None => None,
        Mark::Emoji(e) => emoji_element(e, 20.),
        Mark::Picture(url) => Some(
            img(SharedString::from(url.clone().unwrap_or_default()))
                .size(px(20.))
                .flex_none()
                .rounded_full()
                .into_any_element(),
        ),
        Mark::Colour(c) => Some(
            div()
                .size(px(10.))
                .mx(px(5.))
                .flex_none()
                .rounded_full()
                .bg(c.unwrap_or(z::fg_muted()))
                .into_any_element(),
        ),
        Mark::Channel => Some(icon("hash", 18., z::icon_muted()).into_any_element()),
    }
}
impl gpui::Global for Menus {}

/// Another account: no menu keeps what the last one picked.
pub(super) fn forget(cx: &mut App) {
    if cx.has_global::<Menus>() {
        cx.set_global(Menus::default());
    }
}

fn menus(cx: &mut App) -> &mut Menus {
    if !cx.has_global::<Menus>() {
        cx.set_global(Menus::default());
    }
    cx.global_mut::<Menus>()
}

/// Whether this person may use a component (`restrictionAllows`). The
/// server decides for real.
fn allowed(
    s: &AppState,
    restrict: &Option<v0::ComponentRestriction>,
    server: Option<&str>,
) -> bool {
    let Some(r) = restrict else { return true };
    if r.users.is_empty() && r.roles.is_empty() {
        return true;
    }
    let Some(me) = s.store.me().map(|u| u.id.clone()) else {
        return false;
    };
    if r.users.contains(&me) {
        return true;
    }
    let roles = server
        .and_then(|sv| s.store.member(sv, &me))
        .map(|m| m.roles.clone())
        .unwrap_or_default();
    roles.iter().any(|x| r.roles.contains(x))
}

/// `MessageComponents` for a stored message: `None` without components.
/// Put it under the message's text:
/// `.children(crate::ui::interactions::message_components(&self.state, &message, cx))`.
pub fn message_components(
    state: &Entity<AppState>,
    message: &v0::Message,
    rtl: bool,
    cx: &App,
) -> Option<AnyElement> {
    let list = message.components.as_ref().filter(|c| !c.is_empty())?;
    let server = match state.read(cx).store.channels.get(&message.channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    Some(
        v_flex()
            .gap(px(8.))
            .mt(px(4.))
            .children(with_dir(rtl, || {
                blocks(
                    state,
                    &message.channel,
                    &message.id,
                    list,
                    server.as_deref(),
                    cx,
                )
            }))
            .into_any_element(),
    )
}

/// Every block of a message, in order.
pub fn blocks(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    list: &[v0::ComponentBlock],
    server: Option<&str>,
    cx: &App,
) -> Vec<AnyElement> {
    list.iter()
        .map(|b| block(state, channel, message, b, server, cx))
        .collect()
}

fn block(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    b: &v0::ComponentBlock,
    server: Option<&str>,
    cx: &App,
) -> AnyElement {
    match b {
        // (C10) a row with square (emoji only) buttons is a game board: the
        // same left-to-right layout in every language, kept at the start
        v0::ComponentBlock::ActionRow { components } if components.iter().any(is_square) => row()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_row() // ltr-ok: a game board reads the same in every language
                    .min_w_0()
                    // all emoji: one line that gives way, never a button alone
                    // on a line of its own (beside a call)
                    .when(!components.iter().all(is_square), |d| d.flex_wrap())
                    .gap(px(8.))
                    .children(
                        components
                            .iter()
                            .map(|c| component(state, channel, message, c, server, cx)),
                    ),
            )
            .into_any_element(),
        v0::ComponentBlock::ActionRow { components } => row()
            .flex_wrap()
            .gap(px(8.))
            .children(
                components
                    .iter()
                    .map(|c| component(state, channel, message, c, server, cx)),
            )
            .into_any_element(),
        v0::ComponentBlock::Text { content } => text(state, content, server, cx),
        v0::ComponentBlock::Section {
            text: lines,
            button,
            thumbnail,
        } => at_start(row())
            .items_start()
            .gap(px(12.))
            .max_w(px(INNER))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .children(lines.iter().map(|l| text(state, l, server, cx))),
            )
            .children(
                button
                    .as_ref()
                    .map(|c| component(state, channel, message, c, server, cx)),
            )
            .children(thumbnail.as_ref().map(|m| {
                // `ThumbBox`: an 84 px square at the section's end
                div()
                    .flex_none()
                    .size(px(84.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .child(media(state, channel, message, m, cx))
            }))
            .into_any_element(),
        v0::ComponentBlock::Gallery { items } => gallery(state, channel, message, items, cx),
        // (C6) the file is drawn with the message's own files (its card,
        // download, preview and spoiler), once: never a second card here
        v0::ComponentBlock::File { .. } => div().into_any_element(),
        v0::ComponentBlock::Separator { divider, spacing } => {
            let gap = if matches!(spacing, v0::SeparatorSpacing::Large) {
                16.
            } else {
                8.
            };
            // (rtl) from the start edge, like the blocks around it
            at_start(div())
                .w_full()
                .max_w(px(INNER))
                .py(px(gap / 2.))
                .when(*divider, |d| d.child(div().h(px(1.)).bg(z::border_soft())))
                .into_any_element()
        }
        v0::ComponentBlock::Container {
            components,
            accent,
            spoiler,
        } => {
            let colour = accent
                .as_deref()
                .and_then(crate::ui::chat::css_colour)
                .unwrap_or(z::border_strong());
            let rtl = rtl();
            // the web's `Card`: the box with its border, the accent a 4 px
            // strip just inside it, cut by the box's rounded corners
            at_start(v_flex())
                .relative()
                .gap(px(8.))
                .max_w(px(CARD))
                .p(px(16.))
                .rounded(px(8.))
                .bg(z::box_bg())
                .border_1()
                .border_color(z::box_border())
                .child(crate::ui::kit::shape::start_stripe_dir(
                    4., colour, 7., 0., rtl,
                ))
                .child(veil(
                    *spoiler,
                    || format!("{message}:card:{}", hash_of(b)),
                    v_flex().w_full().gap(px(8.)).children(
                        components
                            .iter()
                            .map(|c| block(state, channel, message, c, server, cx)),
                    ),
                ))
                .into_any_element()
        }
        v0::ComponentBlock::Field {
            label,
            description,
            component: c,
        } => v_flex()
            .gap(px(4.))
            .child(
                start_text(div())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(z::fg_secondary())
                    .child(label.clone()),
            )
            .children(description.as_ref().map(|d| {
                start_text(div())
                    .text_size(px(12.))
                    .text_color(z::fg_muted())
                    .child(d.clone())
            }))
            .child(component(state, channel, message, c, server, cx))
            .into_any_element(),
    }
}

fn text(state: &Entity<AppState>, content: &str, server: Option<&str>, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let p = colors(cx);
    let d = doc(content);
    let ctx = crate::ui::markdown::Ctx {
        store: &s.store,
        server,
        p: &p,
        key: content,
    };
    // a bot's words start on the message's side, each line in its own order
    let el = crate::ui::markdown::with_start_side(rtl(), || crate::ui::markdown::render(&ctx, &d));
    at_start(div())
        .max_w(px(INNER))
        .child(el)
        .into_any_element()
}

fn file_of(state: &Entity<AppState>, message: &str, id: &str, cx: &App) -> Option<v0::File> {
    let s = state.read(cx);
    s.store
        .messages
        .values()
        .find_map(|l| l.by_id.get(message))
        .and_then(|m| m.attachments.as_ref())
        .and_then(|a| a.iter().find(|f| f.id == id).cloned())
}

thread_local! {
    /// The open chat's picture viewer (set by the chat as it draws)
    static VIEWER: RefCell<Option<crate::ui::embeds::OnView>> = const { RefCell::new(None) };
    /// Spoiler pictures the reader asked to see (`Veil`), by message and source
    static SHOWN: RefCell<std::collections::HashSet<String>> = RefCell::new(Default::default());
}

/// The chat hands its viewer over, so a bot's pictures open in it.
pub fn set_viewer(v: crate::ui::embeds::OnView) {
    VIEWER.with(|x| *x.borrow_mut() = Some(v));
}

pub(super) fn viewer() -> Option<crate::ui::embeds::OnView> {
    VIEWER.with(|x| x.borrow().clone())
}

/// The same words for the same block or menu, as the bot sent it.
fn hash_of(x: &impl serde::Serialize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(x).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// `Veil`: a hidden card's content under a cover until a click shows it;
/// nothing in it can be read or pressed before.
fn veil(hidden: bool, key: impl FnOnce() -> String, content: gpui::Div) -> AnyElement {
    if !hidden {
        return content.into_any_element();
    }
    let key = key();
    if SHOWN.with(|x| x.borrow().contains(&key)) {
        return content.into_any_element();
    }
    div()
        .relative()
        .w_full()
        .min_h(px(48.))
        .child(content.opacity(0.))
        .child(
            div()
                .id(SharedString::from(format!("veil-{key}")))
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .px(px(14.))
                        .min_h(px(32.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(gpui::black().opacity(0.72))
                        .hover(|s| s.bg(gpui::black().opacity(0.85)))
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child(t("Spoiler").into_owned()),
                )
                .on_click(move |_, _, cx| {
                    SHOWN.with(|x| x.borrow_mut().insert(key.clone()));
                    cx.refresh_windows();
                }),
        )
        .into_any_element()
}

/// Files a bot hid (`File` blocks with `spoiler`): the message's file list
/// covers them as it does `SPOILER_…` ones.
pub fn hidden_files(blocks: &[v0::ComponentBlock]) -> std::collections::HashSet<String> {
    blocks
        .iter()
        .flat_map(|b| match b {
            v0::ComponentBlock::File {
                attachment,
                spoiler,
                ..
            } if *spoiler => vec![attachment.clone()],
            v0::ComponentBlock::Container { components, .. } => {
                hidden_files(components).into_iter().collect()
            }
            _ => vec![],
        })
        .collect()
}

/// `placedAttachments`: files a bot's blocks already show as pictures (a
/// gallery's or a section's); the message's file list leaves them out.
pub fn placed_pictures(blocks: &[v0::ComponentBlock]) -> std::collections::HashSet<String> {
    let mut ids = std::collections::HashSet::new();
    fn visit(blocks: &[v0::ComponentBlock], ids: &mut std::collections::HashSet<String>) {
        for b in blocks {
            match b {
                v0::ComponentBlock::Gallery { items } => {
                    ids.extend(items.iter().filter_map(|i| i.attachment.clone()))
                }
                v0::ComponentBlock::Section {
                    thumbnail: Some(t), ..
                } => ids.extend(t.attachment.clone()),
                v0::ComponentBlock::Container { components, .. } => visit(components, ids),
                _ => {}
            }
        }
    }
    visit(blocks, &mut ids);
    ids
}

/// `Gallery`: one to ten pictures. One fills the width, two sit side by
/// side, three put the first one large, four make a square, more fill rows
/// of three.
fn gallery(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    items: &[v0::MediaItem],
    cx: &App,
) -> AnyElement {
    const W: f32 = INNER;
    let cell = |m: &v0::MediaItem, h: f32| {
        div()
            .flex_1()
            .min_w_0()
            .h(px(h))
            .child(media(state, channel, message, m, cx))
    };
    let grid = v_flex()
        .w_full()
        .max_w(px(W))
        .gap(px(4.))
        .rounded(px(8.))
        .overflow_hidden();
    let body = match items {
        [] => return div().into_any_element(),
        [one] => {
            // its own shape, at most 360 tall
            let h = one
                .attachment
                .as_ref()
                .and_then(|a| file_of(state, message, a, cx))
                .and_then(|f| match f.metadata {
                    v0::Metadata::Image { width, height, .. } if width > 0 => {
                        Some((W * height as f32 / width as f32).min(360.))
                    }
                    _ => None,
                })
                .unwrap_or(280.);
            grid.child(cell(one, h))
        }
        [a, b] => grid.child(row().gap(px(4.)).child(cell(a, 200.)).child(cell(b, 200.))),
        [a, b, c] => grid.child(
            row()
                .gap(px(4.))
                // `2fr 1fr`: the first one twice as wide, both rows tall
                .child(
                    div()
                        .flex_basis(px(0.))
                        .min_w_0()
                        .h(px(264.))
                        .child(media(state, channel, message, a, cx))
                        .map(|mut d| {
                            d.style().flex_grow = Some(2.);
                            d
                        }),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(cell(b, 130.))
                        .child(cell(c, 130.)),
                ),
        ),
        [a, b, c, d] => grid
            .child(row().gap(px(4.)).child(cell(a, 150.)).child(cell(b, 150.)))
            .child(row().gap(px(4.)).child(cell(c, 150.)).child(cell(d, 150.))),
        many => grid.children(many.chunks(3).map(|three| {
            row()
                .gap(px(4.))
                .children(three.iter().map(|m| cell(m, 140.)))
                // a short last row keeps the columns
                .children((three.len()..3).map(|_| div().flex_1()))
        })),
    };
    at_start(div()).w_full().child(body).into_any_element()
}

/// A picture of a gallery or section (`MediaImage` in its `Veil`): a file of
/// the same message (opens in the viewer), or an outside picture through
/// the media proxy only. Fills the box it is put in.
fn media(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    m: &v0::MediaItem,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let file = m
        .attachment
        .as_ref()
        .and_then(|a| file_of(state, message, a, cx));
    let url = match (&m.url, &file) {
        (_, Some(f)) => crate::ui::avatar::file_url(s, f),
        // (privacy lane) a bot's outside picture only through the media proxy
        (Some(u), None)
            if u.to_ascii_lowercase().starts_with("https://")
                || u.to_ascii_lowercase().starts_with("http://") =>
        {
            crate::ui::avatar::proxy_file(s, u).filter(|p| p != u)
        }
        _ => None,
    };
    let key = format!(
        "{message}:{}",
        m.attachment.clone().or(m.url.clone()).unwrap_or_default()
    );
    let veiled = m.spoiler && !SHOWN.with(|x| x.borrow().contains(&key));
    let frame = div()
        .id(SharedString::from(format!("media-{key}")))
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(z::bg_input());
    let Some(u) = url else {
        return frame
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(80.))
            .p(px(8.))
            .text_size(px(12.))
            .text_color(z::fg_muted())
            .child(t("Image not available").into_owned())
            .into_any_element();
    };
    let view = file
        .as_ref()
        .and_then(|f| crate::ui::image_viewer::Viewer::file(s, f, Some(channel)));
    frame
        .when(!veiled, |d| {
            d.child(gpui::StyledImage::object_fit(
                img(SharedString::from(u)).size_full(),
                gpui::ObjectFit::Cover,
            ))
        })
        .when(!veiled && view.is_some(), move |d| {
            d.cursor_pointer().on_click(move |_, window, cx| {
                if let (Some(v), Some(open)) = (view.clone(), viewer()) {
                    open(v, window, cx);
                }
            })
        })
        // `VeilButton`: "Spoiler" over the hidden picture; a click shows it
        .when(veiled, move |d| {
            d.flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .px(px(14.))
                        .min_h(px(32.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(gpui::black().opacity(0.72))
                        .hover(|s| s.bg(gpui::black().opacity(0.85)))
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child(t("Spoiler").into_owned()),
                )
                .on_click(move |_, _, cx| {
                    SHOWN.with(|x| x.borrow_mut().insert(key.clone()));
                    cx.refresh_windows();
                })
        })
        .into_any_element()
}

/// The grey of Secondary and Link buttons: the text colour 12% into the
/// raised surface (`color-mix` in MessageComponents.tsx)
fn secondary_bg() -> gpui::Hsla {
    let (a, b) = (z::fg_primary(), z::bg_raised());
    let (a, b, w) = (gpui::Rgba::from(a), gpui::Rgba::from(b), 0.12);
    gpui::Hsla::from(gpui::Rgba {
        r: a.r * w + b.r * (1. - w),
        g: a.g * w + b.g * (1. - w),
        b: a.b * w + b.b * (1. - w),
        a: 1.,
    })
}

/// `data-square`: a button with no words (spaces and zero-width marks aside)
fn is_square(c: &v0::Component) -> bool {
    matches!(c, v0::Component::Button { label, .. }
        if label.as_deref().is_none_or(|l| l.chars().all(|ch| ch.is_whitespace() || ch == '\u{200b}')))
}

fn component(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    c: &v0::Component,
    server: Option<&str>,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let st = store(cx);
    match c {
        v0::Component::Button {
            style,
            label,
            emoji,
            custom_id,
            url,
            disabled,
            restrict,
        } => {
            let key = custom_id.as_ref().map(|id| format!("{message}:{id}"));
            let busy = key
                .as_ref()
                .is_some_and(|k| st.is_some_and(|x| x.busy.contains(k)));
            let error = key
                .as_ref()
                .and_then(|k| st.and_then(|x| x.component_errors.get(k).cloned()));
            let ok = allowed(s, restrict, server);
            let off = *disabled || !ok || busy;
            let (bg, fg) = match style {
                v0::ButtonStyle::Primary => (z::accent(), gpui::white()),
                v0::ButtonStyle::Success => (z::success(), z::hex(0x0A0B12)),
                v0::ButtonStyle::Danger => (z::danger_strong(), gpui::white()),
                // `secondary`: the text colour 12% into the raised surface,
                // so it follows the theme, light or dark
                _ => (secondary_bg(), z::fg_primary()),
            };
            let link = matches!(style, v0::ButtonStyle::Link)
                .then(|| url.clone())
                .flatten();
            let square = is_square(c);
            let id = SharedString::from(format!(
                "component-{message}-{}",
                custom_id.clone().or(url.clone()).unwrap_or_default()
            ));
            let (st2, ch, msg, cid) = (
                state.clone(),
                channel.to_owned(),
                message.to_owned(),
                custom_id.clone(),
            );
            // `isNative`: the server's own panel (written by the system
            // author); its `za:apply[:<form>]` opens the form, no bot asked
            let native_server = server
                .filter(|_| {
                    s.store
                        .messages
                        .get(channel)
                        .and_then(|l| l.by_id.get(message))
                        .is_some_and(|m| m.author == super::tickets::SYSTEM_AUTHOR)
                })
                .map(str::to_owned);
            let button = row()
                .id(id)
                .h(px(32.))
                // emoji only: five always fit beside each other, smaller in a
                // narrow chat
                .when(square, |d| {
                    d.w(px(60.))
                        .min_w(px(32.))
                        .flex_shrink(1.)
                        .justify_center()
                        .text_size(px(20.))
                })
                .when(!square, |d| d.min_w(px(60.)).px(px(11.)).text_size(px(14.)))
                .py(px(3.))
                .gap(px(6.))
                .items_center()
                .justify_center()
                .relative()
                .rounded(px(8.))
                .border_1()
                .border_color(z::fg_primary().opacity(0.08))
                .bg(bg)
                .text_color(fg)
                .font_weight(FontWeight::MEDIUM)
                .when(off, |d| d.opacity(0.5).cursor_not_allowed())
                .when(!off, |d| d.cursor_pointer().hover(|s| s.opacity(0.92)))
                // `notForYou`: why it does nothing for this person
                .when(!ok, |d| {
                    d.tooltip(crate::ui::kit::tooltip::tooltip(
                        t("Only some people can use this.").into_owned(),
                    ))
                })
                .child(
                    // waiting for the bot: the spinner over the label, the
                    // width kept (`aria-busy`)
                    row()
                        .gap(px(6.))
                        .items_center()
                        .when(busy, |d| d.opacity(0.))
                        // a custom emoji shows its picture, as Discord
                        .children(
                            emoji
                                .as_deref()
                                .and_then(|e| emoji_element(e, if square { 22. } else { 18. })),
                        )
                        .children(label.clone())
                        .when(link.is_some(), |d| {
                            d.child(icon("arrow-square-out", 16., fg)) // (lane icons) LinkButton: 16
                        }),
                )
                .when(busy, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(crate::ui::modals::frame::spinner(
                                fg,
                                SharedString::from(format!(
                                    "busy-{message}-{}",
                                    custom_id.clone().unwrap_or_default()
                                )),
                            )),
                    )
                })
                .when(!off, move |d| {
                    d.on_click(move |_, window, cx| match &link {
                        Some(u) => super::open_link(u, window, cx),
                        None => {
                            if let Some(cid) = &cid {
                                match native_server.as_deref() {
                                    Some(srv)
                                        if cid == "za:apply" || cid.starts_with("za:apply:") =>
                                    {
                                        let form =
                                            cid.strip_prefix("za:apply:").filter(|f| !f.is_empty());
                                        crate::ui::pages::applications::apply::apply(
                                            &st2,
                                            srv,
                                            form,
                                            Some(&ch),
                                            window,
                                            cx,
                                        );
                                    }
                                    // (B5) ticket actions run in the app (`ticketActions.ts`)
                                    _ if super::tickets::run(&st2, &ch, cid, None, window, cx) => {}
                                    _ => use_component(&st2, &ch, &msg, cid, None, cx),
                                }
                            }
                        }
                    })
                });
            match error {
                Some(e) => v_flex()
                    .gap(px(4.))
                    .child(button)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(z::danger())
                            .child(super::error_text(Some(&e))),
                    )
                    .into_any_element(),
                None => button.into_any_element(),
            }
        }
        v0::Component::StringSelect {
            custom_id,
            options,
            placeholder,
            min_values,
            max_values,
            disabled,
            restrict,
        } => {
            // `initial`: the options the bot marked default
            let initial: Vec<String> = options
                .iter()
                .filter(|o| o.default)
                .map(|o| o.value.clone())
                .collect();
            let opts: Vec<Opt> = options
                .iter()
                .map(|o| Opt {
                    value: o.value.clone(),
                    label: o.label.clone(),
                    description: o.description.clone(),
                    mark: o.emoji.clone().map(Mark::Emoji).unwrap_or(Mark::None),
                })
                .collect();
            select(
                state,
                channel,
                message,
                custom_id,
                opts,
                placeholder.clone(),
                (min_values.unwrap_or(1), max_values.unwrap_or(1)),
                initial,
                *disabled || !allowed(s, restrict, server),
                hash_of(c),
                cx,
            )
        }
        v0::Component::UserSelect {
            custom_id,
            placeholder,
            min_values,
            max_values,
            default_values,
            disabled,
            restrict,
        }
        | v0::Component::MentionableSelect {
            custom_id,
            placeholder,
            min_values,
            max_values,
            default_values,
            disabled,
            restrict,
        }
        | v0::Component::RoleSelect {
            custom_id,
            placeholder,
            min_values,
            max_values,
            default_values,
            disabled,
            restrict,
        }
        | v0::Component::ChannelSelect {
            custom_id,
            placeholder,
            min_values,
            max_values,
            default_values,
            disabled,
            restrict,
            ..
        } => select(
            state,
            channel,
            message,
            custom_id,
            entity_options(s, server, c),
            placeholder.clone(),
            (min_values.unwrap_or(1), max_values.unwrap_or(1)),
            default_values.clone(),
            *disabled || !allowed(s, restrict, server),
            hash_of(c),
            cx,
        ),
        // form fields only appear in a bot's form (modal.rs)
        _ => div().into_any_element(),
    }
}

/// The choices of a user, role or channel select (`UserSelect` …), with
/// the member's picture, the role's colour or the channel's sign; also a
/// bot's form (modal.rs).
pub(super) fn entity_options(s: &AppState, server: Option<&str>, c: &v0::Component) -> Vec<Opt> {
    match c {
        v0::Component::MentionableSelect { custom_id, .. } => {
            // members and roles (`MessageComponents.tsx`: both lists)
            let users = v0::Component::UserSelect {
                custom_id: custom_id.clone(),
                placeholder: None,
                min_values: None,
                max_values: None,
                disabled: false,
                restrict: None,
                default_values: vec![],
            };
            let roles = v0::Component::RoleSelect {
                custom_id: custom_id.clone(),
                placeholder: None,
                min_values: None,
                max_values: None,
                disabled: false,
                restrict: None,
                default_values: vec![],
            };
            let mut all = entity_options(s, server, &users);
            all.extend(entity_options(s, server, &roles));
            all
        }
        v0::Component::UserSelect { .. } => server
            .map(|sv| {
                let mut v: Vec<Opt> =
                    s.store
                        .members
                        .keys()
                        .filter(|(x, _)| x == sv)
                        .map(|(_, u)| Opt {
                            value: u.clone(),
                            label: crate::ui::people::name_in(&s.store, u, Some(sv)),
                            // the username under the name, when it says something else
                            description: s.store.users.get(u).map(|x| x.username.clone()).filter(
                                |n| {
                                    !n.eq_ignore_ascii_case(&crate::ui::people::name_in(
                                        &s.store,
                                        u,
                                        Some(sv),
                                    ))
                                },
                            ),
                            mark: Mark::Picture(crate::ui::avatar::user_avatar(s, u, Some(sv))),
                        })
                        .collect();
                v.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
                v
            })
            .unwrap_or_default(),
        v0::Component::RoleSelect { .. } => {
            let mut roles: Vec<(i64, Opt)> = server
                .and_then(|sv| s.store.servers.get(sv))
                .map(|srv| {
                    srv.roles
                        .iter()
                        .map(|(id, r)| {
                            let colour = r.colour.as_deref().and_then(crate::ui::chat::css_colour);
                            (
                                r.rank,
                                Opt {
                                    value: id.clone(),
                                    label: r.name.clone(),
                                    description: None,
                                    mark: Mark::Colour(colour),
                                },
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            roles.sort_by_key(|(rank, _)| *rank);
            roles.into_iter().map(|(_, o)| o).collect()
        }
        // `channelOptions`: text channels the person can see, of the kinds
        // (`channel_types`) the bot asked for
        v0::Component::ChannelSelect { channel_types, .. } => server
            .and_then(|sv| s.store.servers.get(sv))
            .map(|srv| {
                let kinds = channel_types.as_deref().unwrap_or_default();
                srv.channels
                    .iter()
                    .filter(|c| {
                        zrzur_core::permissions::can(
                            &s.store,
                            c,
                            zrzur_core::permissions::Permission::ViewChannel,
                        )
                    })
                    .filter_map(|c| match s.store.channels.get(c) {
                        Some(v0::Channel::TextChannel { name, voice, .. }) => {
                            let kind = if voice.is_some() {
                                v0::CommandChannelType::Voice
                            } else {
                                v0::CommandChannelType::Text
                            };
                            (kinds.is_empty() || kinds.contains(&kind)).then(|| Opt {
                                value: c.clone(),
                                label: name.clone(),
                                description: None,
                                mark: Mark::Channel,
                            })
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => vec![],
    }
}

/// One open select menu's actions, shared by clicks and keys.
#[derive(Clone)]
struct Pick {
    state: Entity<AppState>,
    channel: String,
    message: String,
    custom_id: String,
    key: String,
    multi: bool,
    min: u8,
    max: u8,
    /// what the field shows now
    now: Vec<String>,
}

impl Pick {
    /// `toggle`: one choice sends at once; several are ticked up to `max`
    fn toggle(&self, v: &str, window: &mut gpui::Window, cx: &mut App) {
        let m = menus(cx);
        if self.multi {
            let list = m
                .picked
                .entry(self.key.clone())
                .or_insert_with(|| self.now.clone());
            if let Some(at) = list.iter().position(|x| x == v) {
                list.remove(at);
            } else if list.len() < self.max as usize {
                list.push(v.to_owned());
            }
        } else {
            m.picked.insert(self.key.clone(), vec![v.to_owned()]);
            m.committed.insert(self.key.clone(), vec![v.to_owned()]);
            m.open = None;
            self.send(vec![v.to_owned()], window, cx);
        }
        cx.refresh_windows();
    }

    /// Confirm (several choices): sends when at least `min` are ticked
    fn confirm(&self, window: &mut gpui::Window, cx: &mut App) {
        let m = menus(cx);
        let values: Vec<String> = m
            .picked
            .get(&self.key)
            .cloned()
            .unwrap_or_else(|| self.now.clone());
        if values.len() < self.min as usize || values.len() > self.max as usize {
            return;
        }
        m.open = None;
        m.committed.insert(self.key.clone(), values.clone());
        self.send(values, window, cx);
        cx.refresh_windows();
    }

    fn send(&self, values: Vec<String>, window: &mut gpui::Window, cx: &mut App) {
        if !super::tickets::run(
            &self.state,
            &self.channel,
            &self.custom_id,
            Some(&values),
            window,
            cx,
        ) {
            use_component(
                &self.state,
                &self.channel,
                &self.message,
                &self.custom_id,
                Some(values),
                cx,
            );
        }
    }
}

/// The app's select field with its list under it. One choice sends at
/// once; with `max` above one the choices are ticked and sent with Done.
#[allow(clippy::too_many_arguments)]
fn select(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    custom_id: &str,
    options: Vec<Opt>,
    placeholder: Option<String>,
    (min, max): (u8, u8),
    initial: Vec<String>,
    disabled: bool,
    made: u64,
    cx: &App,
) -> AnyElement {
    const WIDTH: f32 = 400.;
    let key = format!("{message}:{custom_id}");
    let m = cx.try_global::<Menus>();
    let open = m.is_some_and(|m| m.open.as_deref() == Some(key.as_str()));
    // what is picked now, else what was sent, else the bot's defaults
    // (picks for a menu the bot has since changed do not count)
    let kept = m.filter(|m| m.made_for.get(&key).is_none_or(|h| *h == made));
    let committed: Vec<String> = kept
        .and_then(|m| m.committed.get(&key).cloned())
        .unwrap_or_else(|| initial.clone());
    let picked: Vec<String> = kept
        .and_then(|m| m.picked.get(&key).cloned())
        .unwrap_or_else(|| committed.clone());
    let full = max > 1 && picked.len() >= max as usize;
    let busy = store(cx).is_some_and(|x| x.busy.contains(&key));
    let error = store(cx).and_then(|x| x.component_errors.get(&key).cloned());
    let off = disabled || busy;
    let multi = max > 1;

    // the field: what is chosen (with its mark), or the placeholder
    let chosen: Vec<&Opt> = picked
        .iter()
        .filter_map(|v| options.iter().find(|o| o.value == *v))
        .collect();
    let shown: AnyElement = match chosen.as_slice() {
        [] => div()
            .min_w_0()
            .truncate()
            .text_color(z::fg_muted())
            .child(placeholder.unwrap_or_else(|| t("Make a selection").into_owned()))
            .into_any_element(),
        [one] => row()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .children(mark_element(&one.mark))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(z::fg_primary())
                    .child(one.label.clone()),
            )
            .into_any_element(),
        many => div()
            .min_w_0()
            .truncate()
            .text_color(z::fg_primary())
            .child(
                many.iter()
                    .map(|o| o.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .into_any_element(),
    };
    let k1 = key.clone();
    let trigger = row()
        .id(SharedString::from(format!("select-{key}")))
        .w_full()
        .min_h(px(40.))
        .px(px(12.))
        .py(px(8.))
        .gap(px(8.))
        .items_center()
        .justify_between()
        .rounded(px(8.))
        .border_1()
        .border_color(if open { z::accent() } else { z::border_soft() })
        .bg(z::bg_input())
        .text_size(px(14.))
        .when(off, |d| d.opacity(0.5).cursor_not_allowed())
        .when(!off && !open, |d| {
            d.hover(|s| s.border_color(z::border_strong()))
        })
        .when(!off, |d| {
            d.cursor_pointer().on_click(move |_, window, cx| {
                let m = menus(cx);
                // the click that closed it from outside is not a new one
                let just_closed = m.closed_at.take().is_some_and(|(k, at)| {
                    k == k1 && at.elapsed() < std::time::Duration::from_millis(300)
                });
                m.open = if just_closed || m.open.as_deref() == Some(k1.as_str()) {
                    None
                } else {
                    Some(k1.clone())
                };
                if m.open.is_some() {
                    m.query.clear();
                    m.active = 0;
                    m.scroll = gpui::ScrollHandle::new();
                    let h = match menus(cx).focus.clone() {
                        Some(h) => h,
                        None => {
                            let h = cx.focus_handle();
                            menus(cx).focus = Some(h.clone());
                            h
                        }
                    };
                    window.focus(&h, cx);
                }
                cx.refresh_windows();
            })
        })
        .child(shown)
        .child({
            let kr = key.clone();
            gpui::canvas(
                move |bounds, window, cx| {
                    let room = window.viewport_size().height - bounds.bottom();
                    let m = menus(cx);
                    if m.made_for
                        .insert(kr.clone(), made)
                        .is_some_and(|before| before != made)
                    {
                        m.picked.remove(&kr);
                        m.committed.remove(&kr);
                    }
                    m.room.insert(kr, f32::from(room));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        })
        .child(
            div()
                .flex_none()
                .when(open, |d| d.child(icon("caret-up", 16., z::fg_primary())))
                .when(!open, |d| d.child(icon("caret-down", 16., z::icon_muted()))),
        );

    // Discord's list: floats over the messages under the field, a shadow,
    // a row per choice; the chosen ones in the accent, never a check mark
    let list = open.then(|| {
        let k_out = key.clone();
        let mm = cx.try_global::<Menus>();
        // `filtered`: the search words in the label or the description
        let query = mm.map(|m| m.query.clone()).unwrap_or_default();
        let q = query.trim().to_lowercase();
        let searchable = options.len() > 6;
        let shown_opts: Vec<&Opt> = options
            .iter()
            .filter(|o| {
                q.is_empty()
                    || o.label.to_lowercase().contains(&q)
                    || o.description
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(&q))
            })
            .collect();
        let active = mm
            .map(|m| m.active)
            .unwrap_or(0)
            .min(shown_opts.len().saturating_sub(1));
        let scroll = mm.map(|m| m.scroll.clone()).unwrap_or_default();
        let focus = mm.and_then(|m| m.focus.clone());
        let pick = Pick {
            state: state.clone(),
            channel: channel.to_owned(),
            message: message.to_owned(),
            custom_id: custom_id.to_owned(),
            key: key.clone(),
            multi,
            min,
            max,
            now: picked.clone(),
        };
        let rows = shown_opts.iter().enumerate().map(|(ix, o)| {
            let on = picked.contains(&o.value);
            // at the limit, the others wait until one is removed
            let waits = full && !on;
            let lit = ix == active;
            let (pk, v) = (pick.clone(), o.value.clone());
            let (line, r) = text_row(&o.label);
            line.id(SharedString::from(format!("option-{key}-{}", o.value)))
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(if on {
                    z::accent()
                } else {
                    gpui::transparent_black()
                })
                .when(on, |d| d.bg(z::accent_muted()))
                // the row the keys are on (`data-active`), also under the mouse
                .when(!on && lit && !waits, |d| d.bg(z::float_hover()))
                .when(waits, |d| d.opacity(0.5).cursor_not_allowed())
                .when(!waits, |d| d.cursor_pointer())
                .on_hover(move |inside, _, cx| {
                    if *inside && menus(cx).active != ix {
                        menus(cx).active = ix;
                        cx.refresh_windows();
                    }
                })
                .on_click(move |_, window, cx| pk.toggle(&v, window, cx))
                .children(mark_element(&o.mark))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .when(r, |d| d.text_right())
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(z::fg_primary())
                                .child(crate::ui::dir_text::name_one(&o.label)),
                        )
                        .children(o.description.clone().map(|d| {
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(z::fg_muted())
                                .child(crate::ui::dir_text::name_one(&d))
                        })),
                )
        });
        let empty = shown_opts.is_empty().then(|| {
            div()
                .px(px(10.))
                .py(px(8.))
                .text_size(px(14.))
                .text_color(z::fg_muted())
                .child(t("Nothing found").into_owned())
        });
        // `SearchInput` over a list of more than six: what is typed goes here
        let search = searchable.then(|| {
            row()
                .mb(px(4.))
                .gap(px(8.))
                .items_center()
                .h(px(32.))
                .px(px(10.))
                .rounded(px(6.))
                .border_1()
                .border_color(z::accent())
                .bg(z::bg_input())
                .text_size(px(14.))
                .child(icon("magnifying-glass", 16., z::icon_muted()))
                .child(if query.is_empty() {
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(z::fg_muted())
                        .child(t("Search").into_owned())
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(z::fg_primary())
                        .child(crate::ui::dir_text::auto_line(&query))
                })
        });
        let done = multi.then(|| {
            let pk = pick.clone();
            let few = picked.len() < min as usize;
            // `PanelFooter`: how many of how many, and Confirm
            row()
                .justify_between()
                .items_center()
                .pt(px(4.))
                .px(px(6.))
                .child(div().text_size(px(12.)).text_color(z::fg_muted()).child(
                    crate::ui::dir_text::says_line(super::tf(
                        "{0} of {1} selected",
                        &[
                            super::arg(picked.len().to_string()),
                            super::arg(max.to_string()),
                        ],
                    )),
                ))
                .child(panels::button(
                    SharedString::from(format!("select-done-{key}")),
                    panels::Variant::Filled,
                    panels::Size::Xs,
                    few,
                    t("Confirm").into_owned(),
                    move |_, window, cx| pk.confirm(window, cx),
                ))
        });
        // the keys (`onKeyDown`): arrows, Home/End, Page up/down, Space ticks
        // (multi), Enter picks (Ctrl+Enter confirms), Escape closes; typing
        // searches a long list
        let values: Vec<(String, bool)> = shown_opts
            .iter()
            .map(|o| (o.value.clone(), full && !picked.contains(&o.value)))
            .collect();
        let (pk, sc, kk) = (pick.clone(), scroll.clone(), key.clone());
        let on_key = move |ev: &gpui::KeyDownEvent, window: &mut gpui::Window, cx: &mut App| {
            let ks = &ev.keystroke;
            let n = values.len();
            let m = menus(cx);
            let at = m.active.min(n.saturating_sub(1));
            let to = |i: isize, m: &mut Menus| {
                m.active = i.clamp(0, n.saturating_sub(1) as isize) as usize;
                sc.scroll_to_item(m.active);
            };
            match ks.key.as_str() {
                "down" => to(at as isize + 1, m),
                "up" => to(at as isize - 1, m),
                "pagedown" => to(at as isize + 6, m),
                "pageup" => to(at as isize - 6, m),
                "home" if !searchable => to(0, m),
                "end" if !searchable => to(n as isize - 1, m),
                "escape" => {
                    m.open = None;
                    m.picked.remove(&kk);
                    cx.stop_propagation();
                }
                "enter" if multi && ks.modifiers.control => pk.confirm(window, cx),
                "enter" => {
                    if let Some((v, waits)) = values.get(at).filter(|(_, w)| !w) {
                        let _ = waits;
                        pk.toggle(v, window, cx);
                    }
                }
                "space" if multi && !searchable => {
                    if let Some((v, _)) = values.get(at).filter(|(_, w)| !w) {
                        pk.toggle(v, window, cx);
                    }
                }
                "backspace" if searchable => {
                    m.query.pop();
                    m.active = 0;
                }
                _ => {
                    let typed = ks.key_char.as_deref().filter(|_| {
                        !ks.modifiers.control && !ks.modifiers.alt && !ks.modifiers.platform
                    });
                    match typed {
                        Some(c) if searchable && !c.chars().any(char::is_control) => {
                            m.query.push_str(c);
                            m.active = 0;
                            sc.scroll_to_item(0);
                        }
                        _ => return,
                    }
                }
            }
            cx.stop_propagation();
            cx.refresh_windows();
        };
        // about how tall the list is: a row is 38 px, 54 with a description
        let tall = (shown_opts
            .iter()
            .map(|o| if o.description.is_some() { 56. } else { 40. })
            .sum::<f32>()
            + if multi { 40. } else { 0. }
            + if searchable { 36. } else { 0. }
            + 10.)
            .clamp(46., 356.);
        let up = cx
            .try_global::<Menus>()
            .and_then(|m| m.room.get(&key))
            .is_some_and(|room| *room < tall + 16.);
        gpui::deferred(
            // under the 40 px field, or above it when the window ends first
            gpui::anchored()
                .position_mode(gpui::AnchoredPositionMode::Local)
                .when(up, |a| {
                    a.anchor(gpui::Anchor::BottomLeft)
                        .position(gpui::point(px(0.), px(0.)))
                })
                .when(!up, |a| a.position(gpui::point(px(0.), px(40.))))
                .snap_to_window_with_margin(px(8.))
                .child(
                    v_flex()
                        .id(SharedString::from(format!("select-list-{key}")))
                        .occlude()
                        .w(px(WIDTH))
                        .when(up, |d| d.mb(px(4.)))
                        .when(!up, |d| d.mt(px(4.)))
                        .p(px(4.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(z::popover_border())
                        .bg(z::popover_bg())
                        .shadow_lg()
                        .when_some(focus, |d, h| d.track_focus(&h))
                        .on_key_down(on_key)
                        .on_mouse_down_out(move |_, _, cx| {
                            let m = menus(cx);
                            if m.open.as_deref() == Some(k_out.as_str()) {
                                m.open = None;
                                m.picked.remove(&k_out);
                                m.closed_at = Some((k_out.clone(), std::time::Instant::now()));
                                cx.refresh_windows();
                            }
                        })
                        .children(search)
                        .child(
                            v_flex()
                                .id(SharedString::from(format!("select-rows-{key}")))
                                .max_h(px(280.))
                                .overflow_y_scroll()
                                .track_scroll(&scroll)
                                .gap(px(2.))
                                .children(rows)
                                .children(empty),
                        )
                        .children(done),
                ),
        )
        // over a dialog (its surface is a deferred layer at 100) and under menus (200):
        // at 1 the list opened beneath the dialog, unseen (Maher 2026-12-20, invite dialog)
        .with_priority(150)
    });
    v_flex()
        .w(px(WIDTH))
        .max_w_full()
        .child(trigger)
        .children(list)
        .children(error.map(|e| {
            div()
                .mt(px(4.))
                .text_size(px(12.))
                .text_color(z::danger())
                .child(super::error_text(Some(&e)))
        }))
        .into_any_element()
}

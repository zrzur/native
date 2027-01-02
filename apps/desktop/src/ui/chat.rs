//! The open conversation: header, the virtualised message list, the
//! composer and who is typing. Ported from the web client, file by file:
//! `src/interface/channels/ChannelHeader.tsx` + `common/CommonHeader.tsx` +
//! `layout/Header.tsx` (header), `text/SearchBox.tsx` (search field),
//! `text/TextChannel.tsx` (layout, member sidebar slot),
//! `messaging/elements/Container.tsx` (message row), `Message.tsx`
//! (avatar, name, badges), `MessageToolbar.tsx`, `Reactions.tsx`,
//! `Attachment.tsx` + `FileInfo.tsx` + `TextFile.tsx` + `SizedContent`
//! (files), `MessageReply.tsx`, `MessageDivider.tsx`,
//! `ConversationStart.tsx`, `composition/MessageBox.tsx` +
//! `text/Composition.tsx` (composer) and `CompositionInfo.tsx` (typing).

use crate::ui::side::Side as _;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, ExternalPaths, FocusHandle,
    Focusable as _, FollowMode, FontWeight, Hsla, InteractiveElement, IntoElement, ListAlignment,
    ListState, MouseButton, MouseDownEvent, ObjectFit, ParentElement, PathPromptOptions, Pixels,
    Point, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription,
    Task, WeakEntity, Window, deferred, div, img, list, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, Paste, Textarea, TextareaState},
    progress::Progress,
    spinner::Spinner,
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_core::outbox::Status;
use zrzur_core::permissions::{Permission, can};
use zrzur_i18n::t;

use super::{arg, tf};
use zrzur_markdown::Document;

use super::avatar::{avatar, file_url, user_avatar};
use super::composer_files::{self, ComposerFile};
use super::emoji_picker::{EmojiPicker, Pick, PickerEvent};
use super::image_viewer::{self, Viewer};
use super::markdown::{self, Ctx};
use super::{colors, time};
use crate::state::{AppState, StateEvent};
use crate::theme::{Palette, sizes};

/// Messages from the same person within this many minutes join one group.
const GROUP_MINUTES: i64 = 7;

/// The web's `--z-*` values this area uses that `Palette` does not carry
/// (zrzurTheme.ts; lane kit: read from the theme in effect).
pub mod tokens {
    use gpui::{Hsla, Rgba};

    pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Hsla {
        Rgba {
            r: r as f32 / 255.,
            g: g as f32 / 255.,
            b: b as f32 / 255.,
            a,
        }
        .into()
    }
    pub use crate::theme::tokens::hex; // (lane infra) one hex helper
    /// --z-message-hover: color-mix(#A9B0E8 5%, transparent)
    pub fn message_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.message_hover
    }
    /// --z-mention-bg
    pub fn mention_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.mention_bg
    }
    /// --z-mention-bar
    pub fn mention_bar() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.mention_bar
    }
    /// --z-mention-pill
    pub fn mention_pill() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.mention_pill
    }
    /// `--z-bg-raised` #191B2A
    pub fn bg_raised() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_raised
    }
    /// --z-border-subtle
    pub fn border_subtle() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.border_subtle
    }
    /// --z-border-strong (slate 2)
    pub fn border_strong() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.border_strong
    }
    /// --z-icon-muted: fg-muted 88% + icon accent (fg-secondary)
    pub fn icon_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_muted
    }
    /// --z-icon-hover: fg-primary 86% + icon accent
    pub fn icon_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_hover
    }
    /// --z-icon-neutral
    pub fn icon_neutral() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_neutral
    }
    /// --z-icon-active (accent text)
    pub fn icon_active() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_active
    }
    /// --z-bg-dock
    pub fn dock_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_dock
    }
    /// --z-dock-border: fg-primary 9%
    pub fn dock_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_primary.opacity(0.09)
    }
    /// --z-popover-bg
    pub fn popover_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.popover_bg.flat()
    }
    /// --z-popover-border
    pub fn popover_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.popover_border
    }
    /// --z-box-bg
    pub fn box_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.box_solid()
    }
    /// --z-box-border: rgb(160 170 255 / 0.08)
    pub fn box_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.box_border()
    }
    /// --z-accent-fill
    pub fn accent_fill() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_fill
    }
    /// --z-nav-hover
    pub fn nav_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.nav_hover
    }

    /// The fill of a floating box: one flat colour (docs/design)
    pub fn sheen(base: Hsla) -> gpui::Background {
        base.into()
    }
}

/// The web's icons (`components/ui/icons/Icon.tsx`): Hugeicons drawings,
/// outline style (stroke 1.5) or filled (stroke 2), in one colour, drawn
/// as SVG pictures.
pub mod icons {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Arc;

    use gpui::{Hsla, Image, ImageFormat, Img, Styled, img, px};

    macro_rules! drawing {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!("../../assets/chat/", $name, ".svg")),
            )
        };
    }

    const DRAWINGS: &[(&str, &str)] = &[
        drawing!("caret-left"),
        drawing!("caret-right"),
        drawing!("hash"),
        drawing!("gear-six"),
        drawing!("chat-circle"),
        drawing!("push-pin"),
        drawing!("users"),
        // (lane functest) the group header's "Add friends to group" (was: not
        // in this table, so the button was drawn empty)
        drawing!("user-plus"),
        // a bot form's file field (interactions/modal.rs)
        drawing!("upload-simple"),
        drawing!("magnifying-glass"),
        drawing!("plus"),
        drawing!("poll"),
        drawing!("activities"),
        drawing!("gif"),
        drawing!("sticker"),
        drawing!("smiley"),
        drawing!("microphone"),
        drawing!("paper-plane-tilt"),
        drawing!("arrow-bend-up-left"),
        drawing!("arrow-bend-up-right"),
        drawing!("pencil-simple"),
        drawing!("trash"),
        drawing!("dots-three"),
        drawing!("download-simple"),
        drawing!("file"),
        drawing!("file-text"),
        drawing!("image"),
        drawing!("video-camera"),
        drawing!("music-note"),
        drawing!("sprout"),
        drawing!("x"),
        drawing!("phone"),
    ];

    /// The `server_owner` badge art (`badges/badgeArt.ts`).
    const OWNER: &str = include_str!("../../assets/chat/badge-server-owner.svg");

    thread_local! {
        static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
    }

    use crate::theme::tokens::css_hex_alpha as hex; // (lane infra)

    fn inner(svg: &str) -> &str {
        let start = svg
            .find("<svg")
            .and_then(|i| svg[i..].find('>').map(|j| i + j + 1))
            .unwrap_or(0);
        let end = svg.rfind("</svg>").unwrap_or(svg.len());
        &svg[start..end]
    }

    fn cached(key: String, make: impl FnOnce() -> String) -> Arc<Image> {
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            crate::ui::kit::icon::room(&mut c);
            c.entry(key)
                .or_insert_with(|| {
                    Arc::new(Image::from_bytes(ImageFormat::Svg, make().into_bytes()))
                })
                .clone()
        })
    }

    fn picture(name: &str, size: f32, color: Hsla, filled: bool) -> Arc<Image> {
        let (color, alpha) = hex(color);
        let flip = crate::ui::kit::icon::mirrored(name);
        cached(
            format!("{name}|{size}|{color}|{alpha}|{filled}|{flip}"),
            || {
                let drawing = DRAWINGS
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, s)| *s)
                    .unwrap_or("<svg></svg>");
                let body = inner(drawing).replace("currentColor", &color);
                let (stroke, shape) = if filled {
                    (2.0, "fill-opacity=\"0.32\"")
                } else {
                    (1.5, "")
                };
                let body = if filled {
                    body.replace(
                        "class=\"z-shape\"",
                        &format!("class=\"z-shape\" fill=\"{color}\" {shape}"),
                    )
                } else {
                    body
                };
                // at its own size: GPUI draws SVG pictures at 2x (smooth edges)
                let s = size; // GPUI draws an SVG picture at 2x its own size already
                let body = if name == "plus" {
                    crate::ui::kit::icon::plus(s, &color)
                } else {
                    body
                };
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{alpha}"><g stroke-width="{stroke}"{}>{body}</g></svg>"#,
                    if flip { crate::ui::kit::icon::FLIP } else { "" }
                )
            },
        )
    }

    /// (lane fixJ) An outline icon as a vector (`kit::alive::vector`), so a
    /// button's motion can turn and scale it; mirrored as [`icon`] is.
    pub fn vector(name: &str, size: f32, color: Hsla) -> gpui::Svg {
        let drawing = DRAWINGS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, s)| *s)
            .unwrap_or("<svg></svg>");
        crate::ui::kit::alive::vector(
            drawing,
            size,
            color,
            1.5,
            crate::ui::kit::icon::mirrored(name),
        )
    }

    /// An outline icon, `size` px, in `color`.
    pub fn icon(name: &str, size: f32, color: Hsla) -> Img {
        img(picture(name, size, color, false))
            .size(px(size))
            .flex_none()
    }

    /// A filled icon (`<Icon filled>`).
    pub fn filled(name: &str, size: f32, color: Hsla) -> Img {
        img(picture(name, size, color, true))
            .size(px(size))
            .flex_none()
    }

    /// The server owner's crown badge.
    pub fn owner_badge(size: f32) -> Img {
        let pic = cached(format!("owner|{size}"), || {
            OWNER.replacen(
                r#"width="48" height="48""#,
                &format!(r#"width="{0}" height="{0}""#, size),
                1,
            )
        });
        img(pic).size(px(size)).flex_none()
    }
}

/// Whether the member list beside a server channel is open (the header's
/// "Member list" button; the web keeps it in its layout state).
#[derive(Clone, Copy)]
pub struct MembersShown(pub bool);
impl gpui::Global for MembersShown {}

pub fn members_shown(cx: &gpui::App) -> bool {
    cx.try_global::<MembersShown>().is_none_or(|m| m.0)
}

/// A round (or square) icon button whose icon changes colour on hover,
/// like the web's `IconButton` (`standard` / `toolbar` variants).
struct IconBtn {
    id: SharedString,
    icon: &'static str,
    box_size: f32,
    icon_size: f32,
    radius: f32,
    color: Hsla,
    hover_color: Hsla,
    hover_bg: Option<Hsla>,
    tooltip: Option<String>,
    /// what a screen reader says; the tooltip when not set
    label: Option<String>,
    /// (lane fixJ) how the icon moves on hover and press
    feel: crate::ui::kit::alive::Feel,
}

impl IconBtn {
    fn new(id: impl Into<SharedString>, icon: &'static str, box_size: f32, icon_size: f32) -> Self {
        Self {
            id: id.into(),
            icon,
            box_size,
            icon_size,
            radius: box_size / 2.,
            color: tokens::icon_muted(),
            hover_color: tokens::icon_hover(),
            hover_bg: None,
            tooltip: None,
            label: None,
            // (lane fixQ) a gear turns, every other icon presses
            feel: crate::ui::kit::alive::feel_for(icon),
        }
    }
    /// (lane fixJ) How the icon moves (a press by default).
    fn feel(mut self, feel: crate::ui::kit::alive::Feel) -> Self {
        self.feel = feel;
        self
    }
    fn aria_label(mut self, text: String) -> Self {
        self.label = Some(text);
        self
    }
    fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    fn colors(mut self, color: Hsla, hover: Hsla) -> Self {
        self.color = color;
        self.hover_color = hover;
        self
    }
    fn hover_bg(mut self, bg: Hsla) -> Self {
        self.hover_bg = Some(bg);
        self
    }
    fn tooltip(mut self, text: String) -> Self {
        self.tooltip = Some(text);
        self
    }
    /// The icon; its hover colour eases in (`--transitions-fast`) and it
    /// moves as its [`crate::ui::kit::alive::Feel`] says (lane fixJ).
    fn glyph(&self) -> gpui::Div {
        let (icon, size, rest, hover) = (self.icon, self.icon_size, self.color, self.hover_color);
        div()
            .relative()
            .size(px(size))
            .flex_none()
            .child(crate::ui::kit::alive::layer(
                self.id.clone(),
                self.feel,
                move |pose| {
                    let color =
                        crate::ui::kit::presence::lerp_color(rest, hover, pose.hover.clamp(0., 1.));
                    icons::vector(icon, size, color)
                        .with_transformation(pose.transformation())
                        .into_any_element()
                },
            ))
    }
    fn build(self) -> gpui::Stateful<gpui::Div> {
        self.build_glyph(|g| g.into_any_element())
    }
    /// [`Self::build`] with the glyph passed through `wrap` (the send
    /// arrow's flight).
    fn build_glyph(self, wrap: impl FnOnce(gpui::Div) -> AnyElement) -> gpui::Stateful<gpui::Div> {
        let glyph = wrap(self.glyph());
        let tip = self.tooltip.clone();
        let label = self.label.clone().or_else(|| tip.clone());
        div()
            .id(self.id.clone())
            // a button to screen readers, named by its label or tooltip
            .role(gpui::Role::Button)
            .when_some(label, |d, l| d.aria_label(l))
            .group(self.id.clone())
            .flex_none()
            .size(px(self.box_size))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(self.radius))
            .cursor_pointer()
            .relative()
            // (lane motion) the hover background eases in too, under the glyph
            .when_some(self.hover_bg, |d, bg| {
                let radius = self.radius;
                d.child(crate::ui::kit::presence::touch_layer(
                    self.id.clone(),
                    120,
                    crate::ui::kit::presence::Curve::Standard,
                    move |t| {
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(radius))
                            .bg(bg.opacity(t))
                            .into_any_element()
                    },
                ))
            })
            .when_some(tip, |d, text| {
                d.tooltip(crate::ui::kit::tooltip::tooltip(text.clone()))
            })
            .child(glyph)
            .child(crate::ui::kit::presence::touch_sensor(self.id.clone()))
    }
}

#[derive(Clone, PartialEq)]
enum Row {
    Start,
    Day(String),
    /// `MessageDivider unread`: before the first message after the last
    /// read one (as it was when the channel opened)
    Unread(String),
    Message {
        id: String,
        head: bool,
    },
    /// A message on its way out, and whether it starts a group
    Pending(String, bool),
    /// A command on its way or a bot's private answer (`EphemeralMessages`),
    /// after the last message: `ix-p:<id>` / `ix-e:<id>`
    Interaction(String),
}

impl Row {
    fn key(&self) -> String {
        match self {
            Row::Start => "start".into(),
            Row::Day(id) => format!("day:{id}"),
            Row::Unread(id) => format!("unread:{id}"),
            Row::Message { id, .. } => id.clone(),
            Row::Pending(n, _) => format!("pending:{n}"),
            Row::Interaction(k) => k.clone(),
        }
    }
}

/// A text file's preview (`textPreview.ts`): the first lines and the count.
#[derive(Clone)]
enum TextPreview {
    Loading,
    Ready {
        head: String,
        full: String,
        lines: usize,
        foldable: bool,
    },
    Failed,
}

const PREVIEW_LINES: usize = 6;
const AUTO_LOAD_MAX_BYTES: isize = 512_000;

fn preview_text(text: &str) -> TextPreview {
    let normalised = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalised.strip_suffix('\n').unwrap_or(&normalised);
    let all: Vec<&str> = trimmed.split('\n').collect();
    let head = all
        .iter()
        .take(PREVIEW_LINES)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let full: String = normalised.chars().take(100_000).collect();
    TextPreview::Ready {
        foldable: all.len() > PREVIEW_LINES || head.len() > PREVIEW_LINES * 80,
        lines: all.len(),
        head,
        full,
    }
}

/// A thread's notice beside the message box (`ThreadBeside.tsx` `Notice`).
fn box_notice(text: String, below: f32) -> AnyElement {
    div()
        .flex_none()
        .mx(px(16.))
        .mb(px(below))
        .child(crate::ui::panels::notice_box(text))
        .into_any_element()
}

pub struct ChatView {
    state: Entity<AppState>,
    channel: Option<String>,
    rows: Vec<Row>,
    /// (scrolling) what each row showed at the last rebuild, by key: a row
    /// whose content changed is measured again, the others keep their height
    row_sigs: HashMap<String, u64>,
    list: ListState,
    /// (scrolling) the place left in each channel of this view: the key of
    /// the row at the top and how far into it, kept when another channel
    /// opens and put back when it opens again (none: it was at the newest)
    places: HashMap<String, (String, Pixels)>,
    /// a kept place waiting for its channel's rows
    place_pending: Option<(String, Pixels)>,
    composer: Entity<TextareaState>,
    reply_to: Option<String>,
    editing: Option<String>,
    /// `EditMessage`: the message's own editor while it is being edited
    edit_box: Option<(Entity<TextareaState>, gpui::Subscription)>,
    /// Parsed message text, keyed by id, with the text it was parsed from.
    parsed: HashMap<String, (String, Document)>,
    /// Files waiting in the composer.
    files: Vec<ComposerFile>,
    /// A file that could not be added: title and text.
    file_error: Option<(String, String)>,
    /// The open emoji picker and what it is for.
    picker: Option<(Entity<EmojiPicker>, PickerTarget, Subscription)>,
    /// When the picker last closed by a click outside (so the button that
    /// was clicked does not open it again at once).
    picker_closed: Option<Instant>,
    /// Where the hovered message and the one being reacted to are, for the
    /// reaction picker beside the message (`Message.tsx` `msgRef`)
    msg_boxes: std::rc::Rc<std::cell::RefCell<HashMap<String, gpui::Bounds<Pixels>>>>,
    viewer: Option<Viewer>,
    viewer_focus: FocusHandle,
    /// The conversation itself (no text field): keys typed here go to the
    /// composer or to the message under the pointer
    chat_focus: FocusHandle,
    /// The message under the pointer (its toolbar shows).
    hovered: Option<String>,
    /// Which row or toolbar holds the pointer, to clear `hovered` when it leaves.
    hover_track: crate::ui::messages::hover::HoverTrack,
    /// The message with keyboard focus (Up/Down in the conversation)
    focused_msg: Option<String>,
    /// Text file previews by file id, and the ones opened in full.
    previews: HashMap<String, TextPreview>,
    previews_open: HashSet<String>,
    /// Parsed bot answers only this person sees (interactions lane)
    docs: crate::ui::panels::Docs,
    /// the interaction rows last built (`timeline_entries`)
    ix_seen: u64,
    /// The header's search field (panels lane `SearchBox`)
    search: Option<Entity<crate::ui::panels::search::SearchBox>>,
    /// A forum channel's page, in place of the message list
    forum: Option<(String, Entity<crate::ui::forum::ForumView>)>,
    /// Shows this one channel and does not follow the route (the chat
    /// beside a voice call, `for_channel`)
    fixed: bool,
    /// a fixed view's channel keeps its history while the view lives
    _on_screen: Option<crate::state::OnScreen>,
    /// (lane voicex) the room chat beside a call: no header and no member
    /// list (the room chat panel has its own head), the box full width
    bare: bool,
    /// A thread beside its channel (`ThreadBeside.tsx`): a notice above
    /// the message box (archived) and one in its place (locked, threads
    /// off, no permission to write there)
    above_box: Option<String>,
    box_off: Option<String>,
    /// (lane voicex) the message box's width, last drawn: below
    /// `COMPOSER_COMPACT_WIDTH` the poll, GIF, sticker and voice buttons wait
    /// in the "+" menu (MessageBox.tsx)
    composer_w: std::rc::Rc<std::cell::Cell<f32>>,
    /// (lane voicex) the view's own width: a narrow chat (split view, a
    /// Screen layout part) leaves the member list out
    view_w: std::rc::Rc<std::cell::Cell<f32>>,
    /// the size the cards were last drawn at ([`super::embeds::card_scale`])
    card_scale: f32,
    /// the account's age was asked for (the message-request banner's
    /// `minor`), once per view
    age_asked: bool,
    /// (lane functest) the composer's current placeholder, so it is
    /// only set again when it changes
    placeholder: String,
    _subs: Vec<Subscription>,
    _typing_timer: Task<()>,
}

// (lane parity) Ctrl+E, Ctrl+Shift+U, Ctrl+Shift+8, Ctrl+F (chat/parity_keys.rs)
mod parity_keys;

/// What a chosen emoji is for.
#[derive(Clone, Debug, PartialEq)]
enum PickerTarget {
    Composer,
    React(String),
}

impl ChatView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(state, None, window, cx)
    }

    /// A chat that always shows `channel` and does not follow the route:
    /// the room's linked text channel beside a voice call.
    /// (lane voicex) `for_channel` drawn bare: the room chat beside a call
    pub fn room_chat(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::for_channel(state, channel, window, cx);
        view.bare = true;
        view
    }

    /// `ThreadBeside.tsx`: the thread's notices around the message box;
    /// `off` takes the box's place. Redraws only when they change.
    pub fn set_box_notices(
        &mut self,
        above: Option<String>,
        off: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.above_box != above || self.box_off != off {
            self.above_box = above;
            self.box_off = off;
            cx.notify();
        }
    }

    pub fn for_channel(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ch = channel.clone();
        state.update(cx, |s, cx| s.load_messages(ch, cx));
        Self::build(state, Some(channel), window, cx)
    }

    fn build(
        state: Entity<AppState>,
        fixed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        super::link_open::set_state(&state, cx);
        super::embeds::init_save_data(cx);
        // (lane select) spell checking: ui/spellcheck.rs
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 12)
                .submit_on_enter(true)
                .spell_checker(super::spellcheck::checker())
        });
        // (scrolling) rows not drawn yet count as the average row, so the
        // scrollbar is sized for the whole history held
        let list =
            ListState::new(0, ListAlignment::Bottom, px(600.)).estimate_unmeasured_heights(px(80.));
        list.set_follow_mode(FollowMode::Tail);
        let weak = cx.weak_entity();
        list.set_scroll_handler(move |ev, _window, cx| {
            if ev.visible_range.start < 5 {
                weak.update(cx, |this, cx| this.load_older(cx)).ok();
            }
            // the message being read, kept when another channel opens
            weak.update(cx, |this, _| {
                if let Some(ch) = this.channel.as_deref() {
                    let at_end = this.list.is_following_tail()
                        || this.list.is_scrolled_to_end() == Some(true);
                    let top = this
                        .rows
                        .iter()
                        .skip(ev.visible_range.start.saturating_sub(1))
                        .find_map(|r| match r {
                            Row::Message { id, .. } => Some(id.as_str()),
                            _ => None,
                        });
                    crate::state::set_reading(ch, top.filter(|_| !at_end));
                }
            })
            .ok();
            // (lane routes) a history opened by a jump loads newer pages (ui/jump.rs)
            weak.update(cx, |this, cx| {
                if ev.visible_range.end + 5 >= this.rows.len()
                    && let Some(ch) = this.channel.clone()
                {
                    crate::ui::jump::load_newer(&this.state, &ch, cx);
                }
            })
            .ok();
        });

        let subs = vec![
            cx.subscribe_in(
                &composer,
                window,
                |this, input, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { shift: false, .. } => {
                        let text = input.read(cx).value().to_string();
                        // a chosen command runs (its text stays until the bot has it);
                        // `/name` typed in full chooses that command
                        if let Some(ch) = this.channel.clone()
                            && crate::ui::interactions::picker::run_active(
                                &this.state,
                                &ch,
                                &this.composer,
                                window,
                                cx,
                            )
                        {
                            return;
                        }
                        // (G-039) in slowmode: nothing is sent, the text stays
                        if this.channel.as_deref().is_some_and(|c| {
                            crate::ui::messages::slowmode::blocked(&this.state.read(cx).store, c)
                        }) {
                            return;
                        }
                        // (G-038) too long to send: Enter turns it into message.txt
                        if this.too_long(&text, cx) {
                            this.send_as_file(window, cx);
                            return;
                        }
                        // (G-049) the app's own commands change the text first; one
                        // that needs text and has none sends nothing
                        let text = match crate::ui::interactions::builtins::apply(&text) {
                            Some(own) if own.is_empty() => return,
                            Some(own) => own,
                            None => text,
                        };
                        this.submit(&text, cx);
                        input.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    InputEvent::Change => {
                        // (lane media) `:ID:` custom emoji shown as their pictures
                        crate::ui::messages::composer_emoji::sync(
                            input,
                            &this.state,
                            this.channel.as_deref(),
                            cx,
                        );
                        if let Some(c) = this.channel.clone() {
                            let value = input.read(cx).value().to_string();
                            // the channel's draft (state/draft.ts): one per channel
                            let changed = {
                                let mut st = crate::logic::stores().lock();
                                let stored = st.draft.get_draft(&c).content.unwrap_or_default();
                                if stored == value {
                                    false
                                } else {
                                    st.update("draft", |st| {
                                        if value.is_empty() {
                                            st.draft.clear_draft(&c);
                                        } else {
                                            st.draft.set_draft(
                                                &c,
                                                Some(zrzur_logic::state::draft::DraftData {
                                                    content: Some(value.clone()),
                                                    ..Default::default()
                                                }),
                                            );
                                        }
                                    });
                                    true
                                }
                            };
                            if changed && !value.is_empty() {
                                this.state.update(cx, |s, _| s.typing(&c));
                            }
                        }
                        cx.notify();
                    }
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &state,
                window,
                |this, _, ev: &StateEvent, window, cx| match ev {
                    StateEvent::Messages(c) | StateEvent::OlderLoaded(c)
                        if this.channel.as_deref() == Some(c.as_str()) =>
                    {
                        this.rebuild(cx);
                    }
                    StateEvent::Dev(cmd) => this.dev(&cmd.name, &cmd.arg, window, cx),
                    _ => {}
                },
            ),
            cx.observe_in(&state, window, |this, _, window, cx| {
                let current = if this.fixed {
                    this.channel.clone()
                } else {
                    this.state.read(cx).current_channel()
                };
                if current != this.channel {
                    // (scrolling) the place in the channel being left stays
                    // for its return (it was reset to the newest each time)
                    if let Some(old) = this.channel.clone() {
                        this.keep_place(&old);
                    }
                    this.place_pending = current.as_ref().and_then(|c| this.places.get(c).cloned());
                    this.channel = current;
                    // a room still counting down its slowmode: the timer wakes for it
                    crate::wake::started();
                    this.update_placeholder(window, cx);
                    this.restore_draft(window, cx);
                    this.reply_to = None;
                    this.editing = None;
                    this.edit_box = None;
                    this.files.clear();
                    this.file_error = None;
                    this.picker = None;
                    this.hovered = None;
                    this.hover_track.reset();
                    this.rows.clear();
                    this.list.reset(0);
                    this.rebuild(cx);
                } else {
                    // (lane functest) the same channel renamed, or the right
                    // to write changed (unblocked, role edits): the
                    // placeholder follows (was: kept until the channel changed)
                    this.update_placeholder(window, cx);
                    // a mentioned person's name that has only now arrived
                    let ch = this.channel.as_deref();
                    crate::ui::messages::composer_emoji::sync(&this.composer, &this.state, ch, cx);
                    if let Some((ed, _)) = &this.edit_box {
                        crate::ui::messages::composer_emoji::sync(ed, &this.state, ch, cx);
                    }
                }
                cx.notify();
            }),
        ];

        // Typing marks expire on their own; redraw once a second while any
        // show (or a slowmode wait counts down), asleep otherwise.
        let mut woken = crate::wake::typing_or_wait();
        let typing_timer = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            loop {
                let busy = this
                    .read_with(cx, |this, cx| {
                        this.channel.as_deref().is_some_and(|c| {
                            !this.state.read(cx).store.typing_in(c).is_empty()
                                || crate::ui::messages::slowmode::ticking(c)
                        })
                    })
                    .unwrap_or(false);
                if busy {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                } else if woken.next().await.is_none() {
                    break;
                }
                let alive = this
                    .update(cx, |this, cx| {
                        let expired = this.state.update(cx, |s, _| s.store.expire_typing());
                        if this.channel.as_ref().is_some_and(|c| expired.contains(c)) {
                            cx.notify();
                        }
                        // (G-039) the slowmode countdown
                        if this
                            .channel
                            .as_deref()
                            .is_some_and(crate::ui::messages::slowmode::ticking)
                        {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        let mut this = Self {
            state: state.clone(),
            channel: fixed.clone().or_else(|| state.read(cx).current_channel()),
            rows: Vec::new(),
            row_sigs: HashMap::new(),
            list,
            places: HashMap::new(),
            place_pending: None,
            composer,
            reply_to: None,
            editing: None,
            edit_box: None,
            parsed: HashMap::new(),
            files: Vec::new(),
            file_error: None,
            picker: None,
            picker_closed: None,
            msg_boxes: Default::default(),
            viewer: None,
            viewer_focus: cx.focus_handle(),
            chat_focus: cx.focus_handle(),
            hovered: None,
            hover_track: Default::default(),
            focused_msg: None,
            previews: HashMap::new(),
            previews_open: HashSet::new(),
            docs: Default::default(),
            ix_seen: 0,
            search: None,
            forum: None,
            fixed: fixed.is_some(),
            _on_screen: fixed.as_deref().map(crate::state::OnScreen::new),
            bare: false,
            above_box: None,
            box_off: None,
            composer_w: Default::default(),
            view_w: Default::default(),
            card_scale: 1.,
            age_asked: false,
            placeholder: String::new(),
            _subs: subs,
            _typing_timer: typing_timer,
        };
        this.rebuild(cx);
        this.update_placeholder(window, cx);
        this.restore_draft(window, cx);
        this
    }

    /// Puts the channel's saved draft back in the box (the web keeps one
    /// draft per channel and shows it again on return).
    fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .channel
            .as_ref()
            .and_then(|c| crate::logic::stores().lock().draft.get_draft(c).content)
            .unwrap_or_default();
        self.composer
            .update(cx, |s, cx| set_text_at_end(s, text, window, cx));
        crate::ui::messages::composer_emoji::sync(
            &self.composer,
            &self.state,
            self.channel.as_deref(),
            cx,
        );
    }

    /// Adds text at the end of the box and focuses it (the user menu's
    /// "Mention").
    fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.composer.read(cx).value().to_string();
        let joined = if value.is_empty() || value.ends_with(' ') {
            format!("{value}{text}")
        } else {
            format!("{value} {text}")
        };
        self.composer.update(cx, |s, cx| {
            set_text_at_end(s, joined, window, cx);
            s.focus(window, cx);
        });
        crate::ui::messages::composer_emoji::sync(
            &self.composer,
            &self.state,
            self.channel.as_deref(),
            cx,
        );
    }

    fn update_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let Some(channel) = &self.channel else { return };
        let text = if can(&s.store, channel, Permission::SendMessage) {
            tf("Message {0}", &[arg(channel_name(s, channel))])
        } else {
            t("You don't have permission to send messages in this channel.").into_owned()
        };
        if text == self.placeholder {
            return;
        }
        self.placeholder = text.clone();
        self.composer
            .update(cx, |c, cx| c.set_placeholder(text, window, cx));
    }

    fn load_older(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.channel.clone() {
            self.state.update(cx, |s, cx| s.load_older(c, cx));
        }
    }

    // ------------------------------------------------------------ files

    fn can_upload(&self, cx: &Context<Self>) -> bool {
        let s = self.state.read(cx);
        self.channel
            .as_ref()
            .is_some_and(|c| can(&s.store, c, Permission::UploadFiles))
    }

    /// Adds files to the composer, after the size and count checks.
    fn add_files(&mut self, files: Vec<ComposerFile>, cx: &mut Context<Self>) {
        if files.is_empty() || !self.can_upload(cx) {
            return;
        }
        let (max_size, max_count) = self.state.read(cx).attachment_limits();
        let (ok, error) = composer_files::check_sizes(files, max_size);
        self.file_error = error;
        let room = max_count.saturating_sub(self.files.len());
        self.files.extend(ok.into_iter().take(room));
        cx.notify();
    }

    fn add_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let files = composer_files::from_paths(&paths);
        self.add_files(files, cx);
    }

    /// The system's file picker (the web's "Upload file").
    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_upload(cx) {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Upload file").into_owned().into()),
        });
        cx.spawn_in(window, async move |this: WeakEntity<Self>, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| this.add_paths(paths, cx));
            }
        })
        .detach();
    }

    /// A paste with pictures or files adds them; text is left to the box,
    /// unless it would take the message over the limit (G-038: then it
    /// becomes `message.txt`, `onPasteText`).
    fn paste_files(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let files = composer_files::from_clipboard(&item);
        if files.is_empty() {
            let Some(pasted) = item.text() else {
                return false;
            };
            let (value, range) = {
                let c = self.composer.read(cx);
                (c.value().to_string(), c.selected_range())
            };
            let before = value.get(..range.start).unwrap_or(&value);
            let after = value.get(range.end..).unwrap_or_default();
            let rules = self.long_rules(cx);
            if !crate::ui::messages::long_message::paste_becomes_file(
                &pasted, before, after, &rules,
            ) {
                return false;
            }
            self.files
                .push(crate::ui::messages::long_message::file(&pasted));
            cx.notify();
            return true;
        }
        self.add_files(files, cx);
        true
    }

    /// (G-038) `longMessageRules`: what decides whether text may become
    /// `message.txt` here.
    fn long_rules(&self, cx: &gpui::App) -> crate::ui::messages::long_message::Rules {
        let s = self.state.read(cx);
        let (max_file_size, max_files) = s.attachment_limits();
        let can_upload = self.channel.as_ref().is_some_and(|c| {
            can(&s.store, c, Permission::SendMessage) && can(&s.store, c, Permission::UploadFiles)
        });
        crate::ui::messages::long_message::Rules {
            max_length: crate::ui::messages::long_message::max_length(s.config.as_ref(), cx),
            can_upload,
            max_file_size,
            files_in_draft: self.files.len(),
            max_files,
        }
    }

    /// `isTooLong`: the text is over the message limit.
    fn too_long(&self, text: &str, cx: &gpui::App) -> bool {
        crate::ui::messages::long_message::message_length(text) > self.long_rules(cx).max_length
    }

    /// `sendAsFile`: the whole message, too long to send, becomes
    /// `message.txt`; the box is emptied and the file waits to be sent (or
    /// removed) like any other. False when it cannot be a file here.
    fn send_as_file(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.composer.read(cx).value().to_string();
        if !crate::ui::messages::long_message::can_become_file(&text, &self.long_rules(cx)) {
            return false;
        }
        self.files
            .push(crate::ui::messages::long_message::file(&text));
        if let Some(c) = self.channel.clone() {
            crate::logic::stores()
                .lock()
                .update("draft", |st| st.draft.clear_draft(&c));
        }
        self.composer.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
        true
    }

    /// Fetches a text attachment for its preview (`TextFile.tsx`'s `load`).
    fn load_preview(&mut self, file_id: String, url: String, cx: &mut Context<Self>) {
        if matches!(
            self.previews.get(&file_id),
            Some(TextPreview::Loading | TextPreview::Ready { .. })
        ) {
            return;
        }
        self.previews.insert(file_id.clone(), TextPreview::Loading);
        // (secfix) only the start is shown: never more than 256 KB read
        // (lane infra) the request itself lives in crate::runtime
        let fetch = crate::runtime::fetch_start(cx, url, 256 << 10);
        cx.spawn(async move |this, cx| {
            let result = fetch
                .await
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            let preview = match result {
                Ok(text) => preview_text(&text),
                Err(_) => TextPreview::Failed,
            };
            this.update(cx, |this, cx| {
                this.previews.insert(file_id, preview);
                this.list.remeasure();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------ emoji

    fn toggle_picker(&mut self, target: PickerTarget, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|(_, t, _)| *t == target) {
            self.picker = None;
            cx.notify();
            return;
        }
        // the click outside that closed it was on this button
        if self.picker.is_none()
            && self
                .picker_closed
                .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        self.open_picker(target, window, cx);
    }

    fn open_picker(&mut self, target: PickerTarget, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let picker = cx.new(|cx| EmojiPicker::new(state, window, cx));
        let sub = cx.subscribe_in(
            &picker,
            window,
            |this, _, ev: &PickerEvent, window, cx| match ev {
                PickerEvent::Picked(pick) => this.on_pick(pick.clone(), window, cx),
                PickerEvent::Dismiss => {
                    this.picker = None;
                    this.picker_closed = Some(Instant::now());
                    this.composer.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                }
            },
        );
        self.picker = Some((picker, target, sub));
        cx.notify();
    }

    fn on_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, target, _)) = self.picker.take() else {
            return;
        };
        match target {
            PickerTarget::Composer => {
                // (lane media) a custom emoji goes in as one token drawn as its picture
                if let Pick::Custom { id, .. } = &pick {
                    crate::ui::messages::composer_emoji::insert(
                        &self.composer,
                        &self.state,
                        self.channel.as_deref(),
                        id,
                        window,
                        cx,
                    );
                    self.composer.update(cx, |s, cx| s.focus(window, cx));
                } else {
                    let text = pick.composer_text();
                    self.composer.update(cx, |s, cx| {
                        s.insert(text, window, cx);
                        s.focus(window, cx);
                    });
                }
            }
            PickerTarget::React(message) => {
                if let Some(channel) = self.channel.clone() {
                    let emoji = pick.reaction();
                    self.state.update(cx, |s, cx| {
                        s.toggle_reaction(&channel, &message, &emoji, cx)
                    });
                }
            }
        }
        cx.notify();
    }

    // ----------------------------------------------------------- viewer

    fn open_viewer(&mut self, viewer: Viewer, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer = Some(viewer);
        self.viewer_focus.focus(window, cx);
        cx.notify();
    }

    fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer = None;
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// `setEditingMessage(true)`: your newest message that you may edit.
    fn edit_last_own(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(channel) = self.channel.clone() else {
            return false;
        };
        let found = {
            let s = self.state.read(cx);
            let me = s.store.me.clone().unwrap_or_default();
            s.store.messages.get(&channel).and_then(|l| {
                l.by_id
                    .values()
                    .rev()
                    .find(|m| {
                        zrzur_logic::text::editable::editable_by_me(
                            m.author == me,
                            m.forwarded.is_some(),
                            m.poll.is_some(),
                        )
                    })
                    .map(|m| (m.id.clone(), m.content.clone().unwrap_or_default()))
            })
        };
        let Some((id, text)) = found else {
            return false;
        };
        self.start_edit(id, text, window, cx);
        true
    }

    /// (scrolling) Home: the oldest message held, as a browser's Home on the
    /// list; the older page loads from there and the place stays.
    fn scroll_home(&mut self, cx: &mut Context<Self>) {
        self.list.pause_following_tail();
        self.list.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        self.load_older(cx);
    }

    /// `CHAT_JUMP_END` (TextChannel.tsx): mark read, forget the last read
    /// mark, scroll to the newest message; the composer takes the keys.
    fn jump_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else {
            return;
        };
        crate::ui::jump::to_present(&self.state, &channel, cx);
        self.state.update(cx, |s, cx| s.ack_current(cx));
        crate::ui::messages::bars::clear_last_read_mark(cx);
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        self.rebuild(cx);
    }

    /// Escape for the conversation: a picker or the viewer closes first
    /// (CloseFloating; the autocomplete closes in its own key interceptor,
    /// before this), then a reply or the last file goes
    /// (`CHAT_REMOVE_COMPOSITION_ELEMENT`), else `CHAT_JUMP_END`.
    fn composer_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.picker.is_some() || self.viewer.is_some() {
            return false;
        }
        self.focused_msg = None;
        if self.reply_to.take().is_some() || self.files.pop().is_some() {
            self.file_error = None;
        } else {
            self.jump_end(window, cx);
        }
        cx.notify();
        true
    }

    /// The chat's keys (Composition.tsx, TextChannel.tsx, keybindHandler,
    /// messageKeys.ts): Up in an empty box edits your last message; Escape
    /// drops a reply or a file first (`CHAT_REMOVE_COMPOSITION_ELEMENT`),
    /// else marks read and jumps to the newest (`CHAT_JUMP_END`); with no
    /// text field focused, R/E/Delete/P/Ctrl+C act on the message under the
    /// pointer and any other letter starts typing in the composer
    /// (`CHAT_FOCUS_COMPOSITION` and its filter).
    /// `pageMessages`: Page Up / Page Down scroll the conversation from the
    /// message box, unless the box has more text than it shows (it pages
    /// its own). GPUI's list does not page itself, so from the conversation
    /// (`in_list`) it scrolls by the same step.
    fn page_conversation(&mut self, code: &str, in_list: bool, cx: &mut Context<Self>) -> bool {
        let own_scroll = !in_list && self.composer.read(cx).value().lines().count() > 12;
        let height = f32::from(self.list.viewport_bounds().size.height);
        match zrzur_logic::text::message_keys::page_messages(
            code, false, false, false, own_scroll, height,
        ) {
            Some(by) => {
                // at the end the bottom-aligned list has no anchor and counts
                // its "top" from the end: one view higher is the real top
                let at_end = self.list.logical_scroll_top().item_ix >= self.list.item_count();
                if at_end && by > 0. {
                    return true;
                }
                self.list
                    .scroll_by(px(if at_end { by - height } else { by }));
                cx.notify();
                true
            }
            None => false,
        }
    }

    fn on_key(&mut self, ev: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        let in_composer = self.composer.read(cx).focus_handle(cx).is_focused(window);
        let in_chat = self.chat_focus.is_focused(window);
        log::debug!("chat key {} composer={in_composer} chat={in_chat}", ks.key);
        let plain = !m.control && !m.alt && !m.platform && !m.shift;
        // (scrolling) Home / End belong to the conversation wherever the keys
        // are in it (a message, the scrollbar, a header button), unless a
        // text field has them: the message box, an edit, the search field
        // keep their own Home / End (the caret)
        if plain
            && matches!(ks.key.as_str(), "home" | "end")
            && !window.is_action_available(&gpui_component::input::MoveHome, cx)
        {
            if ks.key == "home" {
                self.scroll_home(cx);
            } else {
                self.jump_end(window, cx);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if !in_composer && !in_chat {
            return;
        }
        match ks.key.as_str() {
            "up" if in_composer && plain && self.composer.read(cx).value().is_empty() => {
                if self.edit_last_own(window, cx) {
                    cx.stop_propagation();
                }
                return;
            }
            // from the box (when its text input has no binding for them)
            "pageup" | "pagedown" if in_composer && plain => {
                let code = if ks.key == "pageup" {
                    "PageUp"
                } else {
                    "PageDown"
                };
                if self.page_conversation(code, false, cx) {
                    cx.stop_propagation();
                }
                return;
            }
            "escape" if plain => {
                if self.composer_escape(window, cx) {
                    cx.stop_propagation();
                }
                return;
            }
            _ => {}
        }
        if !in_chat {
            return;
        }
        if plain && matches!(ks.key.as_str(), "pageup" | "pagedown") {
            let code = if ks.key == "pageup" {
                "PageUp"
            } else {
                "PageDown"
            };
            if self.page_conversation(code, true, cx) {
                cx.stop_propagation();
            }
            return;
        }
        // `moveMessageFocus`: Up / Down between the messages; from the
        // conversation itself the newest one takes the focus first
        if let Some(arrow) = match ks.key.as_str() {
            "up" => Some(zrzur_logic::text::message_keys::Arrow::Up),
            "down" => Some(zrzur_logic::text::message_keys::Arrow::Down),
            _ => None,
        } {
            let ids: Vec<(usize, String)> = self
                .rows
                .iter()
                .enumerate()
                .filter_map(|(ix, r)| match r {
                    Row::Message { id, .. } => Some((ix, id.clone())),
                    _ => None,
                })
                .collect();
            let from = self
                .focused_msg
                .as_ref()
                .and_then(|f| ids.iter().position(|(_, id)| id == f));
            // `lastInView`: with no message focused yet, the newest one on
            // screen is the start (rows not laid out count as outside)
            let in_view = if from.is_none() {
                let view = self.list.viewport_bounds();
                let (top, bottom) = (f32::from(view.top()), f32::from(view.bottom()));
                let rows: Vec<(f32, f32)> = ids
                    .iter()
                    .map(|(ix, _)| {
                        self.list
                            .bounds_for_item(*ix)
                            .map(|b| (f32::from(b.top()), f32::from(b.bottom())))
                            .unwrap_or((f32::MAX, f32::MAX))
                    })
                    .collect();
                zrzur_logic::text::message_keys::last_in_view(&rows, top, bottom)
            } else {
                None
            };
            if let Some(at) = zrzur_logic::text::message_keys::move_message_focus(
                arrow,
                !plain,
                ids.len(),
                from,
                in_view,
            ) {
                let (row_ix, id) = ids[at].clone();
                self.focused_msg = Some(id);
                // (scrolling) moving up from the newest leaves tail-follow,
                // or the list would snap back to the end
                self.list.pause_following_tail();
                self.list.scroll_to_reveal_item(row_ix);
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        // messageKeys.ts on the message with the keys, else the one under
        // the pointer
        if let Some(id) = self.focused_msg.clone().or_else(|| self.hovered.clone()) {
            let code = match ks.key.as_str() {
                "r" => "KeyR",
                "e" => "KeyE",
                "p" => "KeyP",
                "c" => "KeyC",
                "delete" => "Delete",
                "backspace" => "Backspace",
                _ => "",
            };
            let key = zrzur_logic::text::message_keys::KeyLike {
                code,
                ctrl: m.control,
                meta: m.platform,
                shift: m.shift,
                alt: m.alt,
                composing: false,
            };
            if let Some(action) =
                zrzur_logic::text::message_keys::message_key_action(&key, cfg!(target_os = "macos"))
            {
                if self.message_key(&id, action, window, cx) {
                    cx.stop_propagation();
                    return;
                }
            }
        }
        // CHAT_FOCUS_COMPOSITION: one character, no modifier but for paste
        // and select all
        let modifier = m.control || m.platform;
        // a synthetic keystroke may carry no `key_char`: a plain letter key
        // stands for itself
        let typed = ks
            .key_char
            .clone()
            .or_else(|| {
                (!modifier && !m.alt && ks.key.chars().count() == 1).then(|| {
                    if m.shift {
                        ks.key.to_uppercase()
                    } else {
                        ks.key.clone()
                    }
                })
            })
            .filter(|c| c.chars().count() == 1 && c != " ");
        let allowed = !modifier || matches!(ks.key.as_str(), "v" | "a");
        if allowed && (typed.is_some() || modifier) {
            let text = if modifier { None } else { typed };
            let paste = modifier && ks.key == "v";
            self.composer.update(cx, |s, cx| {
                s.focus(window, cx);
                // typed at the end of what is there
                if let Some(c) = text {
                    let end = s.value().len();
                    s.set_selected_range(end..end, cx);
                    s.replace(c, window, cx);
                }
            });
            // Ctrl+V: the paste lands in the composer (files too, through
            // its own Paste handler)
            if paste {
                window.defer(cx, |window, cx| window.dispatch_action(Box::new(Paste), cx));
            }
            self.focused_msg = None;
            cx.stop_propagation();
        }
    }

    /// `handleMessageKey`: what the key does to message `id`; the same rules
    /// as its menu. Returns whether it did something.
    fn message_key(
        &mut self,
        id: &str,
        action: zrzur_logic::text::message_keys::MessageKeyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use zrzur_logic::text::message_keys::MessageKeyAction as K;
        let Some(channel) = self.channel.clone() else {
            return false;
        };
        let (mine, official, forwarded, poll, content, can_send, can_manage) = {
            let s = self.state.read(cx);
            let Some(m) = s.store.messages.get(&channel).and_then(|l| l.by_id.get(id)) else {
                return false;
            };
            let me = s.store.me.clone().unwrap_or_default();
            let official = s.store.users.get(&m.author).is_some_and(|u| u.official);
            (
                m.author == me,
                official,
                m.forwarded.is_some(),
                m.poll.is_some(),
                m.content.clone().unwrap_or_default(),
                can(&s.store, &channel, Permission::SendMessage),
                can(&s.store, &channel, Permission::ManageMessages),
            )
        };
        if official {
            return false;
        }
        let is_dm = matches!(
            self.state.read(cx).store.channels.get(&channel),
            Some(
                v0::Channel::DirectMessage { .. }
                    | v0::Channel::Group { .. }
                    | v0::Channel::SavedMessages { .. }
            )
        );
        match action {
            K::Reply if can_send => {
                self.reply_to = Some(id.to_owned());
                self.composer.update(cx, |s, cx| s.focus(window, cx));
            }
            K::Edit
                if can_send
                    && zrzur_logic::text::editable::editable_by_me(mine, forwarded, poll) =>
            {
                self.start_edit(id.to_owned(), content, window, cx);
            }
            K::Delete if mine => {
                crate::ui::modals::message::open_delete_message(
                    window,
                    cx,
                    &self.state,
                    &channel,
                    id,
                );
            }
            K::DeleteNow if mine => {
                let id = id.to_owned();
                self.state
                    .update(cx, |s, cx| s.delete_message(&channel, &id, cx));
            }
            K::Pin if is_dm || can_manage => {
                crate::ui::modals::message::open_pin_message(window, cx, &self.state, &channel, id);
            }
            K::Copy if !content.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(content))
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// After a row or the toolbar reported the pointer leaving: once the whole event
    /// has run (the next row's or the toolbar's "entered" included), clear the hovered
    /// message if nothing holds the pointer any more. The emoji picker opened from the
    /// toolbar keeps its message hovered.
    fn settle_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, _, cx| {
            if !this.hover_track.is_out() || this.hovered.is_none() {
                return;
            }
            let picking = this.picker.as_ref().is_some_and(
                |(_, t, _)| matches!(t, PickerTarget::React(r) if Some(r) == this.hovered.as_ref()),
            );
            if !picking {
                this.hovered = None;
                cx.notify();
            }
        });
    }

    fn last_message_id(&self) -> Option<String> {
        self.rows.iter().rev().find_map(|r| match r {
            Row::Message { id, .. } => Some(id.clone()),
            _ => None,
        })
    }

    /// Development commands (debug builds; see devtools.rs).
    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match name {
            "attach" => self.add_paths(vec![std::path::PathBuf::from(arg)], cx),
            "paste" => {
                self.paste_files(cx);
            }
            "submit" => {
                let text = self.composer.read(cx).value().to_string();
                self.submit(&text, cx);
                self.composer
                    .update(cx, |s, cx| s.set_value("", window, cx));
            }
            "emoji-picker" => self.open_picker(PickerTarget::Composer, window, cx),
            // `composer-set <text>`: puts the text in the composer to look at
            // it (`\n` a new line); `composer-set` alone empties it. Nothing is
            // sent, and the saved draft is not touched: text typed with keys
            // afterwards is saved as usual, so clear that with keys too.
            "composer-set" => {
                let text = arg.replace("\\n", "\n");
                self.composer.update(cx, |s, cx| {
                    set_text_at_end(s, text, window, cx);
                    s.focus(window, cx);
                });
            }
            "react-picker" => {
                if let Some(id) = self.last_message_id() {
                    self.open_picker(PickerTarget::React(id), window, cx);
                }
            }
            "emoji-search" => {
                if let Some((picker, _, _)) = &self.picker {
                    let q = arg.to_owned();
                    picker.update(cx, |p, cx| p.set_query(&q, window, cx));
                }
            }
            "emoji-pick" => {
                if let Some(pick) = self
                    .picker
                    .as_ref()
                    .and_then(|(p, _, _)| p.read(cx).first())
                {
                    self.on_pick(pick, window, cx);
                }
            }
            // lane msgx: `reply-last [off]` replies to the last message
            // (MessageReplyPreview; `off`: without the mention)
            "reply-last" => {
                if let Some(id) = self.last_message_id() {
                    let quiet = arg.trim() == "off";
                    if quiet == crate::ui::messages::reply_preview::mention(&id, cx) {
                        crate::ui::messages::reply_preview::toggle(&id, cx);
                    }
                    self.reply_to = Some(id);
                    self.composer.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                }
            }
            "hover-last" => {
                self.hovered = self.last_message_id();
                cx.notify();
            }
            // (G-043) `history-fail initial|older`: as if that page had failed
            "history-fail" => {
                if let Some(c) = &self.channel {
                    use crate::ui::messages::load_failure::{Side, set};
                    set(
                        c,
                        if arg.trim() == "older" {
                            Side::Older
                        } else {
                            Side::Initial
                        },
                    );
                    cx.notify();
                }
            }
            // `hover <n>`: the n-th message from the end (1 = last)
            "hover" => {
                let n: usize = arg.trim().parse().unwrap_or(1).max(1);
                self.hovered = self
                    .rows
                    .iter()
                    .rev()
                    .filter_map(|r| match r {
                        Row::Message { id, .. } => Some(id.clone()),
                        _ => None,
                    })
                    .nth(n - 1);
                cx.notify();
            }
            // (lane chatfx) `chat-key <combo> [<combo>…]`: synthetic keystrokes into
            // the focused element ("up", "escape", "r", "ctrl-v", "shift-delete");
            // `focus-chat` / `focus-composer` set where they go (lane parity's
            // `key` takes one keystroke)
            "chat-key" => {
                // every chat view gets the command: the one showing the open
                // channel takes it, once
                static LAST: std::sync::Mutex<Option<(String, std::time::Instant)>> =
                    std::sync::Mutex::new(None);
                let current = self.state.read(cx).current_channel();
                if current.is_none() || self.channel != current {
                    return;
                }
                {
                    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
                    if last
                        .as_ref()
                        .is_some_and(|(a, at)| a == arg && at.elapsed().as_millis() < 500)
                    {
                        return;
                    }
                    *last = Some((arg.to_owned(), std::time::Instant::now()));
                }
                log::warn!("dev chat-key {arg}");
                // after this update: the keystroke comes back into this view
                let (chat_focus, composer) = (self.chat_focus.clone(), self.composer.clone());
                let combos: Vec<String> = arg.split_whitespace().map(str::to_owned).collect();
                window.defer(cx, move |window, cx| {
                    for combo in &combos {
                        match combo.as_str() {
                            "focus-chat" => chat_focus.focus(window, cx),
                            "focus-composer" => composer.update(cx, |s, cx| s.focus(window, cx)),
                            _ => match gpui::Keystroke::parse_with_os(combo, cx.platform_info().os)
                            {
                                Ok(ks) => {
                                    window.dispatch_keystroke(ks, cx);
                                }
                                Err(e) => log::warn!("dev key {combo}: {e}"),
                            },
                        }
                    }
                });
            }
            // (lane chatfx) `edit-last`: the inline editor on my last message
            "edit-last" => {
                let Some(channel) = self.channel.clone() else {
                    return;
                };
                let found = {
                    let s = self.state.read(cx);
                    let me = s.store.me.clone().unwrap_or_default();
                    s.store.messages.get(&channel).and_then(|l| {
                        l.by_id
                            .values()
                            .filter(|m| m.author == me)
                            .max_by(|a, b| a.id.cmp(&b.id))
                            .map(|m| (m.id.clone(), m.content.clone().unwrap_or_default()))
                    })
                };
                if let Some((id, text)) = found {
                    self.start_edit(id, text, window, cx);
                }
            }
            "focus-composer" => self.composer.update(cx, |s, cx| s.focus(window, cx)),
            "type" => {
                let text = arg.to_owned();
                self.composer
                    .update(cx, |s, cx| set_text_at_end(s, text, window, cx));
            }
            "members-toggle" => {
                let shown = members_shown(cx);
                cx.set_global(MembersShown(!shown));
                cx.notify();
            }
            "view-last-image" => {
                let found = {
                    let s = self.state.read(cx);
                    let channel = self.channel.clone().unwrap_or_default();
                    s.store.messages.get(&channel).and_then(|l| {
                        l.by_id.values().rev().find_map(|m| {
                            m.attachments
                                .as_ref()?
                                .iter()
                                .find(|f| f.content_type.starts_with("image/"))
                                .and_then(|f| viewer_for(s, f, &channel))
                        })
                    })
                };
                if let Some(v) = found {
                    self.open_viewer(v, window, cx);
                }
            }
            "close-overlays" => {
                self.picker = None;
                self.viewer = None;
                cx.notify();
            }
            // (lane chatfx) `save-data on|off`
            "save-data" => {
                super::embeds::set_save_data(arg.trim() == "on", cx);
                cx.notify();
            }
            // (lane chatfx) a local copy of the last message with sample
            // embeds and a masked link, to look at the embed cards; nothing
            // is sent
            // `fake-embeds players`: a video and a song of other sites instead
            "fake-embeds" => {
                let Some(channel) = self.channel.clone() else {
                    return;
                };
                let files = self
                    .state
                    .read(cx)
                    .config
                    .as_ref()
                    .and_then(|c| c.files_url())
                    .map(|u| u.to_string())
                    .unwrap_or_default();
                let players = serde_json::json!([
                    { "type": "Website", "url": "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "site_name": "YouTube",
                      "title": "Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film",
                      "special": { "type": "YouTube", "id": "aqz-KE-bpKQ", "creator_name": "Blender" },
                      "image": { "url": "https://i.ytimg.com/vi/aqz-KE-bpKQ/maxresdefault.jpg", "width": 1280, "height": 720, "size": "Large" },
                      "video": { "url": "https://www.youtube.com/embed/aqz-KE-bpKQ", "width": 1280, "height": 720 } },
                    { "type": "Website", "url": "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT", "site_name": "Spotify",
                      "title": "Never Gonna Give You Up", "description": "Rick Astley",
                      "image": { "url": "https://i.scdn.co/image/ab67616d00001e02baf89eb11ec7c657805d2da0", "width": 300, "height": 300, "size": "Preview" },
                      "special": { "type": "Spotify", "content_type": "track", "id": "4cOdK2wGLETKBW3PvgPWqT" } },
                    { "type": "Website", "url": "https://open.spotify.com/album/4LH4d3cOWNNsVw41Gqt2kv", "site_name": "Spotify",
                      "title": "The Dark Side of the Moon", "description": "Pink Floyd",
                      "special": { "type": "Spotify", "content_type": "album", "id": "4LH4d3cOWNNsVw41Gqt2kv" } }
                ]);
                let embeds = serde_json::json!([
                    { "type": "Website", "url": "https://example.com/article", "site_name": "Example", "title": "A website card",
                      "description": "The words of a link preview, as the site wrote them.", "colour": "#5865F2",
                      "image": { "url": format!("{files}/missing"), "width": 640, "height": 360, "size": "Large" } },
                    { "type": "Text", "title": "A bot card :smile:", "url": "https://example.com/bot",
                      "description": "**Bold** words and a [masked link](https://example.com/real).", "colour": "#E91E63",
                      "author": { "name": "Bot author" },
                      "fields": [ { "name": "One", "value": "1", "inline": true }, { "name": "Two", "value": "2", "inline": true },
                                  { "name": "Wide", "value": "a field of its own" } ],
                      "footer": { "text": "Footer" } },
                    { "type": "Text", "title": "بطاقة بالعربية", "description": "وصف قصير للبطاقة." },
                    { "type": "Image", "url": "https://media.tenor.com/abc/x.gif", "width": 300, "height": 200, "size": "Large" }
                ]);
                let embeds: Option<Vec<v0::Embed>> =
                    serde_json::from_value(if arg.trim() == "players" {
                        players
                    } else {
                        embeds
                    })
                    .ok();
                self.state.update(cx, |s, cx| {
                    let Some(list) = s.store.messages.get_mut(&channel) else {
                        return;
                    };
                    let Some(mut m) = list.by_id.values().next_back().cloned() else {
                        return;
                    };
                    let mut id: Vec<char> = m.id.chars().collect();
                    if let Some(last) = id.last_mut() {
                        *last = 'Z';
                    }
                    m.id = id.into_iter().collect();
                    m.content =
                        Some("[click here](https://example.com/real) and https://zrzur.com".into());
                    m.attachments = None;
                    m.embeds = embeds;
                    list.insert(m);
                    cx.notify();
                });
                self.rebuild(cx);
            }
            _ => {}
        }
    }

    /// `setEditingMessage(message)`: the message's text in its own editor,
    /// focused; the composer keeps its draft.
    fn start_edit(
        &mut self,
        id: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ed = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 12)
                .submit_on_enter(true)
                .spell_checker(super::spellcheck::checker())
        });
        ed.update(cx, |s, cx| {
            set_text_at_end(s, text, window, cx);
            s.focus(window, cx);
        });
        crate::ui::messages::composer_emoji::sync(&ed, &self.state, self.channel.as_deref(), cx);
        let sub = cx.subscribe_in(&ed, window, |this, ed, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.save_edit(window, cx);
            }
            if let InputEvent::Change = ev {
                crate::ui::messages::composer_emoji::sync(
                    ed,
                    &this.state,
                    this.channel.as_deref(),
                    cx,
                );
            }
        });
        self.editing = Some(id);
        self.edit_box = Some((ed, sub));
        cx.notify();
    }

    /// `CHAT_CANCEL_EDITING`: back to the message box.
    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.edit_box = None;
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// `saveMessage`: the same text closes; empty text asks to delete it.
    fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(channel), Some(id), Some((ed, _))) = (
            self.channel.clone(),
            self.editing.clone(),
            self.edit_box.as_ref(),
        ) else {
            return;
        };
        let text = ed.read(cx).value().trim().to_owned();
        if text.is_empty() {
            crate::ui::modals::message::open_delete_message(window, cx, &self.state, &channel, &id);
            return;
        }
        let same = self
            .state
            .read(cx)
            .store
            .messages
            .get(&channel)
            .and_then(|l| l.by_id.get(&id))
            .and_then(|m| m.content.clone())
            .as_deref()
            == Some(text.as_str());
        if !same {
            self.state
                .update(cx, |s, cx| s.edit_message(&channel, &id, &text, cx));
        }
        self.cancel_edit(window, cx);
    }

    /// `EditMessage`: the editor (`EditorBox`: surface-container-highest,
    /// radius 8, padding 8) and "Escape to cancel · Enter to save".
    fn edit_element(
        &self,
        ed: &Entity<TextareaState>,
        p: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let bg = crate::ui::frame::mix(
            crate::ui::frame::tok::fg_muted(),
            crate::ui::frame::tok::bg_frame(),
            0.15,
        );
        let help = tf("Escape to <0>cancel</0> · Enter to <1>save</1>", &[]);
        // the two tagged words are links (`Action`: 600, primary colour)
        let mut parts: Vec<AnyElement> = Vec::new();
        let mut rest: &str = &help;
        while let Some(open) = rest.find('<') {
            let Some(close_tag) = rest[open..].find('>').map(|i| open + i) else {
                break;
            };
            let tag = &rest[open + 1..close_tag];
            let end_marker = format!("</{tag}>");
            let Some(end) = rest[close_tag..].find(&end_marker).map(|i| close_tag + i) else {
                break;
            };
            // the spaces between the pieces become the row's gap
            if !rest[..open].trim().is_empty() {
                parts.push(
                    div()
                        .child(rest[..open].trim().to_owned())
                        .into_any_element(),
                );
            }
            let word = rest[close_tag + 1..end].trim().to_owned();
            let save = tag == "1";
            parts.push(
                div()
                    .id(SharedString::from(format!("edit-action-{tag}")))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent_text)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if save {
                            this.save_edit(window, cx)
                        } else {
                            this.cancel_edit(window, cx)
                        }
                    }))
                    .child(word)
                    .into_any_element(),
            );
            rest = &rest[end + end_marker.len()..];
        }
        if !rest.trim().is_empty() {
            parts.push(div().child(rest.trim().to_owned()).into_any_element());
        }
        v_flex()
            .w_full()
            .gap(px(4.))
            .child(
                div()
                    .id("edit-box")
                    .w_full()
                    .min_w_0()
                    .bg(bg)
                    .rounded(px(8.))
                    .p(px(8.))
                    .text_size(px(16.))
                    .line_height(px(22.4))
                    .text_color(p.fg_primary)
                    .capture_action(cx.listener(
                        |this, _: &gpui_component::input::Escape, window, cx| {
                            cx.stop_propagation();
                            this.cancel_edit(window, cx);
                        },
                    ))
                    .child(
                        Textarea::new(ed)
                            .token(crate::ui::messages::composer_emoji::render)
                            .appearance(false)
                            .text_size(px(16.))
                            .line_height(px(22.4)),
                    ),
            )
            .child(
                crate::ui::kit::hrow()
                    .flex_wrap()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.fg_secondary)
                    .children(parts),
            )
            .into_any_element()
    }

    /// lane msgx: the channel this view shows (the voice recorder sends here)
    pub(crate) fn channel_id(&self) -> Option<&str> {
        self.channel.as_deref()
    }

    /// `sendVoice` (Composition.tsx): the voice note goes out with the
    /// draft text, the files already attached and the reply, then the
    /// message box is emptied.
    pub(crate) fn send_voice(
        &mut self,
        file: crate::state::OutgoingFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.composer.read(cx).value().to_string();
        self.submit_with(&text, vec![file], cx);
        self.composer
            .update(cx, |s, cx| s.set_value("", window, cx));
    }

    fn submit(&mut self, text: &str, cx: &mut Context<Self>) {
        self.submit_with(text, Vec::new(), cx)
    }

    fn submit_with(
        &mut self,
        text: &str,
        extra: Vec<crate::state::OutgoingFile>,
        cx: &mut Context<Self>,
    ) {
        let Some(channel) = self.channel.clone() else {
            return;
        };
        let mut files: Vec<_> = std::mem::take(&mut self.files)
            .into_iter()
            .map(|f| f.file)
            .collect();
        files.extend(extra);
        if text.trim().is_empty() && files.is_empty() {
            return;
        }
        // (lane motion) the send arrow flies off (micro.ts flySend)
        crate::ui::kit::presence::bump_send();
        self.file_error = None;
        let replies = self
            .reply_to
            .take()
            .map(|id| {
                let mention = crate::ui::messages::reply_preview::mention(&id, cx);
                vec![(id, mention)]
            })
            .unwrap_or_default();
        // "Send silently" is for the next message only (the draft's flag)
        let text = if draft_silent(&channel) && !crate::ui::message_extras::typed_silent(text) {
            format!("@silent {text}")
        } else {
            text.to_owned()
        };
        crate::logic::stores()
            .lock()
            .update("draft", |st| st.draft.clear_draft(&channel));
        self.state.update(cx, |s, cx| {
            s.send_with_files(&channel, &text, replies, files, cx)
        });
        self.list.scroll_to_end();
        cx.notify();
    }

    /// Rebuilds the row list and tells the list what changed, row by row
    /// (messages/list_diff.rs), so it keeps the place being read and the
    /// heights it measured: rows added or removed anywhere are spliced, rows
    /// whose content changed are measured again, the rest stay as they were.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let new_rows = self.build_rows(cx);
        let old_keys: Vec<String> = self.rows.iter().map(Row::key).collect();
        let new_keys: Vec<String> = new_rows.iter().map(Row::key).collect();
        let new_sigs: HashMap<String, u64> = new_rows
            .iter()
            .map(|r| (r.key(), self.row_sig(r, cx)))
            .collect();

        match (
            old_keys.is_empty(),
            crate::ui::messages::list_diff::diff(&old_keys, &new_keys),
        ) {
            (false, Some(ops)) => {
                for op in ops.iter().rev() {
                    self.list.splice(op.at..op.at + op.remove, op.insert);
                }
                // rows that stayed but show something else (an edit, a
                // reaction, a bot's new card): measured again where they are
                for (ix, key) in new_keys.iter().enumerate() {
                    if let (Some(before), Some(now)) = (self.row_sigs.get(key), new_sigs.get(key))
                        && before != now
                    {
                        self.list.remeasure_items(ix..ix + 1);
                    }
                }
            }
            _ => self.list.reset(new_rows.len()),
        }
        self.rows = new_rows;
        self.row_sigs = new_sigs;
        // (scrolling) back in a channel: the place it was left at
        if !self.rows.is_empty()
            && let Some((key, offset)) = self.place_pending.take()
            && let Some(ix) = new_keys.iter().position(|k| *k == key)
        {
            self.list.scroll_to(gpui::ListOffset {
                item_ix: ix,
                offset_in_item: offset,
            });
        }
        // (lane routes) a waiting jump scrolls to its row (ui/jump.rs)
        if let Some(ch) = self.channel.clone() {
            crate::ui::jump::after_rebuild(&ch, &new_keys, &self.list, cx);
        }
        cx.notify();
    }

    /// (scrolling) Remembers where `channel` is being read: the row at the
    /// top of the view and the offset into it; at the newest message nothing
    /// is kept, so it opens at the newest again.
    fn keep_place(&mut self, channel: &str) {
        let top = self.list.logical_scroll_top();
        let at_end = self.list.is_following_tail() || self.list.is_scrolled_to_end() == Some(true);
        match self.rows.get(top.item_ix).filter(|_| !at_end) {
            Some(row) => {
                self.places
                    .insert(channel.to_owned(), (row.key(), top.offset_in_item));
            }
            None => {
                self.places.remove(channel);
            }
        }
    }

    /// What a row shows that can change its height: a message's text, edit,
    /// reactions, files, cards and whether it starts a group.
    fn row_sig(&self, row: &Row, cx: &Context<Self>) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        if let Row::Interaction(key) = row {
            let ch = self.channel.as_deref().unwrap_or_default();
            crate::ui::interactions::timeline_entries(ch, cx)
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, sig)| *sig)
                .hash(&mut h);
        }
        if let Row::Message { id, head } = row {
            head.hash(&mut h);
            let s = self.state.read(cx);
            if let Some(m) = self
                .channel
                .as_ref()
                .and_then(|c| s.store.messages.get(c))
                .and_then(|l| l.by_id.get(id))
            {
                m.content.hash(&mut h);
                format!("{:?}", m.edited).hash(&mut h);
                // order-free: the reactions map may iterate in any order
                let reactions = m.reactions.iter().fold(0u64, |acc, (emoji, users)| {
                    let mut e = std::collections::hash_map::DefaultHasher::new();
                    (emoji, users.len()).hash(&mut e);
                    acc.wrapping_add(e.finish())
                });
                reactions.hash(&mut h);
                m.attachments.as_ref().map(Vec::len).hash(&mut h);
                m.embeds.as_ref().map(Vec::len).hash(&mut h);
            }
        }
        h.finish()
    }

    fn build_rows(&mut self, cx: &mut Context<Self>) -> Vec<Row> {
        let unread_mark = self
            .channel
            .as_deref()
            .and_then(|c| crate::ui::messages::bars::last_read_mark(c, cx));
        let mut unread_placed = false;
        let s = self.state.read(cx);
        let Some(channel) = &self.channel else {
            return vec![];
        };
        let mut rows = Vec::new();
        let Some(list) = s.store.messages.get(channel) else {
            return rows;
        };
        if list.reached_start {
            rows.push(Row::Start);
        }
        let mut prev: Option<&v0::Message> = None;
        for m in list.by_id.values() {
            let new_day = prev.is_none_or(|p| !time::same_day(&p.id, &m.id));
            if new_day && (prev.is_some() || list.reached_start) {
                rows.push(Row::Day(m.id.clone()));
            }
            // the "New" line: never as the first row
            let unread_here = !unread_placed
                && prev.is_some()
                && unread_mark
                    .as_deref()
                    .is_some_and(|mark| m.id.as_str() > mark);
            if unread_here {
                unread_placed = true;
                rows.push(Row::Unread(m.id.clone()));
            }
            let head = match prev {
                None => true,
                Some(_) if unread_here => true,
                Some(p) => {
                    new_day
                        || p.author != m.author
                        || p.system.is_some()
                        || m.system.is_some()
                        || m.replies.as_ref().is_some_and(|r| !r.is_empty())
                        || p.masquerade != m.masquerade
                        || (time::ulid_ms(&m.id) - time::ulid_ms(&p.id)) > GROUP_MINUTES * 60_000
                }
            };
            rows.push(Row::Message {
                id: m.id.clone(),
                head,
            });
            prev = Some(m);
        }
        // what is on its way stands as it will once it is sent: under one's own
        // last message without the picture and the name again
        let me = s.store.me.as_deref().unwrap_or_default();
        let mut follows = prev.is_some_and(|m| {
            m.author == me
                && m.system.is_none()
                && m.masquerade.is_none()
                && time::ulid_ms(&m.id) + GROUP_MINUTES * 60_000
                    > chrono::Utc::now().timestamp_millis()
        });
        for p in s.pending_in(channel) {
            let head = !follows || !p.replies.is_empty();
            rows.push(Row::Pending(p.nonce.clone(), head));
            follows = true;
        }
        // the web's `pendingMessages` slot: at the end of the timeline, so
        // only while the newest messages are held
        if list.at_end {
            for (key, _) in crate::ui::interactions::timeline_entries(channel, cx) {
                rows.push(Row::Interaction(key));
            }
        }
        // forget parses of messages that are gone
        let keep: std::collections::HashSet<&String> = list.by_id.keys().collect();
        self.parsed.retain(|k, _| keep.contains(k));
        // and the text-file previews (up to 100 000 characters each) of
        // files no longer in the list: another channel's were all kept
        let files: std::collections::HashSet<&str> = list
            .by_id
            .values()
            .flat_map(|m| m.attachments.iter().flatten())
            .map(|f| f.id.as_str())
            .collect();
        self.previews.retain(|k, _| files.contains(k.as_str()));
        self.previews_open.retain(|k| files.contains(k.as_str()));
        rows
    }

    fn doc_for(&mut self, id: &str, content: &str) -> &Document {
        let stale = self.parsed.get(id).is_none_or(|(text, _)| text != content);
        if stale {
            self.parsed.insert(
                id.to_owned(),
                (content.to_owned(), zrzur_markdown::parse(content)),
            );
        }
        &self.parsed[id].1
    }

    fn render_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let Some(row) = self.rows.get(ix).cloned() else {
            return div().into_any_element();
        };
        let last = ix + 1 == self.rows.len();
        let el = match row {
            Row::Start => self.render_start(&p, cx),
            Row::Day(id) => message_divider(&time::day_label(&id), &p),
            Row::Unread(id) => unread_divider(&id, &p),
            // blocked / ignored runs fold into one row (messages/folds.rs)
            Row::Message { id, head } => {
                use crate::ui::messages::folds::{Fold, fold};
                let ch = self.channel.clone().unwrap_or_default();
                match fold(&self.state, &ch, &id, &self.list, &p, cx) {
                    Fold::Message => {
                        let el = self.render_message(&id, head, &p, window, cx);
                        let el = crate::ui::kit::presence::jump_flash(
                            el,
                            &id,
                            p.accent,
                            crate::ui::kit::rtl(),
                        );
                        let el = crate::ui::kit::presence::leaving(el, &id, cx);
                        crate::ui::kit::presence::arrival_enter(el, &id, cx)
                    }
                    Fold::Hide => div().into_any_element(),
                    Fold::Row(el) => el,
                    Fold::Above(el) => v_flex()
                        .child(el)
                        .child(self.render_message(&id, true, &p, window, cx))
                        .into_any_element(),
                }
            }
            Row::Pending(nonce, head) => self.render_pending(&nonce, head, &p, cx),
            Row::Interaction(key) => {
                let ch = self.channel.clone().unwrap_or_default();
                crate::ui::interactions::timeline_row(&self.state, &ch, &key, &mut self.docs, cx)
                    .unwrap_or_else(|| div().into_any_element())
            }
        };
        // `main` pads the list 12 px on each side; the list ends 26 px
        // above the composer (the typing line's room)
        div()
            .w_full()
            .px(px(12.))
            .when(last, |d| d.pb(px(26.)))
            .child(el)
            .into_any_element()
    }

    /// `ConversationStart.tsx`: the channel's name and the first line.
    fn render_start(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let channel = self.channel.clone().unwrap_or_default();
        let saved = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::SavedMessages { .. })
        );
        let name = channel_name(s, &channel);
        v_flex()
            .mt(px(48.))
            .mx(px(16.))
            .mb(px(24.))
            .gap(px(8.))
            .when(!saved, |d| {
                d.child(
                    div()
                        .text_size(px(28.))
                        .line_height(px(36.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_primary)
                        .child(name),
                )
            })
            // a post begins with its tags, then its first message
            .child(crate::ui::forum::post_tags(s, &channel).unwrap_or_else(|| {
                div()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .text_color(p.fg_secondary)
                    .child(if saved {
                        t("This is the start of your notes.").into_owned()
                    } else {
                        t("This is the start of your conversation.").into_owned()
                    })
                    .into_any_element()
            }))
            .into_any_element()
    }

    fn render_message(
        &mut self,
        id: &str,
        head: bool,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // the content column's widest: text, files, cards and components
        // (the web has no cap for text; its cards stop at 420 / 520)
        const MESSAGE_MAX_W: f32 = 800.;
        let state = self.state.clone();
        let channel = self.channel.clone().unwrap_or_default();
        let content = {
            let s = state.read(cx);
            s.store
                .messages
                .get(&channel)
                .and_then(|l| l.by_id.get(id))
                .map(|m| m.content.clone().unwrap_or_default())
        };
        let Some(content) = content else {
            return div().into_any_element();
        };
        // parse first (needs &mut self), then read the store
        self.doc_for(id, &content);

        // text files to fetch for their preview
        let wanted: Vec<(String, String)> = {
            let s = state.read(cx);
            s.store
                .messages
                .get(&channel)
                .and_then(|l| l.by_id.get(id))
                .and_then(|m| m.attachments.clone())
                .unwrap_or_default()
                .iter()
                .filter(|f| {
                    matches!(f.metadata, v0::Metadata::Text) && f.size <= AUTO_LOAD_MAX_BYTES
                })
                .filter(|f| !self.previews.contains_key(&f.id))
                .filter_map(|f| {
                    file_url(s, f)
                        .map(|u| (f.id.clone(), format!("{u}/{}", urlencode(&f.filename))))
                })
                .collect()
        };
        for (fid, url) in wanted {
            self.load_preview(fid, url, cx);
        }
        // PollCard (poll.rs): needs `&mut App`, so before the store is read
        let poll = crate::ui::poll::render(&self.state, &channel, id, cx);
        // invite links: the text stays, a card under it for each (invite_card.rs)
        let invites = crate::ui::invite_card::cards(&self.state, &content, window, cx);
        // voice rooms the message names: a card with Join for each (voice_room_card.rs)
        let rooms = crate::ui::voice_room_card::cards(&self.state, &content, id, cx);
        // a gift link: its card in place of the text (gift_card.rs)
        let gift = crate::ui::gift_card::code_in_message(&content)
            .map(|code| crate::ui::gift_card::render(&self.state, &code, window, cx))
            // a bot link alone: its bot card (messages/bot_invite.rs)
            .or_else(|| {
                crate::ui::messages::bot_invite::message_bot_link(&content).map(|(bot, perms)| {
                    crate::ui::messages::bot_invite::render(&self.state, &bot, perms, window, cx)
                })
            })
            // (fixP) an event link alone: its event card (`EventLinkCard`), not the website's preview
            .or_else(|| match crate::ui::own_links::message_link(&content) {
                Some(crate::ui::own_links::OwnLink::Event(link)) => Some(
                    crate::ui::pages::event_links::event_link_card(&self.state, &link, cx),
                ),
                _ => None,
            })
            // a link to an activity alone: its card says it all (activity/invite.rs)
            .or_else(|| {
                let m = state.read(cx).store.messages.get(&channel)?.by_id.get(id)?;
                crate::ui::activity::invite_card(&self.state, m, p, cx)
                    .or_else(|| crate::ui::room_apps::link_card::of(&self.state, m, p, cx))
            });

        let s = state.read(cx);
        let Some(m) = s.store.messages.get(&channel).and_then(|l| l.by_id.get(id)) else {
            return div().into_any_element();
        };
        let server = s.current_server().map(str::to_owned);
        let me = s.store.me.clone().unwrap_or_default();
        let rtl = super::is_rtl();
        // (security M1) readable text from a person in a chat known to be
        // encrypted: said beside the time, and never folded into the message
        // above it
        let plain_in_encrypted = m.e2ee.is_none()
            && m.system.is_none()
            && m.webhook.is_none()
            && zrzur_core::known_encrypted::has(&channel)
            && !s
                .store
                .user(&m.author)
                .is_some_and(|u| u.bot.is_some() || u.official);
        let head = head || plain_in_encrypted;

        // SystemMessageIcon + SystemMessage / RaidAlert / PollEnded (messages/system.rs)
        if m.system.is_some()
            && let Some(row) = crate::ui::messages::system::row(&state, &channel, id, p, cx)
        {
            return row;
        }
        if let Some(system) = &m.system {
            return crate::ui::kit::hrow()
                .py(px(2.))
                .gap(px(8.))
                .text_size(px(14.))
                .text_color(p.fg_muted)
                .child(
                    div()
                        .w(px(60.))
                        .flex()
                        .justify_center()
                        .child(Icon::new(L::ArrowRight).size(px(16.))),
                )
                .child(system_text(s, system, server.as_deref()))
                .child(div().text_size(px(12.)).child(calendar_time(&m.id)))
                .into_any_element();
        }

        // `Message.username`: masquerade, then the webhook, then the person
        let name = crate::ui::people::message_name(&s.store, m, server.as_deref());
        let name_color = server
            .as_deref()
            .and_then(|sv| role_colour(s, sv, &m.author))
            .unwrap_or(p.fg_primary);
        // a gradient role colour runs across the name (`ColouredText`)
        let role_inks = server
            .as_deref()
            .map(|sv| crate::ui::panels::role_inks(s, sv, &m.author))
            .unwrap_or_default();
        // `Message.avatarURL`: masquerade (through the proxy), webhook, person
        let picture = super::avatar::message_avatar(s, m, server.as_deref());
        let doc = &self.parsed[id].1;
        let ctx = Ctx {
            store: &s.store,
            server: server.as_deref(),
            p,
            key: id,
        };
        // `isOnlyGIF()`: a message that is one GIF or media link shows only it
        let only_media = super::embeds::is_only_media(&content, m.embeds.as_deref());
        // (Maher 2026-12-18) one direction for the whole message: its text,
        // files, cards and bot components start on the interface's side
        let msg_rtl = super::embeds::message_rtl(rtl);
        // (Maher 2026-12-31) a card with a width of its own (poll, event, invite,
        // gift …) stands on the message's start side, not always on the left
        let at_start = |card: AnyElement| {
            div()
                .w_full()
                .min_w_0()
                .flex()
                .when(msg_rtl, |d| d.justify_end())
                .child(card)
                .into_any_element()
        };
        let body = if gift.is_some() {
            gift.map(at_start)
        } else if content.is_empty() || only_media {
            None
        } else {
            // every paragraph, list and quote starts on the message's side
            // (letterless ones read in its direction too)
            Some(markdown::with_start_side(msg_rtl, || {
                markdown::with_block_dir(msg_rtl, || markdown::render(&ctx, doc))
            }))
        };
        // (lane e2ee) `EncryptedPlaceholder`: an encrypted message this device has not read (yet)
        let body = if body.is_none() && content.is_empty() && m.e2ee.is_some() {
            Some(crate::e2ee::placeholder(id, cx))
        } else {
            body
        };
        // `EditMessage` in place of the text while this message is edited
        let body = match (&self.editing, &self.edit_box) {
            (Some(e), Some((ed, _))) if e == id => Some(self.edit_element(ed, p, cx)),
            _ => body,
        };

        let mine = m.author == me;
        let can_manage = can(&s.store, &channel, Permission::ManageMessages);
        let can_react = can(&s.store, &channel, Permission::React);
        let edited = m.edited.is_some();
        let mentioned = s.store.mentioned(m);
        // the message with the keys (messageKeys.ts focus): a ring, and
        // its toolbar as on hover
        let key_focused =
            self.focused_msg.as_deref() == Some(id) && self.chat_focus.is_focused(window);
        let hovered = self.hovered.as_deref() == Some(id) || key_focused;
        // "New to Zrzur": an account made in the last day (Message.tsx)
        let new_user = m.masquerade.is_none()
            && m.webhook.is_none()
            && (chrono::Utc::now().timestamp_millis() - time::ulid_ms(&m.author)) < 24 * 3_600_000;
        // "New to the server": a member who joined in the last day
        let new_member = !new_user
            && m.masquerade.is_none()
            && m.webhook.is_none()
            && !m.user.as_ref().is_some_and(|u| u.bot.is_some())
            && server
                .as_deref()
                .and_then(|sv| s.store.member(sv, &m.author))
                .is_some_and(|member| {
                    chrono::Utc::now().timestamp_millis()
                        - (member.joined_at.to_unix_timestamp_ms() as i64)
                        < 24 * 3_600_000
                });
        // Message.tsx, one mark beside a person's name: sent without a
        // notification, or (for whoever may give timeouts) in a timeout now
        let person = m.masquerade.is_none()
            && m.webhook.is_none()
            && !m.user.as_ref().is_some_and(|u| u.bot.is_some());
        let silent = person && m.flags & zrzur_core::outbox::SILENT_FLAGS != 0;
        let timed_out = server
            .as_deref()
            .filter(|_| person && !silent)
            .and_then(|sv| {
                s.store
                    .member(sv, &m.author)
                    .and_then(|member| member.timeout)
                    .map(|until| (sv, until.to_unix_timestamp_ms() as i64))
            })
            .filter(|(sv, until)| {
                *until > chrono::Utc::now().timestamp_millis()
                    && crate::ui::menus::perm::server(s, sv, Permission::TimeoutMembers)
            })
            .map(|(_, until)| {
                time::timestamp(until / 1000, zrzur_markdown::TimestampStyle::ShortDateTime)
            });
        let actions = MessageActions {
            view: cx.weak_entity(),
            state: state.clone(),
            channel: channel.clone(),
            id: id.to_owned(),
            text: content.clone(),
            mine: zrzur_logic::text::editable::editable_by_me(mine, false, false),
            can_delete: mine || can_manage,
            can_react,
            // (G-044) MessageToolbar.tsx: not for official accounts, with
            // forwarding on, a message that has something to forward
            can_forward: !s.store.user(&m.author).is_some_and(|u| u.official)
                && s.config.as_ref().is_some_and(|c| c.feature("forwarding"))
                && m.system.is_none()
                && (!content.trim().is_empty()
                    || m.attachments.as_ref().is_some_and(|a| !a.is_empty())
                    || m.embeds.as_ref().is_some_and(|e| !e.is_empty())),
            // (lane features) no tooltips while the emoji picker is open
            quiet: self.picker.is_some(),
        };

        // MessageReply.tsx: the line above a reply
        let reply_line = m.replies.as_ref().and_then(|r| r.first()).map(|rid| {
            let replied = s
                .store
                .messages
                .get(&channel)
                .and_then(|l| l.by_id.get(rid));
            // `mention`: the reply pings its author ("@" before the name)
            let mention = m
                .mentions
                .as_ref()
                .zip(replied)
                .is_some_and(|(ms, r)| ms.contains(&r.author));
            let blocked = replied
                .and_then(|r| s.store.users.get(&r.author))
                .is_some_and(|u| u.relationship == v0::RelationshipStatus::Blocked);
            let strong = tokens::border_strong();
            // the elbow from the avatar column up to the reply
            let elbow = div()
                .flex_none()
                .self_end()
                .w(px(24.))
                .h(px(10.))
                .when(!rtl, |d| {
                    d.ml(px(29.)).mr(px(4.)).border_l(px(2.)).rounded_tl(px(6.))
                })
                .when(rtl, |d| {
                    d.mr(px(29.)).ml(px(4.)).border_r(px(2.)).rounded_tr(px(6.))
                })
                .border_t(px(2.))
                .border_color(strong);
            let line = crate::ui::kit::hrow()
                .h(px(20.))
                .overflow_hidden()
                .min_w_0()
                .gap(px(4.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(p.fg_secondary)
                .child(elbow)
                // (lane routes) a click jumps to the message replied to (ui/jump.rs)
                .id(SharedString::from(format!("reply-line:{}:{rid}", m.id)))
                .cursor_pointer()
                .on_click({
                    let (st, ch, to) = (self.state.clone(), channel.clone(), rid.clone());
                    move |_, _, cx| crate::ui::jump::jump_to(&st, &ch, &to, cx)
                });
            match replied {
                _ if blocked => line.child(t("Blocked user").into_owned()),
                None => line.child(t("Message not loaded, click to jump").into_owned()),
                Some(r) => {
                    // `Message.username` / `Message.avatarURL`: masquerade, webhook, person
                    let who = crate::ui::people::message_name(&s.store, r, server.as_deref());
                    let colour = server
                        .as_deref()
                        .and_then(|sv| role_colour(s, sv, &r.author));
                    let pic = super::avatar::message_avatar(s, r, server.as_deref());
                    // `renderReplyContent`: one line, at most 128 characters,
                    // drawn as simple markdown (markdown.rs `reply_line`)
                    let text = r.content.clone().unwrap_or_default();
                    let text_el = (!text.trim().is_empty()).then(|| {
                        let key = format!("{}>{rid}", m.id);
                        let ctx = crate::ui::markdown::Ctx {
                            store: &s.store,
                            server: server.as_deref(),
                            p,
                            key: &key,
                        };
                        crate::ui::markdown::reply_line(&ctx, &text)
                    });
                    let files = r.attachments.as_ref().filter(|a| !a.is_empty()).map(|a| {
                        crate::ui::kit::hrow()
                            .flex_none()
                            .gap(px(4.))
                            .italic()
                            .child(icons::filled("file", 16., p.fg_secondary))
                            .child(
                                if a.len() > 1 {
                                    t("Sent multiple attachments")
                                } else {
                                    t("Sent an attachment")
                                }
                                .into_owned(),
                            )
                    });
                    line.child(
                        crate::ui::kit::hrow()
                            .gap(px(4.))
                            .flex_none()
                            .child(avatar(pic, 14., p, None))
                            .child(crate::ui::profile::name_style::name_in_look(
                                if mention { format!("@{who}") } else { who },
                                crate::ui::profile::name_style::author_look(
                                    s,
                                    server.as_deref(),
                                    r,
                                ),
                                13.,
                                20.,
                                FontWeight::NORMAL,
                                colour.unwrap_or(p.fg_secondary),
                            )),
                    )
                    .child(
                        crate::ui::kit::hrow()
                            .min_w_0()
                            .gap(px(8.))
                            .children(files)
                            .when_some(text_el, |d, el| {
                                d.child(div().min_w_0().h(px(20.)).overflow_hidden().child(el))
                            }),
                    )
                }
            }
        });

        // (C6) `placedAttachments`: pictures a bot's gallery or section
        // already shows are not listed a second time
        let placed = crate::ui::interactions::components::placed_pictures(
            m.components.as_deref().unwrap_or_default(),
        );
        let covered = crate::ui::interactions::components::hidden_files(
            m.components.as_deref().unwrap_or_default(),
        );
        let is_spoiler = |f: &v0::File| is_spoiler(f) || covered.contains(&f.id);
        let attachments: Vec<v0::File> = m
            .attachments
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter(|f| !placed.contains(&f.id))
            .collect();
        // Zrzur Shield for pictures and videos (messages/shield.rs)
        let shield = crate::ui::messages::shield::shield_for(&self.state, &channel, &m.author, cx);
        let files: Vec<AnyElement> = attachments
            .iter()
            .enumerate()
            .filter_map(|(ix, f)| {
                let url = file_url(s, f)?;
                let original = format!("{url}/original");
                let (fa, file) = (actions.clone(), f.clone());
                let on_menu =
                    move |ev: &MouseDownEvent, window: &mut Window, cx: &mut gpui::App| {
                        cx.stop_propagation();
                        fa.open_menu(
                            Some(crate::ui::menus::message::MenuFile::Attachment(
                                file.clone(),
                            )),
                            ev.position,
                            window,
                            cx,
                        );
                    };
                Some(
                    div()
                        .flex_none()
                        .max_w_full()
                        .when(!msg_rtl, |d| d.self_start())
                        .when(msg_rtl, |d| d.self_end())
                        .flex()
                        .on_mouse_down(MouseButton::Right, on_menu)
                        .child(
                            if matches!(f.metadata, v0::Metadata::Image { .. })
                                || f.content_type.starts_with("image/")
                            {
                                let (w, h) = fit_message_media(&f.metadata);
                                let viewer = viewer_for(s, f, &channel);
                                let picture = div()
                                    .id(SharedString::from(format!("img:{id}:{ix}")))
                                    .flex_none()
                                    .w(px(w))
                                    .max_w_full()
                                    .aspect_ratio(w / h)
                                    .rounded(px(10.))
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(v) = viewer.clone() {
                                            this.open_viewer(v, window, cx);
                                        }
                                    }))
                                    .map(|d| {
                                        // Save data: the picture waits for a tap (`HeldMedia`)
                                        if super::embeds::holds(&f.id, cx) {
                                            let gif = f.content_type == "image/gif"
                                                || f.content_type == "image/apng";
                                            d.child(super::embeds::held_media(
                                                p,
                                                format!("held:{id}:{ix}"),
                                                f.id.clone(),
                                                gif,
                                                false,
                                                None,
                                                Some(f.size as u64),
                                            ))
                                        } else {
                                            let picture = img(SharedString::from(
                                                crate::image_cache::fit_shown(&url, w, h),
                                            ))
                                            .size_full()
                                            .rounded(px(10.))
                                            .object_fit(ObjectFit::Contain);
                                            d.child(crate::ui::kit::presence::image_in(
                                                picture, &url,
                                            ))
                                        }
                                    })
                                    .when(is_spoiler(f), |d| {
                                        d.relative().child(spoiler_cover(&f.id, "Image", cx))
                                    })
                                    .into_any_element();
                                crate::ui::messages::shield::shielded(
                                    &f.id, shield, w, h, picture, p, cx,
                                )
                            } else if let Some(player) =
                                crate::ui::messages::media::attachment(f, &url, p, cx)
                            {
                                // VoiceMessage / MediaPlayer (messages/media.rs), the video under the shield
                                if matches!(f.metadata, v0::Metadata::Video { .. }) {
                                    let (w, h) = fit_message_media(&f.metadata);
                                    let player = if is_spoiler(f) {
                                        div()
                                            .relative()
                                            .max_w_full()
                                            .child(player)
                                            .child(spoiler_cover(&f.id, "Video", cx))
                                            .into_any_element()
                                    } else {
                                        player
                                    };
                                    crate::ui::messages::shield::shielded(
                                        &f.id, shield, w, h, player, p, cx,
                                    )
                                } else {
                                    player
                                }
                            } else {
                                let text = matches!(f.metadata, v0::Metadata::Text);
                                let preview =
                                    text.then(|| self.previews.get(&f.id).cloned()).flatten();
                                let open = self.previews_open.contains(&f.id);
                                attachment_card(id, ix, f, original, text, preview, open, p, cx)
                            },
                        )
                        .into_any_element(),
                )
            })
            .collect();

        // (lane motion) a reaction removed live fades out (kit/pop.rs exit hold)
        let gone_chips: Vec<(String, (String, usize), f32)> = crate::ui::kit::pop::keep_leaving(
            &format!("react:{id}"),
            m.reactions
                .iter()
                .map(|(e, u)| (e.clone(), (e.clone(), u.len())))
                .collect(),
            180,
            window,
        );
        if !gone_chips.is_empty() {
            // rows are drawn by the list: redraw this view itself next frame
            let me_view = cx.entity();
            window.on_next_frame(move |_, cx| me_view.update(cx, |_, cx| cx.notify()));
        }
        let reactions = (!m.reactions.is_empty() || !gone_chips.is_empty()).then(|| {
            let chips = m.reactions.iter().map(|(emoji, users)| {
                let active = users.contains(&me);
                // a custom emoji shows its picture (`EmojiBox` img, 18 px)
                let custom = (emoji.len() == 26
                    && emoji.chars().all(|c| c.is_ascii_alphanumeric()))
                .then(|| markdown::custom_emoji_url(emoji))
                .flatten();
                let label: AnyElement = match custom {
                    Some(url) => img(SharedString::from(crate::image_cache::fit_shown(
                        &url, 18., 18.,
                    )))
                    .size(px(18.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                    None => crate::ui::emoji_box::unicode(emoji, 18.),
                };
                let chip_hover = p.fg_primary.opacity(0.12);
                let st = state.clone();
                let (ch, mid, em) = (channel.clone(), id.to_owned(), emoji.clone());
                let colour = if active {
                    p.accent_text
                } else {
                    p.fg_secondary
                };
                // Reactions.tsx `Chip`; its background eases on hover (120 ms)
                let (rest_bg, on_bg, on_border) = (
                    p.fg_primary.opacity(0.07),
                    p.fg_primary.opacity(0.10),
                    p.accent,
                );
                let chip_id = SharedString::from(format!("react:{id}:{emoji}"));
                // (lane pagesx) `RollingCount`: a new reaction rolls the number
                let count = crate::ui::pages::design_bits::rolling_count(
                    &format!("react:{id}:{emoji}"),
                    users.len() as u64,
                    13.,
                    18.,
                    colour,
                    cx,
                );
                // (lane motion) picking or dropping a reaction eases too (bg/border/colour 120 ease)
                let (rest_fg, on_fg) = (p.fg_secondary, p.accent_text);
                let sel_id = SharedString::from(format!("react-sel:{id}:{emoji}"));
                // (lane people) `peopleList`: who reacted, on hover
                let who: SharedString =
                    crate::ui::people::reacted(state.read(cx), users.iter()).into();
                // (lane motion) a chip that appears or changes live pops (kit/pop.rs)
                let (pop_group, pop_key, pop_value) =
                    (format!("react:{id}"), emoji.clone(), users.len() as u64);
                crate::ui::kit::pop::live_pop(
                    crate::ui::kit::presence::tweened(
                        sel_id,
                        if active { 1. } else { 0. },
                        120,
                        crate::ui::kit::presence::Curve::Ease,
                        move |at| {
                            crate::ui::kit::presence::hovered(
                                (gpui::ElementId::from(chip_id.clone()), "hover"),
                                120,
                                move |ht| {
                                    use crate::ui::kit::presence::lerp_color;
                                    crate::ui::kit::hrow()
                                        .id(chip_id)
                                        .h(px(28.))
                                        .gap(px(6.))
                                        // paddingInline 8px 10px
                                        .when(!crate::ui::is_rtl(), |d| d.pl(px(8.)).pr(px(10.)))
                                        .when(crate::ui::is_rtl(), |d| d.pr(px(8.)).pl(px(10.)))
                                        .rounded(px(8.))
                                        .border_1()
                                        .cursor_pointer()
                                        .text_color(lerp_color(rest_fg, on_fg, at))
                                        .bg(lerp_color(
                                            lerp_color(rest_bg, chip_hover, ht),
                                            on_bg,
                                            at,
                                        ))
                                        .border_color(lerp_color(
                                            on_border.opacity(0.),
                                            on_border,
                                            at,
                                        ))
                                        .on_click(move |_, _, cx| {
                                            st.update(cx, |s, cx| {
                                                s.toggle_reaction(&ch, &mid, &em, cx)
                                            })
                                        })
                                        .tooltip(crate::ui::kit::tooltip::tooltip(who.clone()))
                                        .child(
                                            div()
                                                .size(px(18.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(16.))
                                                .line_height(px(16.))
                                                .child(label),
                                        )
                                        .child(count)
                                        .into_any_element()
                                },
                            )
                            .into_any_element()
                        },
                    ),
                    &pop_group,
                    &pop_key,
                    pop_value,
                )
            });
            // the "add reaction" chip shows while the row is hovered
            let weak = cx.weak_entity();
            let rid = id.to_owned();
            let picker_open = self.picker.is_some();
            let add = (can_react && hovered).then(|| {
                crate::ui::kit::hrow()
                    .id(SharedString::from(format!("react-add:{id}")))
                    .group(SharedString::from(format!("react-add:{id}")))
                    .relative()
                    .h(px(28.))
                    .w(px(36.))
                    .justify_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .hover(|d| d.border_color(tokens::border_strong()))
                    .bg(p.fg_primary.opacity(0.07))
                    .cursor_pointer()
                    .when(!picker_open, |d| {
                        d.tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Add reaction").into_owned(),
                        ))
                    })
                    .on_click(move |_, window, cx| {
                        let rid = rid.clone();
                        weak.update(cx, |this, cx| {
                            this.toggle_picker(PickerTarget::React(rid), window, cx)
                        })
                        .ok();
                    })
                    .child(
                        div()
                            .mr(px(6.))
                            .child(icons::icon("smiley", 16., tokens::icon_muted())),
                    ) // (lane icons) Reactions.tsx Face: 16
                    .child(
                        div()
                            .absolute()
                            .top(px(3.))
                            .right(px(5.))
                            .child(icons::icon("plus", 9., tokens::icon_muted())),
                    )
            });
            // the chips that went: fade and drop 3 px (180 ms, accelerate), then reflow
            let ghosts = gone_chips.iter().map(|(_, (emoji, n), t)| {
                let custom = (emoji.len() == 26
                    && emoji.chars().all(|c| c.is_ascii_alphanumeric()))
                .then(|| markdown::custom_emoji_url(emoji))
                .flatten();
                let label: AnyElement = match custom {
                    Some(url) => img(SharedString::from(crate::image_cache::fit_shown(
                        &url, 18., 18.,
                    )))
                    .size(px(18.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                    None => crate::ui::emoji_box::unicode(emoji, 18.),
                };
                let e = crate::ui::kit::presence::Curve::Bezier(0.4, 0., 1., 1.).ease(*t);
                crate::ui::kit::hrow()
                    .h(px(28.))
                    .gap(px(6.))
                    .pl(px(8.))
                    .pr(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .bg(p.fg_primary.opacity(0.07))
                    .text_color(p.fg_secondary)
                    .opacity(1. - e)
                    .relative()
                    .top(px(3. * e))
                    .child(
                        div()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(16.))
                            .line_height(px(16.))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .child(n.to_string()),
                    )
                    .into_any_element()
            });
            crate::ui::kit::hrow()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .mt(px(4.))
                .children(chips)
                .children(ghosts)
                .children(add)
        });

        let calendar = calendar_time(&m.id);
        let time_short = time::short_time(&m.id);
        // the full date and time on hover (Discord parity)
        let full_time = time::timestamp(
            time::ulid_ms(&m.id) / 1000,
            zrzur_markdown::TimestampStyle::LongDateTime,
        );
        let full_tip = move |text: String| {
            move |window: &mut Window, cx: &mut gpui::App| {
                crate::ui::kit::tooltip::tooltip(text.clone())(window, cx)
            }
        };

        // Body: the name row, then the content column (gap 4, line 1.5)
        let user_menu = {
            let (st, uid, sv, ch, mid, view) = (
                state.clone(),
                m.author.clone(),
                server.clone(),
                channel.clone(),
                id.to_owned(),
                cx.weak_entity(),
            );
            move |ev: &MouseDownEvent, window: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                let view = view.clone();
                let mention: crate::ui::menus::user::Mention =
                    std::rc::Rc::new(move |tag: &str, window: &mut Window, cx: &mut gpui::App| {
                        let tag = tag.to_owned();
                        view.update(cx, |this, cx| {
                            this.insert_text(&format!("{tag} "), window, cx)
                        })
                        .ok();
                    });
                crate::ui::menus::open_user_menu(
                    &st,
                    crate::ui::menus::UserMenuTarget {
                        user: uid.clone(),
                        server: sv.clone(),
                        channel: Some(ch.clone()),
                        context_message: Some(mid.clone()),
                        mention: Some(mention),
                        ..Default::default()
                    },
                    ev.position,
                    window,
                    cx,
                );
            }
        };
        let user_menu2 = user_menu.clone();
        // a click on the name or the picture: the profile card (`floatingUserMenus`)
        // placed beside the name or the picture (`right-start`, 5 px off)
        let name_box = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<Pixels>>));
        let avatar_box = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<Pixels>>));
        let card_for = |cell: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>| {
            let (st, uid, sv) = (state.clone(), m.author.clone(), server.clone());
            move |ev: &MouseDownEvent, window: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                let el = cell
                    .get()
                    .unwrap_or(gpui::Bounds::new(ev.position, gpui::size(px(0.), px(0.))));
                crate::ui::profile::open_card_beside(window, cx, &st, &uid, sv.clone(), el);
            }
        };
        let probe = |cell: &std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>| {
            let cell = cell.clone();
            gpui::canvas(move |b, _, _| cell.set(Some(b)), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full()
        };
        let user_card = card_for(name_box.clone());
        let user_card2 = card_for(avatar_box.clone());
        let author_official = s.store.users.get(&m.author).is_some_and(|u| u.official);
        let is_webhook = m.webhook.is_some();
        // Advanced > Compact mode: every message is one line of its own, the
        // time and the name in front of the words, no picture and no gap
        let compact = compact_mode();
        let name_row = (head || compact).then(|| {
            crate::ui::kit::hrow()
                .h(px(24.))
                .min_h(px(20.))
                .gap(px(4.))
                .items_center()
                .child(
                    div()
                        .id(SharedString::from(format!("who-name:{id}")))
                        .min_w_0()
                        .flex()
                        .text_size(px(16.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(name_color)
                        .relative()
                        .child(probe(&name_box))
                        // `floatingUserMenusFromMessage`: a webhook is no person, nothing opens
                        .when(!is_webhook, |d| {
                            d.cursor_pointer()
                                .on_hover(crate::ui::profile::warm::on_hover(&state, &m.author))
                                .on_mouse_down(MouseButton::Left, user_card)
                                .on_mouse_down(MouseButton::Right, user_menu)
                        })
                        // their name style, or their highest role's (proposal 0052,
                        // `member_look`); a masquerade keeps only the role colour
                        .child(crate::ui::profile::name_style::styled_name(
                            name,
                            if m.masquerade.is_none() {
                                crate::ui::profile::name_style::member_look(
                                    s,
                                    server.as_deref(),
                                    &m.author,
                                )
                            } else {
                                crate::ui::profile::name_style::NameLook::default()
                                    .with_role_inks(&role_inks)
                            },
                            16.,
                            20.,
                            FontWeight::MEDIUM,
                            name_color,
                        )),
                )
                // (lane badges) `ServerTag userId spaced`: never on a masquerade or a webhook
                .children(
                    (m.masquerade.is_none() && m.webhook.is_none())
                        .then(|| s.store.user(&m.author))
                        .flatten()
                        .and_then(|u| crate::ui::profile::server_tag(&state, p, u, id)),
                )
                // `OfficialLabel` beside an official account's name
                .when(author_official, |d| {
                    d.child(crate::ui::profile::official_label())
                })
                // (lane badges) `BotLabel`, the same word tag as profiles and the member list
                .when_some(
                    (!author_official)
                        .then(|| s.store.user(&m.author))
                        .flatten()
                        .filter(|u| u.bot.is_some()),
                    |d, u| d.child(crate::ui::profile::sections::bot_label_for(u)),
                )
                // who started this post of a forum
                .when(
                    !is_webhook
                        && m.masquerade.is_none()
                        && crate::ui::forum::is_author(s, &m.channel, &m.author),
                    |d| d.child(crate::ui::forum::author_label()),
                )
                // Message.tsx: the webhook mark beside a webhook's name
                .when(is_webhook && !author_official, |d| {
                    d.child(
                        div()
                            .id(SharedString::from(format!("webhook:{id}")))
                            .flex_none()
                            .w(px(16.))
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .tooltip(crate::ui::kit::tooltip::tooltip(t("Webhook").into_owned()))
                            .child(crate::ui::menus::icons::filled(
                                "webhook",
                                16.,
                                crate::ui::frame::tok::current().icon_muted,
                            )),
                    )
                })
                .children(
                    silent
                        .then(|| {
                            (
                                t("Silent").into_owned(),
                                "bell-slash",
                                crate::ui::frame::tok::current().icon_muted,
                            )
                        })
                        .or_else(|| {
                            timed_out.map(|until| {
                                (
                                    tf("Timed Out until {0}", &[arg(until)]),
                                    "timer",
                                    crate::ui::frame::tok::danger(),
                                )
                            })
                        })
                        .map(|(tip, icon, color)| {
                            div()
                                .id(SharedString::from(format!("mark:{id}")))
                                .flex_none()
                                .w(px(16.))
                                .h(px(20.))
                                .flex()
                                .items_center()
                                .tooltip(crate::ui::kit::tooltip::tooltip(tip))
                                .child(crate::ui::menus::icons::filled(icon, 16., color))
                        }),
                )
                .when(new_user || new_member, |d| {
                    d.child(
                        div()
                            .id(SharedString::from(format!("new:{id}")))
                            .flex_none()
                            .w(px(16.))
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                if new_user {
                                    t("New to Zrzur")
                                } else {
                                    t("New to the server")
                                }
                                .into_owned(),
                            ))
                            .child(icons::filled(
                                "sprout",
                                16.,
                                crate::ui::frame::tok::current().icon_muted,
                            )),
                    )
                })
                .child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(p.fg_muted)
                        .when(!compact, |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("time-full:{id}")))
                                    .tooltip(full_tip(full_time.clone()))
                                    .child(calendar),
                            )
                        })
                        .when(edited, |d| d.child(t("(edited)").into_owned()))
                        .when(m.poll.is_some(), |d| d.child(crate::ui::poll::poll_label()))
                        .when(plain_in_encrypted, |d| {
                            d.child(
                                crate::ui::kit::hrow()
                                    .id(SharedString::from(format!("plain:{id}")))
                                    .gap(px(3.))
                                    .text_color(crate::ui::home_kit::tok::warning())
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        t("This message was sent without end-to-end encryption.")
                                            .into_owned(),
                                    ))
                                    .child(icons::icon(
                                        "lock-simple-open",
                                        12.,
                                        crate::ui::home_kit::tok::warning(),
                                    ))
                                    .child(t("Not encrypted").into_owned()),
                            )
                        }),
                )
        });
        let line = if rtl { 26. } else { 24. };
        // other lanes' parts of a message: bot components, a game invite,
        // the thread started here, a bot answer's header, selection
        let components = crate::ui::interactions::message_components(&self.state, m, msg_rtl, cx);
        let invite = crate::ui::message_extras::game_invite_card(&self.state, m, p, cx);
        let thread = crate::ui::panels::threads::thread_chip(&self.state, &channel, &m.id, cx);
        let bot_header =
            crate::ui::interactions::message_header(&self.state, m, server.as_deref(), cx);
        let select = crate::ui::message_extras::select_overlay(&self.state, &channel, &m.id, cx);
        // MessageEmbeds (embeds.rs): after the files, as in Message.tsx
        let embeds = {
            let view = cx.weak_entity();
            let on_view: super::embeds::OnView =
                std::rc::Rc::new(move |v: Viewer, window: &mut Window, cx: &mut gpui::App| {
                    view.update(cx, |this, cx| this.open_viewer(v, window, cx))
                        .ok();
                });
            // a bot's pictures (gallery, private answers) open here too
            crate::ui::interactions::components::set_viewer(on_view.clone());
            let menu_for = actions.clone();
            let on_menu: super::embeds::OnMenu =
                std::rc::Rc::new(move |f, at, window: &mut Window, cx: &mut gpui::App| {
                    menu_for.open_menu(Some(f), at, window, cx)
                });
            // `canRemoveLinkPreviews`: the author, or anyone who may
            // manage messages; never on official messages
            let official = s.store.users.get(&m.author).is_some_and(|u| u.official);
            let can_remove = !official
                && m.embeds
                    .as_ref()
                    .is_some_and(|e| e.iter().any(|e| !matches!(e, v0::Embed::Text(_))))
                && (mine || can_manage);
            let ectx = super::embeds::EmbedCtx {
                s,
                channel: &channel,
                key: id,
                server: server.as_deref(),
                p,
                on_view,
                on_menu,
                state: state.clone(),
                held: super::embeds::held_set(cx),
                can_remove,
                app: cx,
                rtl: msg_rtl,
                room: super::embeds::card_room(self.view_w.get()),
            };
            super::embeds::message_embeds(&ectx, m.embeds.as_deref())
        };
        // Message.tsx order: text, files, embeds; then the poll, a game
        // invite and the bot components
        // (Maher 2026-12-18) a comfortable reading width on a wide window,
        // from the message's start side
        let inner = v_flex()
            .min_w_0()
            .w_full()
            .max_w(px(MESSAGE_MAX_W))
            .when(msg_rtl, |d| d.self_end())
            .gap(px(4.))
            .children(body)
            .children(crate::ui::messages::sticker::view(
                &self.state,
                id,
                m.sticker.as_ref(),
                p,
                cx,
            ))
            .children(files)
            .children(embeds)
            .children(invites.map(at_start))
            .children(rooms.map(at_start))
            .children(poll.map(at_start))
            .children(invite.map(|card| at_start(card.into_any_element())))
            .children(components);
        // ForwardedFrame: the note above, the copy in a frame
        let inner = match &m.forwarded {
            Some(origin) => {
                let note = origin
                    .note
                    .as_deref()
                    .filter(|n| !n.trim().is_empty())
                    .map(|n| markdown::render(&ctx, &zrzur_markdown::parse(n)));
                crate::ui::message_extras::forwarded_frame(
                    &self.state,
                    origin,
                    note,
                    inner.into_any_element(),
                    cx,
                )
            }
            None => inner.into_any_element(),
        };
        // Container.tsx `threadSpine`: the line from under the avatar to the
        // thread's card, on the first message of a group only (`!tail`)
        let spine = (head && !compact && thread.is_some())
            .then(|| crate::ui::panels::threads::thread_spine(rtl));
        // Message.tsx: the reactions, then the thread's card last (the
        // spine meets the card in its middle)
        let content_col = v_flex()
            .min_w_0()
            .gap(px(4.))
            .text_size(px(16.))
            .line_height(px(line))
            .text_color(p.fg_primary)
            .child(inner)
            .children(reactions)
            .children(thread);
        let (name_above, name_beside) = if compact {
            (None, name_row)
        } else {
            (name_row, None)
        };
        let body_col = v_flex()
            .flex_1()
            .min_w_0()
            .when(!rtl, |d| d.pr(px(16.)))
            .when(rtl, |d| d.pl(px(16.)))
            .children(name_above)
            .child(content_col);

        // Info: the avatar, or on a grouped row the time on hover
        let info = if compact {
            crate::ui::kit::hrow()
                .flex_none()
                .max_w(gpui::relative(0.4))
                .overflow_hidden()
                .items_center()
                .gap(px(8.))
                .when(!rtl, |d| d.pl(px(16.)))
                .when(rtl, |d| d.pr(px(16.)))
                .child(
                    div()
                        .id(SharedString::from(format!("time-front:{id}")))
                        .flex_none()
                        .text_size(px(12.))
                        .line_height(px(line))
                        .text_color(p.fg_muted)
                        .tooltip(full_tip(full_time.clone()))
                        .child(time_short),
                )
                .children(name_beside)
        } else if head {
            div()
                .w(px(60.))
                .flex_none()
                .flex()
                .justify_center()
                .pt(px(2.))
                .child(
                    div()
                        .id(SharedString::from(format!("who-picture:{id}")))
                        .relative()
                        .child(probe(&avatar_box))
                        .when(!is_webhook, |d| {
                            d.cursor_pointer()
                                .on_hover(crate::ui::profile::warm::on_hover(&state, &m.author))
                                .on_mouse_down(MouseButton::Left, user_card2)
                                .on_mouse_down(MouseButton::Right, user_menu2)
                        })
                        // (lane worn) `AvatarDecoration size 36`: the author's
                        // decoration round the picture; never on a masquerade
                        .child(crate::ui::profile::worn::decorated(
                            s,
                            m.masquerade
                                .is_none()
                                .then(|| s.store.user(&m.author))
                                .flatten()
                                .and_then(|u| u.style.as_ref()),
                            36.,
                            &format!("msg:{id}"),
                            avatar(picture, 36., p, None),
                            cx,
                        )),
                )
        } else {
            div()
                .w(px(60.))
                .flex_none()
                .overflow_hidden()
                .text_center()
                .text_size(px(11.))
                .line_height(px(24.))
                .text_color(p.fg_muted)
                .when(!edited, |d| {
                    d.opacity(0.).group_hover("msg", |s| s.opacity(1.))
                })
                .child(
                    div()
                        .id(SharedString::from(format!("time-side:{id}")))
                        .tooltip(full_tip(full_time.clone()))
                        .child(if edited {
                            t("(edited)").into_owned()
                        } else {
                            time_short
                        }),
                )
        };

        let toolbar = hovered.then(|| message_toolbar(&actions, p));
        let menu_actions = actions.clone();
        let hover_id = id.to_owned();
        // Container.tsx: the hover background eases in and out (120 ms ease)
        let hover_t = crate::ui::kit::presence::tween(
            SharedString::from(format!("msg-hover:{id}")),
            if hovered { 1. } else { 0. },
            120,
            crate::ui::kit::presence::Curve::Ease,
            window,
            cx,
        );
        let mut hover_bg = tokens::message_hover();
        hover_bg.a *= hover_t;
        let measured = self.hovered.as_deref() == Some(id)
            || self
                .picker
                .as_ref()
                .is_some_and(|(_, t, _)| matches!(t, PickerTarget::React(r) if r == id));
        let probe = measured.then(|| {
            let (boxes, key) = (self.msg_boxes.clone(), id.to_owned());
            gpui::canvas(
                move |b, _, _| {
                    boxes.borrow_mut().insert(key.clone(), b);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        });
        let row = v_flex()
            .id(SharedString::from(format!("msg:{id}")))
            .group("msg")
            .relative()
            .children(probe)
            .w_full()
            .when(head, |d| d.py(px(2.)))
            .when(!head, |d| d.py(px(1.)))
            .when(!rtl, |d| d.border_l(px(2.)))
            .when(rtl, |d| d.border_r(px(2.)))
            .border_color(if mentioned {
                tokens::mention_bar()
            } else {
                gpui::transparent_black()
            })
            .when(mentioned, |d| d.bg(tokens::mention_bg()))
            .when(!mentioned && hover_t > 0., |d| d.bg(hover_bg))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.hover_track.row(&hover_id, *hovered);
                if *hovered {
                    if this.hovered.as_deref() != Some(hover_id.as_str()) {
                        this.hovered = Some(hover_id.clone());
                        cx.notify();
                    }
                } else {
                    this.settle_hover(window, cx);
                }
            }))
            .children(bot_header)
            .when_some(reply_line, |d, r| d.child(r))
            .child(
                crate::ui::kit::hrow()
                    .relative()
                    .items_start()
                    .gap(px(8.))
                    .child(info)
                    .child(body_col)
                    .children(spine),
            )
            .children(toolbar)
            .children(select)
            .when(key_focused, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(4.))
                        .border_2()
                        .border_color(p.accent),
                )
            })
            .on_mouse_down(
                MouseButton::Right,
                move |ev: &MouseDownEvent, window, cx| {
                    menu_actions.open_menu(None, ev.position, window, cx)
                },
            );
        // margin-top: --message-group-spacing (12) + 4 above a group
        div()
            .w_full()
            .when(head && !compact, |d| d.pt(px(16.)))
            .child(row)
            .into_any_element()
    }

    fn render_pending(
        &mut self,
        nonce: &str,
        head: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let Some(pending) = s.outbox.iter().find(|x| x.nonce == nonce) else {
            return div().into_any_element();
        };
        let upload = s.uploads.get(nonce);
        let failed = matches!(pending.status, Status::Failed { .. })
            || upload.is_some_and(|u| u.error.is_some());
        let error = match (&pending.status, upload.and_then(|u| u.error.clone())) {
            (_, Some(e)) => Some(e),
            (Status::Failed { error }, None) => Some(crate::errors::error_kind_text(error)),
            _ => None,
        };
        // files on their way: names, and how many are up
        let uploading =
            upload.filter(|u| u.error.is_none()).map(|u| {
                let current = u
                    .files
                    .get(u.ids.len())
                    .or(u.files.last())
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                let done = u.ids.len() as f32 / u.files.len().max(1) as f32;
                v_flex()
                    .gap_1()
                    .w(px(360.))
                    .self_on_start()
                    .py(px(8.))
                    .px(px(12.))
                    .rounded(px(crate::ui::kit::shape::card()))
                    .bg(tokens::box_bg())
                    .border_1()
                    .border_color(tokens::box_border())
                    .child(
                        crate::ui::kit::hrow()
                            .gap_2()
                            .text_size(px(14.))
                            .text_color(p.fg_secondary)
                            .child(Spinner::new().small().color(p.fg_muted))
                            .child(div().flex_1().truncate().child(
                                crate::ui::dir_text::says_line(tf(
                                    "Uploading {0}",
                                    &[arg(current)],
                                )),
                            )),
                    )
                    .child(
                        Progress::new(SharedString::from(format!("upload:{nonce}")))
                            .value(done * 100.)
                            .color(p.accent),
                    )
            });
        let file_names = upload.filter(|u| u.error.is_some()).map(|u| {
            v_flex().gap_1().children(u.files.iter().map(|f| {
                crate::ui::kit::hrow()
                    .gap_2()
                    .text_size(px(14.))
                    .text_color(p.fg_muted)
                    .child(Icon::new(composer_files::file_icon(&f.content_type)).size(px(16.)))
                    .child(f.name.clone())
            }))
        });
        let me = s.store.me.clone().unwrap_or_default();
        let server = s.current_server().map(str::to_owned);
        // the picture with its frame and the name in its look, as on the message
        // that takes this row's place
        let face = head.then(|| {
            crate::ui::profile::worn::around(
                s,
                &me,
                36.,
                &format!("pending:{nonce}"),
                avatar(user_avatar(s, &me, server.as_deref()), 36., p, None),
                cx,
            )
        });
        let who = head.then(|| {
            crate::ui::kit::hrow().h(px(24.)).items_center().child(
                crate::ui::profile::name_style::name_in_look(
                    crate::ui::people::name_in(&s.store, &me, server.as_deref()),
                    crate::ui::profile::name_style::member_look(s, server.as_deref(), &me),
                    16.,
                    20.,
                    FontWeight::MEDIUM,
                    server
                        .as_deref()
                        .and_then(|sv| role_colour(s, sv, &me))
                        .unwrap_or(p.fg_primary),
                ),
            )
        });
        let text = pending.content.clone();
        let kind = match &pending.status {
            Status::Failed { error } => Some(error.clone()),
            _ => None,
        };
        let actions = failed
            .then(|| {
                crate::ui::message_extras::draft_actions(
                    &self.state,
                    nonce,
                    &pending.content,
                    crate::ui::message_extras::DraftState::Failed { error: kind },
                )
            })
            .flatten();
        let (st3, ch3, n3) = (
            self.state.clone(),
            self.channel.clone().unwrap_or_default(),
            nonce.to_owned(),
        );
        // the web draws a message being sent as a row of its own (sendStatus)
        crate::ui::kit::hrow()
            .on_mouse_down(
                MouseButton::Right,
                move |ev: &MouseDownEvent, window, cx| {
                    crate::ui::menus::open_draft_message_menu(
                        &st3,
                        &ch3,
                        &n3,
                        ev.position,
                        window,
                        cx,
                    )
                },
            )
            .when(head, |d| d.pt(px(16.)))
            // as high as the sent row, or the list jumps when it arrives
            .when(!head, |d| d.py(px(2.)))
            .gap(px(8.))
            .items_start()
            .when(!crate::ui::is_rtl(), |d| d.border_l(px(2.)))
            .when(crate::ui::is_rtl(), |d| d.border_r(px(2.)))
            .border_color(gpui::transparent_black())
            .child(
                div()
                    .w(px(60.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt(px(2.))
                    .children(face),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(!crate::ui::is_rtl(), |d| d.pr(px(16.)))
                    .when(crate::ui::is_rtl(), |d| d.pl(px(16.)))
                    .gap(px(2.))
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .children(who)
                    .when(!text.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(if failed { p.danger } else { p.fg_muted })
                                .child(text),
                        )
                    })
                    .children(uploading)
                    .children(file_names)
                    .when_some(error, |d, e| {
                        d.child(div().text_size(px(12.)).text_color(p.error).child(e))
                    })
                    // DraftMessage's buttons (Retry / Delete), message_extras lane
                    .children(actions),
            )
            .into_any_element()
    }

    /// The channel header (`ChannelHeader.tsx` in `layout/Header.tsx`):
    /// sidebar toggle with the channel glyph, the name, then the tools and
    /// the search field.
    fn render_header(
        &self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let _ = window;
        let s = self.state.read(cx);
        let channel = self.channel.clone().unwrap_or_default();
        let name = channel_name(s, &channel);
        let in_server = s.current_server().is_some();
        let is_group = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::Group { .. })
        );
        let description = match s.store.channels.get(&channel) {
            Some(v0::Channel::TextChannel { description, .. })
            | Some(v0::Channel::Group { description, .. }) => {
                description.clone().filter(|d| !d.trim().is_empty())
            }
            _ => None,
        };
        let can_settings = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::TextChannel { .. } | v0::Channel::Group { .. })
        ) && (can(&s.store, &channel, Permission::ManageChannel)
            || can(&s.store, &channel, Permission::ManagePermissions));
        let rtl = super::is_rtl();
        let state = self.state.clone();
        // (lane screens) below the desktop layout (or in a narrow view) the
        // member list and the panels lie over the conversation, and the
        // search field is an icon; phones keep only the main actions
        let phone = crate::ui::screens::phone();
        let overlay = crate::ui::screens::overlay_panels(self.view_w.get());
        let members_open = if overlay {
            crate::ui::screens::members_overlay()
        } else {
            members_shown(cx)
        };

        // (lane rtlfix) ChannelHeader.tsx: a group is no server channel, it
        // shows its own picture (`GroupPicture`, 24), a team chat its team
        let group_picture = match s.store.channels.get(&channel) {
            Some(v0::Channel::Group { id, name, icon, .. }) => {
                let url = icon.as_ref().and_then(|f| super::avatar::file_url(s, f));
                Some(super::avatar::chat_picture(s, id, url, name, 24.))
            }
            // (lane sweep) ChannelHeader.tsx: a DM shows `alternate_email`,
            // saved notes `note_stack`, never the channel's hash
            Some(v0::Channel::DirectMessage { .. }) => Some(
                crate::ui::menus::icons::icon("at", 22., tokens::icon_muted()).into_any_element(),
            ),
            Some(v0::Channel::SavedMessages { .. }) => Some(
                crate::ui::menus::icons::icon("notebook", 22., tokens::icon_muted())
                    .into_any_element(),
            ),
            // the same drawings as in the channel list
            Some(v0::Channel::TextChannel { server, .. })
                if s.store
                    .servers
                    .get(server)
                    .is_some_and(|sv| sv.rules_channel.as_deref() == Some(channel.as_str())) =>
            {
                Some(crate::ui::kit::icon::rules_icon(22., tokens::icon_muted()).into_any_element())
            }
            Some(v0::Channel::TextChannel { .. }) => {
                let glyph = crate::ui::channel_glyph::channel_glyph(s, &channel);
                Some(
                    crate::ui::menus::icons::icon(glyph, 22., tokens::icon_muted())
                        .into_any_element(),
                )
            }
            _ => None,
        };
        // (lane sweep) ChannelHeader.tsx: a DM's name is followed by the
        // other person's `UserStatus` (8 px)
        let dm_status = match s.store.channels.get(&channel) {
            Some(c @ v0::Channel::DirectMessage { .. }) => {
                s.store.dm_partner(c).filter(|u| !u.official).map(|u| {
                    let p = if u.online {
                        let api = u
                            .status
                            .as_ref()
                            .and_then(|st| st.presence.as_ref())
                            .map(|p| format!("{p:?}"));
                        api.map(|a| crate::ui::kit::badge::Presence::from_api(&a))
                            .unwrap_or(crate::ui::kit::badge::Presence::Online)
                    } else {
                        crate::ui::kit::badge::Presence::Offline
                    };
                    crate::ui::kit::badge::user_status(p, 8., cx)
                })
            }
            _ => None,
        };
        // CommonHeader.tsx: the sidebar toggle (caret, quiet until hovered)
        // holding the channel's glyph
        let side = self.fixed && !phone;
        let toggle = crate::ui::kit::hrow()
            .id("header-sidebar-toggle")
            .group("header-sidebar-toggle")
            .flex_none()
            .gap(px(2.))
            .p(px(4.))
            .when(!rtl, |d| d.ml(px(-6.)))
            .when(rtl, |d| d.mr(px(-6.)))
            .rounded(px(6.))
            .cursor_pointer()
            // CommonHeader.tsx: in a view of its own (the split side, a
            // screen part: `useSideView()`), the button shows or hides that
            // view's own channel list instead of the main sidebar
            .tooltip(crate::ui::kit::tooltip::tooltip(
                if side {
                    t("Show or hide the channel list")
                } else {
                    t("Toggle main sidebar")
                }
                .into_owned(),
            ))
            // (lane screens) phones: the back arrow to the menu; else the
            // channel list in or out, the caret pointing where it goes
            .on_click(move |_, _, cx| {
                if side {
                    crate::ui::tabs::side::toggle_list(cx)
                } else {
                    crate::ui::screens::toggle_sidebar(cx)
                }
            })
            .map(|d| {
                if phone {
                    d.child(crate::ui::menus::icons::icon(
                        if rtl { "arrow-right" } else { "arrow-left" },
                        20.,
                        p.fg_muted,
                    ))
                } else {
                    let shown = if side {
                        crate::ui::tabs::side::list_open()
                    } else {
                        crate::ui::screens::sidebar_shown()
                    };
                    let left = shown != rtl;
                    d.child(
                        div()
                            .opacity(0.45)
                            .group_hover("header-sidebar-toggle", |s| s.opacity(1.))
                            .child(icons::icon(
                                if left { "caret-left" } else { "caret-right" },
                                20.,
                                p.fg_muted,
                            )),
                    )
                    .child(group_picture.unwrap_or_else(|| {
                        icons::icon("hash", 22., tokens::icon_muted()).into_any_element()
                    }))
                }
            });

        // (lane screens) the name gives way (ellipsis) in a narrow header
        // (lane gaps) ChannelHeader.tsx: the name of a text channel or a
        // group opens `channel_info`, like its description
        let name_opens_info = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::TextChannel { .. } | v0::Channel::Group { .. })
        );
        let (st_info, ch_info) = (state.clone(), channel.clone());
        // the least the name keeps: a few letters (less for a short name,
        // so no gap opens after it)
        let name_floor = (name.chars().count() as f32 * 8.).min(64.);
        let title = div()
            .id("header-channel-name")
            .when(name_opens_info, |d| {
                d.cursor_pointer().on_click(move |_, window, cx| {
                    crate::ui::modals::manage::open_channel_info(window, cx, &st_info, &ch_info);
                })
            })
            .min_w_0()
            .truncate()
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(20.))
            .text_color(p.fg_primary)
            .child(name);
        // ChannelHeader.tsx `ParentLink`: a thread or a post names where it
        // belongs, and leads back there
        let parent = crate::ui::channel_glyph::parent(s, &channel).and_then(|id| {
            let Some(v0::Channel::TextChannel { name, server, .. }) = s.store.channels.get(&id)
            else {
                return None;
            };
            let (st, route) = (
                state.clone(),
                crate::state::Route::Channel {
                    server: server.clone(),
                    channel: id.clone(),
                },
            );
            Some(
                crate::ui::kit::hrow()
                    .flex_none()
                    .gap(px(6.))
                    .text_size(px(16.))
                    .line_height(px(20.))
                    .text_color(p.fg_muted)
                    .child(
                        div()
                            .id("header-parent")
                            .max_w(px(200.))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .hover(|d| d.text_color(p.fg_primary))
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| s.navigate(route.clone(), cx))
                            })
                            .child(name.clone()),
                    )
                    .child(crate::ui::menus::icons::icon(
                        if rtl { "caret-left" } else { "caret-right" },
                        14.,
                        p.fg_muted,
                    )),
            )
        });
        // `isOfficialChannel`: a DM with an official account wears `OfficialLabel`
        let official_dm = matches!(s.store.channels.get(&channel), Some(c @ v0::Channel::DirectMessage { .. }) if s.store.dm_partner(c).is_some_and(|u| u.official));
        // (header) ChannelHeader.tsx: the name keeps its width (`NonBreakingText`)
        // and the description gives way first; only when nothing else is
        // left does the name shorten (ellipsis), it never goes away
        let title = crate::ui::kit::hrow()
            .flex_shrink(0.01)
            .min_w(px(name_floor))
            .gap(px(6.))
            .items_center()
            .children(parent)
            .child(title)
            .children(dm_status)
            .when(official_dm, |d| {
                d.child(crate::ui::profile::official_label())
            });

        let settings = (can_settings).then(|| {
            let (st, ch) = (state.clone(), channel.clone());
            IconBtn::new("header-channel-settings", "gear-six", 32., 20.)
                .feel(crate::ui::kit::alive::GEAR)
                .tooltip(t("Channel settings").into_owned())
                .build()
                .on_click(move |_, _, cx| {
                    let target = crate::state::SettingsTarget::Channel {
                        channel: ch.clone(),
                        page: "overview".into(),
                    };
                    st.update(cx, |s, cx| s.open_settings(target, cx));
                })
        });
        // (lane gaps) ChannelHeader.tsx: a group's "Add friends to group" (`person_add`)
        // (lane features) not in a team chat: its members follow the team
        let add_members = (matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::Group { .. })
        ) && !crate::ui::avatar::is_team_chat(&channel))
        .then(|| {
            let (st, ch) = (state.clone(), channel.clone());
            IconBtn::new("header-add-members", "user-plus", 32., 20.)
                .tooltip(t("Add friends to group").into_owned())
                .build()
                .on_click(move |_, window, cx| {
                    crate::ui::modals::manage::open_add_members(window, cx, &st, &ch);
                })
        });
        let dm_like = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. })
        );
        let call = dm_like.then(|| {
            let (st, ch) = (state.clone(), channel.clone());
            IconBtn::new("header-call", "phone", 32., 20.)
                .tooltip(t("Start a call").into_owned())
                .build()
                // (lane gaps) `requestCall`: starting a call rings people, so
                // it asks first (`start_call`); joining one already on does not
                // (`needsCallConfirm`)
                .on_click(move |_, window, cx| {
                    let me = st.read(cx).store.me.clone();
                    let others_in = st
                        .read(cx)
                        .store
                        .voice
                        .get(&ch)
                        .is_some_and(|l| l.iter().any(|p| Some(&p.id) != me.as_ref()));
                    if others_in {
                        crate::voice::join(&st, &ch, cx);
                        return;
                    }
                    let (s2, c2) = (st.clone(), ch.clone());
                    crate::ui::modals::misc::open_start_call(
                        window,
                        cx,
                        &st,
                        &ch,
                        false,
                        std::rc::Rc::new(move |_, cx| crate::voice::start_call(&s2, &c2, cx)),
                    );
                })
        });
        // ChannelPage.tsx: a forum is a page of posts, with a search of its
        // own; pins, threads and members belong to a conversation
        let is_forum = matches!(
            s.store.channels.get(&channel),
            Some(v0::Channel::TextChannel { forum: Some(_), .. })
        );
        let active = tokens::icon_active();
        let threads_open = matches!(
            crate::ui::panels::open_panel(&channel, cx),
            Some(crate::ui::panels::Panel::Threads)
        );
        let pins_open = crate::ui::panels::pins::is_open(&channel, cx);
        let threads = {
            let btn = IconBtn::new("header-threads", "chat-circle", 32., 20.)
                .tooltip(t("Threads").into_owned());
            let btn = if threads_open {
                btn.colors(active, active)
            } else {
                btn
            };
            let (st, ch) = (state.clone(), channel.clone());
            btn.build().on_click(move |_, window, cx| {
                crate::ui::panels::toggle(&st, &ch, crate::ui::panels::Panel::Threads, window, cx)
            })
        };
        let pins = {
            let btn = IconBtn::new("header-pins", "push-pin", 32., 20.)
                .tooltip(t("Pinned messages").into_owned());
            let btn = if pins_open {
                btn.colors(active, active)
            } else {
                btn
            };
            let (st, ch) = (state.clone(), channel.clone());
            btn.build().on_click(move |_, window, cx| {
                crate::ui::panels::toggle(&st, &ch, crate::ui::panels::Panel::Pins, window, cx)
            })
        };
        // (lane features) `canIHasSidebar`: a group has its member list too
        let members = ((in_server && !is_forum) || is_group).then(|| {
            let active = tokens::icon_active();
            let btn = IconBtn::new("header-members", "users", 32., 20.)
                .tooltip(t("Member list").into_owned());
            // pressed only while the list shows (desktop: no panel in its place)
            let panel_open = !overlay && crate::ui::panels::beside(&channel, cx).is_some();
            let btn = if members_open && !panel_open {
                btn.colors(active, active)
            } else {
                btn
            };
            let members_channel = channel.clone();
            btn.build().on_click(move |_, window, cx| {
                // (lane screens) narrow layouts: the member list on demand,
                // over the conversation (ChannelHeader.tsx)
                if overlay {
                    crate::ui::screens::toggle_members(cx);
                    return;
                }
                // ChannelHeader.tsx: with a panel open the press brings the
                // member list back in the panel's place
                if crate::ui::panels::beside(&members_channel, cx).is_some() {
                    crate::ui::panels::close(cx);
                    cx.set_global(MembersShown(true));
                } else {
                    let shown = members_shown(cx);
                    cx.set_global(MembersShown(!shown));
                }
                window.refresh();
            })
        });
        // (lane screens) narrow: the search field is an icon until searching
        let searching = matches!(
            crate::ui::panels::open_panel(&channel, cx),
            Some(crate::ui::panels::Panel::Search(_))
        );
        let search_icon = (overlay && !searching && !is_forum).then(|| {
            let (st, ch) = (state.clone(), channel.clone());
            IconBtn::new("header-search-icon", "magnifying-glass", 32., 20.)
                .tooltip(t("Search").into_owned())
                .build()
                .on_click(move |_, window, cx| {
                    crate::ui::panels::toggle(
                        &st,
                        &ch,
                        crate::ui::panels::Panel::Search(String::new()),
                        window,
                        cx,
                    )
                })
        });

        // SearchBox.tsx `SearchField`
        // (header) it gives way in a narrow header too, as the web's field
        // (a `label` that may shrink), down to a usable field
        let search = crate::ui::kit::hrow()
            .id("header-search")
            .flex_shrink_1()
            .min_w(px(140.))
            .h(px(32.))
            .w(px(200.))
            .when(!rtl, |d| d.ml(px(4.)).pl(px(12.)).pr(px(4.)))
            .when(rtl, |d| d.mr(px(4.)).pr(px(12.)).pl(px(4.)))
            .gap(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(tokens::dock_border())
            .hover(|d| d.border_color(tokens::rgba(240, 241, 248, 0.18)))
            .bg(tokens::sheen(tokens::dock_bg()))
            .cursor_text()
            .child(icons::icon("magnifying-glass", 16., p.fg_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .truncate()
                    .child(t("Search").into_owned()),
            );

        crate::ui::kit::hrow()
            .h(px(sizes::HEADER))
            .flex_none()
            // (lane screens) Header.tsx `_phone`: 12 px in from the edges
            .px(px(if phone { 12. } else { 20. }))
            .gap(px(10.))
            .border_b_1()
            .border_color(tokens::border_subtle())
            .bg(p.bg_chat)
            .overflow_hidden()
            .child(toggle)
            .child(title)
            .when_some(description.filter(|_| !phone), |d, text| {
                // ChannelHeader.tsx: the description opens `channel_info`
                let (st, ch) = (self.state.clone(), channel.clone());
                d.child(
                    div()
                        .h(px(20.))
                        .w(px(1.))
                        .mx(px(4.))
                        .flex_none()
                        .bg(tokens::border_strong()),
                )
                .child(
                    div()
                        .id("header-description")
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            crate::ui::modals::manage::open_channel_info(window, cx, &st, &ch);
                        })
                        // its own width, shrinking first (was `flex_1`: half
                        // of a narrow header's spare room, often none: "..")
                        .flex_shrink_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .text_color(p.fg_muted)
                        .child(crate::ui::dir_text::name_one(
                            text.lines().next().unwrap_or_default(),
                        )),
                )
            })
            .child(div().flex_1())
            .children(call)
            // TicketAction: a ticket channel's actions (pages lane)
            .children(crate::ui::pages::tickets::ticket_actions(
                &state, &channel, cx,
            ))
            // (lane screens) phones: settings, threads and pins wait (ChannelHeader.tsx `!phone()`)
            // a narrow pane (a split side, a part): the gear goes too, so the
            // name keeps room (the channel list's gear opens the same)
            .children(
                settings
                    .filter(|_| !phone && !(self.view_w.get() > 0. && self.view_w.get() < 420.)),
            )
            .children(add_members.filter(|_| !phone))
            .when(!phone && !is_forum, |d| d.child(threads).child(pins))
            .children(members)
            .map(|d| match (search_icon, &self.search) {
                _ if is_forum => d,
                (Some(icon), _) => d.child(icon),
                (None, Some(b)) => d.child(b.clone()),
                (None, None) => d.when(!is_forum, |d| d.child(search)),
            })
            .into_any_element()
    }

    fn render_composer(
        &self,
        p: &Palette,
        dialog: bool,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let channel = self.channel.clone().unwrap_or_default();
        let can_send = can(&s.store, &channel, Permission::SendMessage);
        let can_upload = can_send && can(&s.store, &channel, Permission::UploadFiles);
        // Composition.tsx `canPoll`: polls on for this server, and the
        // person may post rich content and start polls here
        // (Maher 2026-12-15) no polls in DMs and groups
        let in_dm = matches!(
            s.store.channels.get(&channel),
            Some(
                v0::Channel::DirectMessage { .. }
                    | v0::Channel::Group { .. }
                    | v0::Channel::SavedMessages { .. }
            )
        );
        let can_poll = can_send
            && !in_dm
            && s.config.as_ref().is_some_and(|c| c.feature("polls"))
            && can(&s.store, &channel, Permission::SendEmbeds)
            && can(&s.store, &channel, Permission::CreatePolls);
        let server = s.current_server();
        let rtl = super::is_rtl();
        let focused = self.composer.read(cx).focus_handle(cx).is_focused(window);
        let has_text = !self.composer.read(cx).value().trim().is_empty();
        // MessageBox.tsx COMPOSER_COMPACT_WIDTH (540 px)
        let compact = {
            let w = self.composer_w.get();
            w > 0. && w < 540.
        };

        // the reply strip opening or closing moves the list's floor: a list
        // that was at its newest message stays there (the "Viewing older
        // messages" bar showed after a reply strip closed)
        {
            thread_local! {
                static REPLY_OPEN: std::cell::RefCell<std::collections::HashMap<gpui::EntityId, bool>> = Default::default();
            }
            let open = self.reply_to.is_some();
            let was = REPLY_OPEN.with(|m| m.borrow_mut().insert(cx.entity_id(), open));
            if was.is_some_and(|w| w != open)
                && (self.list.is_following_tail() || self.list.is_scrolled_to_end() == Some(true))
            {
                self.list.set_follow_mode(FollowMode::Tail);
                self.list.scroll_to_end();
            }
        }
        // MessageReplyPreview in place of the reply banner (messages/reply_preview.rs)
        // (editing happens in the message itself: `EditMessage`)
        let reply_strip = match &self.reply_to {
            Some(rid) => {
                let w = cx.weak_entity();
                Some(crate::ui::messages::reply_preview::preview(
                    &self.state,
                    &channel,
                    rid,
                    p,
                    move |_, cx| {
                        w.update(cx, |this, cx| {
                            this.reply_to = None;
                            cx.notify();
                        })
                        .ok();
                    },
                    cx,
                ))
            }
            None => None,
        };
        let banner: Option<(String, bool)> = None;
        let weak = cx.weak_entity();

        // CompositionInfo.tsx: who is typing
        let typing: Vec<String> = s
            .store
            .typing_in(&channel)
            .into_iter()
            .filter(|u| Some(*u) != s.store.me.as_deref())
            .map(|u| crate::ui::people::name_in(&s.store, u, server))
            .collect();
        let typing_text = match typing.as_slice() {
            [] => None,
            [a] => Some(untag(&tf("<0>{0}</0> is typing…", &[arg(a.clone())]))),
            [a, b] => Some(untag(&tf(
                "<0>{0}</0> and <1>{1}</1> are typing…",
                &[arg(a.clone()), arg(b.clone())],
            ))),
            _ => Some(t("Several people are typing…").into_owned()),
        };

        // files waiting to go with the next message
        let tiles: Vec<AnyElement> = self
            .files
            .iter()
            .enumerate()
            .map(|(ix, f)| {
                let w = weak.clone();
                composer_files::tile(ix, f, p, move |_, cx| {
                    w.update(cx, |this, cx| {
                        if ix < this.files.len() {
                            this.files.remove(ix);
                        }
                        cx.notify();
                    })
                    .ok();
                })
            })
            .collect();
        let has_files = !tiles.is_empty();

        let file_error = self.file_error.clone().map(|(title, body)| {
            let w = weak.clone();
            crate::ui::kit::hrow()
                .mb_1()
                .px_3()
                .py_2()
                .gap_2()
                .items_start()
                .rounded(px(8.))
                .bg(p.error.opacity(0.12))
                .border_1()
                .border_color(p.error.opacity(0.4))
                .child(Icon::new(L::CircleAlert).size(px(16.)).text_color(p.error))
                .child(
                    v_flex()
                        .flex_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.error)
                                .child(title),
                        )
                        .child(div().text_xs().text_color(p.fg_secondary).child(body)),
                )
                .child(
                    Button::new("file-error-close")
                        .xsmall()
                        .ghost()
                        .icon(Icon::new(L::X))
                        .tooltip(t("Close").into_owned())
                        .on_click(move |_, _, cx| {
                            w.update(cx, |this, cx| {
                                this.file_error = None;
                                cx.notify();
                            })
                            .ok();
                        }),
                )
        });

        // MessageBox.tsx: 40 px round buttons with 22 px icons
        let add_button = can_upload.then(|| {
            let w = weak.clone();
            let (w2, st, ch) = (w.clone(), self.state.clone(), channel.clone());
            let (w5, st5, ch5) = (w.clone(), self.state.clone(), channel.clone());
            let add_box = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<Pixels>>));
            let (add_set, add_get) = (add_box.clone(), add_box);
            IconBtn::new("composer-add", "plus", 40., 22.)
                .feel(crate::ui::kit::alive::Feel::lift())
                .tooltip(t("Upload file").into_owned())
                .build()
                .relative()
                .child(gpui::canvas(move |b, _, _| add_set.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                .on_click(move |_, window, cx| {
                    // a narrow box: "+" offers what stepped out of the row
                    if compact {
                        let (w6, st6, ch6) = (w5.clone(), st5.clone(), ch5.clone());
                        let build: crate::ui::menus::Build = std::rc::Rc::new(move |_, cx| {
                            let (w7, st7, ch7) = (w6.clone(), st6.clone(), ch6.clone());
                            let (st8, ch8, st9, ch9, ch10) = (st6.clone(), ch6.clone(), st6.clone(), ch6.clone(), ch6.clone());
                            let mut entries: Vec<crate::ui::menus::Entry> = vec![
                                crate::ui::menus::Item::new("composer-upload", t("Upload file").into_owned())
                                    .icon("file")
                                    .on(move |window, cx| {
                                        w7.update(cx, |this, cx| this.pick_files(window, cx)).ok();
                                    })
                                    .into(),
                            ];
                            if can_poll {
                                entries.push(
                                    crate::ui::menus::Item::new("composer-create-poll", t("Create poll").into_owned())
                                        .icon("poll")
                                        .on(move |window, cx| {
                                            crate::ui::modals::poll::open_create_poll(window, cx, &st7, &ch7);
                                        })
                                        .into(),
                                );
                            }
                            entries.push(
                                crate::ui::menus::Item::new("composer-gif-menu", t("Open GIF picker").into_owned())
                                    .icon("gif")
                                    .on(move |window, cx| crate::ui::messages::media_picker::toggle(&st8, &ch8, crate::ui::messages::media_picker::Side::Gif, window, cx))
                                    .into(),
                            );
                            entries.push(
                                crate::ui::menus::Item::new("composer-sticker-menu", t("Open sticker picker").into_owned())
                                    .icon("sticker")
                                    .on(move |window, cx| crate::ui::messages::media_picker::toggle(&st9, &ch9, crate::ui::messages::media_picker::Side::Sticker, window, cx))
                                    .into(),
                            );
                            entries.push(
                                crate::ui::menus::Item::new("composer-mic-menu", t("Record a voice message").into_owned())
                                    .icon("microphone")
                                    .on(move |_, cx| crate::ui::messages::recorder::open(&ch10, cx))
                                    .into(),
                            );
                            let mut menu = crate::ui::menus::Menu::new(entries);
                            // `top-start`: above the button, on its start side (toward the text)
                            menu.anchor = if rtl { gpui::Anchor::BottomRight } else { gpui::Anchor::BottomLeft };
                            menu
                        });
                        let at = match add_get.get() {
                            Some(b) => gpui::point(if rtl { b.right() } else { b.left() }, b.top() - px(5.)),
                            None => window.mouse_position(),
                        };
                        crate::ui::menus::open_at(at, Some(&st5), build, window, cx);
                        return;
                    }
                    w.update(cx, |this, cx| this.pick_files(window, cx)).ok();
                })
                // a right-click offers a file, a poll where polls can be
                // posted, "Send silently" and "Schedule message"
                .on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, window, cx| {
                    let (w3, st2, ch2) = (w2.clone(), st.clone(), ch.clone());
                    let build: crate::ui::menus::Build = std::rc::Rc::new(move |_, cx| {
                        let w4 = w3.clone();
                        let (st3, ch3) = (st2.clone(), ch2.clone());
                        let mut entries: Vec<crate::ui::menus::Entry> = vec![
                            crate::ui::menus::Item::new("composer-upload", t("Upload file").into_owned())
                                .icon("file")
                                .on(move |window, cx| {
                                    w4.update(cx, |this, cx| this.pick_files(window, cx)).ok();
                                })
                                .into(),
                        ];
                        if can_poll {
                            entries.push(
                                crate::ui::menus::Item::new("composer-create-poll", t("Create poll").into_owned())
                                    .icon("poll")
                                    .on(move |window, cx| {
                                        crate::ui::modals::poll::open_create_poll(window, cx, &st3, &ch3);
                                    })
                                    .into(),
                            );
                        }
                        // `canSchedule`: not a bot, not Saved Notes
                        let s = st2.read(cx);
                        let me_bot = s.store.me.as_deref().and_then(|me| s.store.users.get(me)).is_some_and(|u| u.bot.is_some());
                        let saved = matches!(s.store.channels.get(&ch2), Some(v0::Channel::SavedMessages { .. }));
                        if !me_bot && !saved {
                            let silent = draft_silent(&ch2);
                            let (ch4, w7) = (ch2.clone(), w3.clone());
                            entries.push(
                                crate::ui::menus::Item::new(
                                    "composer-silent",
                                    if silent { t("Send with notifications") } else { t("Send silently") }.into_owned(),
                                )
                                .icon(if silent { "bell" } else { "bell-slash" })
                                .on(move |_, cx| {
                                    set_draft_silent(&ch4, !silent);
                                    w7.update(cx, |_, cx| cx.notify()).ok();
                                })
                                .into(),
                            );
                            // draft not empty and no files: the text goes out later
                            let (text, has_files, reply) = w3
                                .read_with(cx, |this, cx| (this.composer.read(cx).value().to_string(), !this.files.is_empty(), this.reply_to.clone()))
                                .unwrap_or_default();
                            if !text.trim().is_empty() && !has_files {
                                let (st5, ch5, w5) = (st2.clone(), ch2.clone(), w3.clone());
                                entries.push(
                                    crate::ui::menus::Item::new("composer-schedule", t("Schedule message").into_owned())
                                        .icon("clock")
                                        .on(move |window, cx| {
                                            let replies: Vec<serde_json::Value> =
                                                reply.iter().map(|id| serde_json::json!({ "id": id, "mention": true })).collect();
                                            let (w6, st6) = (w5.clone(), st5.clone());
                                            let done: crate::ui::modals::schedule::OnDone = std::rc::Rc::new(move |window, cx| {
                                                // `onScheduled`: the box empties
                                                w6.update(cx, |this, cx| {
                                                    this.composer.update(cx, |s, cx| s.set_value(String::new(), window, cx));
                                                    this.reply_to = None;
                                                    cx.notify();
                                                })
                                                .ok();
                                                ensure_scheduled(&st6, true, cx);
                                            });
                                            crate::ui::modals::schedule::open_schedule_message(
                                                window,
                                                cx,
                                                &st5,
                                                &ch5,
                                                &text,
                                                draft_silent(&ch5),
                                                replies,
                                                None,
                                                Some(done),
                                            );
                                        })
                                        .into(),
                                );
                            }
                        }
                        crate::ui::menus::Menu::new(entries)
                    });
                    crate::ui::menus::open_at(ev.position, Some(&st), build, window, cx);
                })
        });
        // polls: their own button while the box is empty
        let poll_button = (can_poll && !has_text && !has_files && !compact).then(|| {
            let (st, ch) = (self.state.clone(), channel.clone());
            IconBtn::new("composer-poll", "poll", 40., 22.)
                .tooltip(t("Create poll").into_owned())
                .build()
                .on_click(move |_, window, cx| {
                    crate::ui::modals::poll::open_create_poll(window, cx, &st, &ch);
                })
        });
        let extras = can_send.then(|| {
            let w = weak.clone();
            let emoji_open = self
                .picker
                .as_ref()
                .is_some_and(|(_, t, _)| *t == PickerTarget::Composer);
            // no tooltip while its picker is open: it would sit over the picker
            let emoji = IconBtn::new("composer-emoji", "smiley", 40., 22.)
                .feel(crate::ui::kit::alive::Feel::lift())
                .aria_label(t("Open emoji picker").into_owned());
            let emoji = if emoji_open {
                emoji.colors(tokens::icon_active(), tokens::icon_active())
            } else {
                emoji.tooltip(t("Open emoji picker").into_owned())
            };
            // everything that can be started here: activities and apps
            let launcher =
                crate::ui::room_apps::shelf::offers(self.state.read(cx), &channel).then(|| {
                    let open = crate::ui::room_apps::shelf::is_open(&channel, cx);
                    let words = crate::ui::room_apps::shelf::label(self.state.read(cx), &channel);
                    let button =
                        IconBtn::new("composer-launcher", crate::ui::room_apps::SIGN, 40., 22.)
                            .feel(crate::ui::kit::alive::Feel::lift());
                    let button = if open {
                        button
                            .aria_label(words)
                            .colors(tokens::icon_active(), tokens::icon_active())
                    } else {
                        button.tooltip(words)
                    };
                    let (st, ch, back) = (
                        self.state.clone(),
                        channel.clone(),
                        self.composer.read(cx).focus_handle(cx),
                    );
                    button.build().on_click(move |_, window, cx| {
                        crate::ui::room_apps::shelf::toggle(&st, &ch, back.clone(), window, cx)
                    })
                });
            // SilentMark: `@silent` typed; pressing it takes the word out
            let text = self.composer.read(cx).value().to_string();
            let composer = self.composer.downgrade();
            // pressing it turns "Send silently" off (`setDraft({ silent: false })`)
            // and takes a typed `@silent` out
            let (silent_ch, silent_view) = (channel.clone(), weak.clone());
            let silent = crate::ui::message_extras::silent_mark(
                draft_silent(&channel),
                &text,
                move |window, cx| {
                    set_draft_silent(&silent_ch, false);
                    silent_view.update(cx, |_, cx| cx.notify()).ok();
                    composer
                        .update(cx, |s, cx| {
                            let v = s.value().to_string();
                            if crate::ui::message_extras::typed_silent(&v) {
                                let rest = v.get(7..).unwrap_or_default().trim_start().to_owned();
                                s.set_value(rest, window, cx);
                            }
                            cx.notify();
                        })
                        .ok();
                    // the emoji and names after it keep their look
                    silent_view
                        .update(cx, |this, cx| {
                            crate::ui::messages::composer_emoji::sync(
                                &this.composer,
                                &this.state,
                                this.channel.as_deref(),
                                cx,
                            )
                        })
                        .ok();
                },
            );
            // ScheduledMark: this channel's scheduled messages
            let (count, failed) = scheduled_count(&channel, cx);
            let (st_s, ch_s) = (self.state.clone(), channel.clone());
            let scheduled =
                crate::ui::message_extras::scheduled_mark(count, failed, move |window, cx| {
                    crate::ui::modals::schedule::open_scheduled_messages(window, cx, &st_s, &ch_s);
                    ensure_scheduled(&st_s, true, cx);
                });
            crate::ui::kit::hrow()
                .flex_none()
                .children(scheduled)
                .children(silent)
                .children(poll_button)
                // GIF / sticker sides of the media picker (messages/media_picker.rs)
                .when(!compact || !can_upload, |d| {
                    d.child(
                        IconBtn::new("composer-gif", "gif", 40., 22.)
                            .feel(crate::ui::kit::alive::Feel::lift())
                            .tooltip(t("Open GIF picker").into_owned())
                            .build()
                            .on_click({
                                let (st, ch) = (self.state.clone(), channel.clone());
                                move |_, window, cx| {
                                    crate::ui::messages::media_picker::toggle(
                                        &st,
                                        &ch,
                                        crate::ui::messages::media_picker::Side::Gif,
                                        window,
                                        cx,
                                    )
                                }
                            }),
                    )
                })
                .when(!compact || !can_upload, |d| {
                    d.child(
                        IconBtn::new("composer-sticker", "sticker", 40., 22.)
                            .feel(crate::ui::kit::alive::Feel::lift())
                            .tooltip(t("Open sticker picker").into_owned())
                            .build()
                            .on_click({
                                let (st, ch) = (self.state.clone(), channel.clone());
                                move |_, window, cx| {
                                    crate::ui::messages::media_picker::toggle(
                                        &st,
                                        &ch,
                                        crate::ui::messages::media_picker::Side::Sticker,
                                        window,
                                        cx,
                                    )
                                }
                            }),
                    )
                })
                .child(emoji.build().on_click(move |_, window, cx| {
                    w.update(cx, |this, cx| {
                        this.toggle_picker(PickerTarget::Composer, window, cx)
                    })
                    .ok();
                }))
                .children(launcher)
                .when(!compact || !can_upload, |d| {
                    d.child(
                        IconBtn::new("composer-mic", "microphone", 40., 22.)
                            .tooltip(t("Record a voice message").into_owned())
                            .build()
                            .on_click({
                                // VoiceRecorder (messages/recorder.rs)
                                let ch = channel.clone();
                                move |_, _, cx| crate::ui::messages::recorder::open(&ch, cx)
                            }),
                    )
                })
        });
        // (G-038) Composition.tsx: the counter from 200 characters before the
        // limit, the "too long" note with "Send as a file" past it
        let typed_text = self.composer.read(cx).value().to_string();
        let long_rules = self.long_rules(cx);
        let typed_len = crate::ui::messages::long_message::message_length(&typed_text);
        let too_long = typed_len > long_rules.max_length;
        let counter =
            crate::ui::messages::long_message::almost_too_long(typed_len, long_rules.max_length)
                .then(|| {
                    div()
                        .flex_none()
                        .w(px(40.))
                        .pt(px(4.))
                        .flex()
                        .justify_center()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if too_long { p.error } else { p.fg_muted })
                        .child(crate::ui::messages::long_message::counter(
                            typed_len,
                            long_rules.max_length,
                        ))
                });
        let too_long_bar = too_long.then(|| {
            let as_file =
                crate::ui::messages::long_message::can_become_file(&typed_text, &long_rules).then(
                    || {
                        let w = weak.clone();
                        div()
                            .id("composer-send-as-file")
                            .flex_none()
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.fg_primary)
                            .text_color(p.fg_primary)
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .hover(|d| d.bg(p.boxed))
                            .on_click(move |_, window, cx| {
                                w.update(cx, |this, cx| {
                                    this.send_as_file(window, cx);
                                })
                                .ok();
                            })
                            .child(t("Send as a file").into_owned())
                    },
                );
            crate::ui::kit::hrow()
                .mb(px(8.))
                .px(px(12.))
                .py(px(8.))
                .gap(px(8.))
                .items_center()
                .rounded(px(10.))
                .bg(p.bg_input)
                .text_color(p.error)
                .child(crate::ui::kit::icon::icon("warning", 18., p.error))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .child(crate::ui::messages::long_message::too_long_text(
                            typed_len,
                            long_rules.max_length,
                        )),
                )
                .children(as_file)
        });
        let slow_blocked =
            crate::ui::messages::slowmode::blocked(&self.state.read(cx).store, &channel);
        let ready = (has_text || has_files) && !too_long && !slow_blocked;
        let send = can_send.then(|| {
            let w = weak.clone();
            let btn = IconBtn::new("composer-send", "paper-plane-tilt", 40., 22.)
                .tooltip(t("Send message").into_owned());
            let on = crate::ui::frame::tok::current().on_accent;
            let btn = if ready {
                btn.colors(on, on).radius(10.)
            } else {
                btn
            };
            div()
                .flex_none()
                .size(px(40.))
                .when(!ready, |d| d.opacity(0.4))
                .child(
                    btn.build_glyph(|g| crate::ui::kit::presence::fly_send(g, cx))
                        .when(ready, |d| {
                            d.bg(tokens::accent_fill()).hover(|d| d.bg(p.accent_hover))
                        })
                        .on_click(move |_, window, cx| {
                            w.update(cx, |this, cx| {
                                // `runActiveCommand`: the send button runs a chosen command too
                                if let Some(ch) = this.channel.clone()
                                    && crate::ui::interactions::picker::run_active(
                                        &this.state,
                                        &ch,
                                        &this.composer,
                                        window,
                                        cx,
                                    )
                                {
                                    return;
                                }
                                let text = this.composer.read(cx).value().to_string();
                                // (G-039) in slowmode: nothing is sent
                                if this.channel.as_deref().is_some_and(|c| {
                                    crate::ui::messages::slowmode::blocked(
                                        &this.state.read(cx).store,
                                        c,
                                    )
                                }) {
                                    return;
                                }
                                // (G-038) too long: it becomes message.txt first
                                if this.too_long(&text, cx) {
                                    this.send_as_file(window, cx);
                                    return;
                                }
                                // (G-049) /shrug, /me…: the text they make
                                let text = match crate::ui::interactions::builtins::apply(&text) {
                                    Some(own) if own.is_empty() => return,
                                    Some(own) => own,
                                    None => text,
                                };
                                this.submit(&text, cx);
                                this.composer
                                    .update(cx, |s, cx| s.set_value("", window, cx));
                            })
                            .ok();
                        }),
                )
        });
        let send = send.map(|send| v_flex().flex_none().child(send).children(counter));

        // the picker floats above the box, at its end; a reaction's beside
        // its message (`top-end`, 6 px off, below it when there is no room)
        let react_at = self.picker.as_ref().and_then(|(_, t, _)| match t {
            PickerTarget::React(id) => self.msg_boxes.borrow().get(id).copied(),
            PickerTarget::Composer => None,
        });
        let picker = self.picker.as_ref().map(|(picker, _, _)| {
            if let Some(msg) = react_at {
                let above = msg.top() - px(6. + picker.read(cx).height()) >= px(8.);
                let x = if rtl {
                    msg.left() + px(16.)
                } else {
                    msg.right() - px(16.)
                };
                let (y, anchor) = match (above, rtl) {
                    (true, false) => (msg.top() - px(6.), gpui::Anchor::BottomRight),
                    (true, true) => (msg.top() - px(6.), gpui::Anchor::BottomLeft),
                    (false, false) => (msg.bottom() + px(6.), gpui::Anchor::TopRight),
                    (false, true) => (msg.bottom() + px(6.), gpui::Anchor::TopLeft),
                };
                return deferred(
                    gpui::anchored()
                        .position(gpui::point(x, y))
                        .anchor(anchor)
                        .snap_to_window_with_margin(px(8.))
                        .child(picker.clone()),
                )
                .with_priority(1);
            }
            // a small window: not against its edge
            let edge = px(if crate::ui::screens::phone() { 10. } else { 0. });
            deferred(
                div()
                    .absolute()
                    .bottom_full()
                    .mb_2()
                    .when(rtl, |d| d.left(edge))
                    .when(!rtl, |d| d.right(edge))
                    .child(picker.clone()),
            )
            .with_priority(1)
        });

        // CompositionInfo.tsx `Bar` (above the box, in the list's last 26 px)
        // (G-039) the slowmode timer at the line's end (`SlowmodeHolder`,
        // margin-inline-start auto): clock, 12 px semibold, muted
        let slowmode = crate::ui::messages::slowmode::label(&self.state.read(cx).store, &channel)
            .map(|(text, tip)| {
                crate::ui::kit::hrow()
                    .id("composer-slowmode")
                    .flex_none()
                    .when(rtl, |d| d.mr_auto())
                    .when(!rtl, |d| d.ml_auto())
                    .gap(px(6.))
                    .items_center()
                    .text_color(p.fg_muted)
                    .child(crate::ui::kit::icon::icon("clock", 16., p.fg_muted))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text),
                    )
                    .tooltip(move |window, cx| {
                        crate::ui::kit::tooltip::tooltip(tip.clone())(window, cx)
                    })
            });
        let typing_bar = (typing_text.is_some() || slowmode.is_some()).then(|| {
            crate::ui::kit::hrow()
                .absolute()
                .bottom_full()
                .left_0()
                .right_0()
                .min_h(px(24.))
                .px(px(16.))
                .gap(px(10.))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_muted)
                // CompositionInfo.tsx `Typing`: the flock rising and falling,
                // the line rising in (zRiseIn 160ms)
                .children(typing_text.map(|text| {
                    crate::ui::kit::presence::rise_in(
                        crate::ui::kit::hrow()
                            .min_w_0()
                            .gap(px(8.))
                            .items_center()
                            .child(crate::ui::kit::presence::flock_dots(
                                "typing-flock",
                                true,
                                p.fg_muted,
                            ))
                            .child(div().min_w_0().truncate().child(text)),
                        "typing-rise",
                        160,
                    )
                }))
                .children(slowmode)
        });

        let paste_view = weak.clone();
        let hover_view = weak.clone();
        let composer_w = self.composer_w.clone();
        let width_probe = gpui::canvas(
            move |b, window, cx| {
                let w = f32::from(b.size.width);
                let old = composer_w.replace(w);
                if (old > 0. && old < 540.) != (w > 0. && w < 540.) {
                    crate::ui::kit::remeasure::redraw(window, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        v_flex()
            .id("composer")
            .flex_none()
            .relative()
            .child(width_probe)
            // the pointer left the messages: no toolbar
            .on_hover(move |hovered, _, cx| {
                if *hovered {
                    hover_view
                        .update(cx, |this, cx| {
                            if this.hovered.take().is_some() {
                                cx.notify();
                            }
                        })
                        .ok();
                }
            })
            .px(px(12.))
            .pb(px(8.))
            .children(typing_bar)
            .children(file_error)
            .children(too_long_bar)
            .children(reply_strip)
            .when_some(banner, |d, (text, editing)| {
                d.child(
                    crate::ui::kit::hrow()
                        .px_3()
                        .py_1()
                        .rounded_t(px(12.))
                        .bg(p.box_top)
                        .text_size(px(13.))
                        .text_color(p.fg_secondary)
                        .child(div().flex_1().child(text))
                        .child(
                            Button::new("cancel-banner")
                                .xsmall()
                                .ghost()
                                .icon(Icon::new(L::X))
                                .on_click(move |_, window, cx| {
                                    weak.update(cx, |this, cx| {
                                        this.reply_to = None;
                                        if editing {
                                            this.editing = None;
                                            this.composer
                                                .update(cx, |s, cx| s.set_value("", window, cx));
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                                }),
                        ),
                )
            })
            .when(has_files, |d| d.child(composer_files::carousel(tiles, p)))
            .child(
                crate::ui::kit::hrow()
                    .items_start()
                    // (lane detailA) one height with the account card beside it
                    .min_h(px(crate::ui::dock::BAR_H))
                    .p(px(7.))
                    .gap(px(2.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(if focused {
                        p.accent
                    } else {
                        tokens::dock_border()
                    })
                    .bg(tokens::sheen(tokens::dock_bg()))
                    .text_color(p.fg_primary)
                    .when(!can_send, |d| d.opacity(0.6))
                    .children(add_button)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            // (lane detailA) one line fills the 40 px of the
                            // buttons: the input is 38.4 (8 + 22.4 + 8), so 0.8
                            // above and below; was 4, which made the box 62
                            // beside the 56 account card
                            .py(px(0.8))
                            // the editor's text starts 6 px in (the input
                            // keeps 10 px of its own)
                            .when(!rtl, |d| d.ml(px(-4.)))
                            .when(rtl, |d| d.mr(px(-4.)))
                            .text_size(px(16.))
                            .line_height(px(22.4))
                            // Up in an empty box edits your last message; Escape drops
                            // a reply or file, else jumps to the newest (the box's own
                            // MoveUp / Escape come after these)
                            .capture_action(cx.listener(
                                |this, _: &gpui_component::input::MoveUp, window, cx| {
                                    if this.composer.read(cx).value().is_empty()
                                        && this.edit_last_own(window, cx)
                                    {
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .capture_action(cx.listener(
                                |this, _: &gpui_component::input::MovePageUp, _, cx| {
                                    if this.page_conversation("PageUp", false, cx) {
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .capture_action(cx.listener(
                                |this, _: &gpui_component::input::MovePageDown, _, cx| {
                                    if this.page_conversation("PageDown", false, cx) {
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .capture_action(cx.listener(
                                |this, _: &gpui_component::input::Escape, window, cx| {
                                    if this.composer_escape(window, cx) {
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .capture_action(move |_: &Paste, _, cx| {
                                let took = paste_view
                                    .update(cx, |this, cx| this.paste_files(cx))
                                    .unwrap_or(false);
                                if took {
                                    cx.stop_propagation();
                                }
                            })
                            .child(
                                Textarea::new(&self.composer)
                                    .token(crate::ui::messages::composer_emoji::render)
                                    .appearance(false)
                                    .disabled(!can_send)
                                    .text_size(px(16.))
                                    .line_height(px(22.4)),
                            ),
                    )
                    .children(extras)
                    .children(send),
            )
            .children(picker)
            .children(crate::ui::messages::media_picker::overlay(&channel, cx))
            .children(crate::ui::room_apps::shelf::overlay(&channel, dialog, cx))
            .into_any_element()
    }
}

/// `Attachment.tsx` `AttachmentContainer` with `FileInfo.tsx` inside, and
/// for text files `TextFile.tsx`'s preview and footer.
#[allow(clippy::too_many_arguments)]
fn attachment_card(
    id: &str,
    ix: usize,
    f: &v0::File,
    original: String,
    text: bool,
    preview: Option<TextPreview>,
    open: bool,
    p: &Palette,
    cx: &Context<ChatView>,
) -> AnyElement {
    let kind = match &f.metadata {
        v0::Metadata::Image { .. } => "image",
        v0::Metadata::Video { .. } => "video-camera",
        v0::Metadata::Audio { .. } => "music-note",
        v0::Metadata::Text => "file-text",
        _ => "file",
    };
    let open_url = original.clone();
    let info = crate::ui::kit::hrow()
        .gap(px(8.))
        .min_w_0()
        .child(
            div()
                .flex_none()
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(kind, 20., tokens::icon_neutral())),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .id(SharedString::from(format!("file-name:{id}:{ix}")))
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.fg_primary)
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            super::link_open::open_file_link(&open_url, window, cx)
                        })
                        .child(f.filename.clone()),
                )
                .when(f.size > 0, |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.fg_muted)
                            .child(human_size(f.size)),
                    )
                }),
        )
        .child(
            // (media lane) saved into Downloads, as the desktop app does
            // (`media::download`); the share done shows on the button
            crate::media::download::button(
                SharedString::from(format!("file-dl:{id}:{ix}")),
                original.clone(),
                f.filename.clone(),
                32.,
                20.,
                tokens::icon_muted(),
            ),
        );

    let body = text.then(|| {
        let fid = f.id.clone();
        let pre = div()
            .flex()
            .flex_col()
            .py(px(8.))
            .px(px(10.))
            .rounded(px(6.))
            .bg(p.bg_app)
            .text_color(p.fg_secondary)
            .text_size(px(13.))
            .line_height(px(18.))
            .font_family(crate::ui::reading::code_font())
            // code stays left to right in Arabic too (the web's `pre` is LTR)
            .text_left()
            .overflow_hidden()
            .when(!open, |d| d.max_h(px(PREVIEW_LINES as f32 * 18. + 16.)))
            .when(open, |d| d.max_h(px(480.)));
        let (pre, footer) = match preview {
            Some(TextPreview::Ready {
                head,
                full,
                lines,
                foldable,
            }) => {
                let count = zrzur_i18n::t_args(
                    "{count, plural, one {# line} other {# lines}}",
                    &[("count", zrzur_i18n::Arg::Int(lines as i64))],
                );
                let weak = cx.weak_entity();
                let toggle = foldable.then(|| {
                    div()
                        .id(SharedString::from(format!("file-fold:{id}:{ix}")))
                        .py(px(2.))
                        .px(px(6.))
                        .ml(px(-6.))
                        .rounded(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_secondary)
                        .cursor_pointer()
                        .hover(|d| d.bg(p.boxed))
                        .on_click(move |_, _, cx| {
                            let fid = fid.clone();
                            weak.update(cx, |this, cx| {
                                if !this.previews_open.remove(&fid) {
                                    this.previews_open.insert(fid);
                                }
                                this.list.remeasure();
                                cx.notify();
                            })
                            .ok();
                        })
                        .child(if open {
                            t("Collapse").into_owned()
                        } else {
                            t("Expand").into_owned()
                        })
                });
                (
                    pre.child(
                        div()
                            .w_full()
                            .text_left()
                            .child(if open { full } else { head }),
                    ),
                    Some(
                        crate::ui::kit::hrow()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.fg_muted)
                            .children(toggle)
                            .child(count),
                    ),
                )
            }
            Some(TextPreview::Failed) => (
                pre.items_center()
                    .child(t("Could not load the file. Try again").into_owned()),
                None,
            ),
            _ => (
                pre.items_center()
                    .child(Spinner::new().small().color(p.fg_muted)),
                None,
            ),
        };
        v_flex().gap(px(8.)).child(pre).children(footer)
    });

    v_flex()
        .id(SharedString::from(format!("file:{id}:{ix}")))
        .gap(px(8.))
        .py(px(8.))
        .px(px(12.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tokens::box_bg())
        .border_1()
        .border_color(tokens::box_border())
        .overflow_hidden()
        .when(text, |d| d.w(px(420.)).max_w_full())
        .when(!text, |d| d.max_w(px(420.)).self_start())
        .child(info)
        .children(body)
        .into_any_element()
}

/// `MessageDivider.tsx`: a line, the date, a line.
/// `MessageDivider unread`: the accent line, then "New" with the flock
/// dots at its end (`--z-accent-text`, 12/16 600).
fn unread_divider(id: &str, p: &Palette) -> AnyElement {
    crate::ui::kit::hrow()
        .mt(px(16.))
        .mx(px(16.))
        .mb(px(8.))
        .gap(px(8.))
        // zLineGrow 360ms standard from "New" outward (lane motion); the
        // word fades in after 120 ms (zFadeIn 300ms ease-out)
        .child({
            let (accent, rtl) = (p.accent, super::is_rtl());
            div()
                .flex_1()
                .h(px(1.))
                .relative()
                .child(crate::ui::kit::presence::css_once(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .bg(accent)
                        .when(rtl, |d| d.left_0())
                        .when(!rtl, |d| d.right_0()),
                    SharedString::from(format!("unread-line:{id}")),
                    360,
                    crate::ui::kit::presence::Curve::Standard,
                    |d, t| d.w(gpui::relative(t)),
                ))
        })
        .child(crate::ui::kit::presence::css_once(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(6.))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.accent_text)
                // the web's `<FlockDots />` here is still (no `moving`); a
                // looping one redrew the whole window every frame (perffix:
                // ~120 renders/s, a full core, on an unread DM)
                .child(crate::ui::kit::presence::flock_dots(
                    SharedString::from(format!("unread-flock:{id}")),
                    false,
                    p.accent_text,
                ))
                .child(t("New").into_owned()),
            SharedString::from(format!("unread-word:{id}")),
            420,
            crate::ui::kit::presence::Curve::Linear,
            |d, t| {
                // 120 ms wait, then 300 ms ease-out
                let k = ((t * 420. - 120.) / 300.).clamp(0., 1.);
                d.opacity(crate::ui::kit::presence::Curve::EaseOut.ease(k))
            },
        ))
        .into_any_element()
}

fn message_divider(label: &str, p: &Palette) -> AnyElement {
    crate::ui::kit::hrow()
        .mt(px(16.))
        .mx(px(16.))
        .mb(px(8.))
        .gap(px(8.))
        .child(div().flex_1().h(px(1.)).bg(p.border_soft))
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .child(label.to_owned()),
        )
        .child(div().flex_1().h(px(1.)).bg(p.border_soft))
        .into_any_element()
}

/// Channel title for headers and the composer.
pub fn channel_title(s: &AppState, channel: &str) -> String {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, .. }) => format!("#{name}"),
        _ => channel_name(s, channel),
    }
}

/// The channel's own name, as the web's header and composer show it
/// (`Message General`, no `#`).
pub fn channel_name(s: &AppState, channel: &str) -> String {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
        Some(v0::Channel::Group { name, .. }) => name.clone(),
        Some(v0::Channel::SavedMessages { .. }) => t("Saved notes").into_owned(),
        Some(c @ v0::Channel::DirectMessage { .. }) => s
            .store
            .dm_partner(c)
            .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// The web's `<Time format="calendar">` (dayjs calendar): "Today at 22:42",
/// "Yesterday at …", "Last Monday at …", else the date.
pub fn calendar_time(id: &str) -> String {
    calendar_ms(time::ulid_ms(id)).unwrap_or_else(|| time::message_time(id))
}

/// The weekday names of the app's language (it was always English)
fn day_locale() -> chrono::Locale {
    use zrzur_i18n::Locale as L;
    match zrzur_i18n::locale() {
        L::Ar => chrono::Locale::ar_SA,
        L::De => chrono::Locale::de_DE,
        L::Fr => chrono::Locale::fr_FR,
        L::Es => chrono::Locale::es_ES,
        L::Ru => chrono::Locale::ru_RU,
        L::ZhHans => chrono::Locale::zh_CN,
        _ => chrono::Locale::en_US,
    }
}

/// dayjs's `L` in the app's language: 05/12/2026 in English (the web's
/// English is the British one, its long dates too), 05.12.2026 in
/// German and Russian, 05/12/2026 in French and Spanish, 2026/12/05 in
/// Chinese, 5/12/2026 in Arabic
fn numeric_date(y: i32, m: u32, d: u32) -> String {
    use zrzur_i18n::Locale as L;
    match zrzur_i18n::locale() {
        L::De | L::Ru => format!("{d:02}.{m:02}.{y}"),
        L::ZhHans => format!("{y}/{m:02}/{d:02}"),
        L::Ar => format!("{d}/{m}/{y}"),
        _ => format!("{d:02}/{m:02}/{y}"),
    }
}

/// [`calendar_time`] for a time in Unix milliseconds.
pub fn calendar_ms(ms: i64) -> Option<String> {
    use chrono::{Datelike, Local, TimeZone};
    let t0 = Local.timestamp_millis_opt(ms).single()?;
    let today = Local::now().date_naive();
    let days = (today - t0.date_naive()).num_days();
    let pattern = match days {
        0 => t("[Today at] LT").into_owned(),
        1 => t("[Yesterday at] LT").into_owned(),
        2..=6 => t("[Last] dddd [at] LT").into_owned(),
        _ => t("L").into_owned(),
    };
    // dayjs tokens: [literal], LT, dddd, L
    let mut out = String::new();
    let mut rest = pattern.as_str();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('[') {
            let end = r.find(']').unwrap_or(r.len());
            out.push_str(&r[..end]);
            rest = r.get(end + 1..).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("LT") {
            out.push_str(&t0.format("%H:%M").to_string());
            rest = r;
        } else if let Some(r) = rest.strip_prefix("dddd") {
            out.push_str(&t0.format_localized("%A", day_locale()).to_string());
            rest = r;
        } else if let Some(r) = rest.strip_prefix('L') {
            out.push_str(&numeric_date(t0.year(), t0.month(), t0.day()));
            rest = r;
        } else {
            let c = rest.chars().next().unwrap_or_default();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    Some(out)
}

fn role_colour(s: &AppState, server: &str, user: &str) -> Option<gpui::Hsla> {
    let member = s.store.member(server, user)?;
    let srv = s.store.servers.get(server)?;
    member
        .roles
        .iter()
        .filter_map(|r| srv.roles.get(r))
        .filter(|r| r.colour.is_some())
        .min_by_key(|r| r.rank)
        .and_then(|r| css_colour(r.colour.as_deref()?))
        .map(crate::ui::profile::tone::on_page)
}

/// Every `#rrggbb` / `#rgb` colour of a CSS colour, in order: one for a
/// plain colour, the stops of a gradient (its angle and positions are not
/// read: names run left to right, as the web clips the gradient to the text)
pub fn css_colours(css: &str) -> Vec<gpui::Hsla> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(at) = rest.find('#') {
        let tail = &rest[at..];
        if let Some(c) = css_colour(tail) {
            out.push(c);
        }
        rest = &rest[at + 1..];
    }
    out
}

/// Role colours are CSS; plain `#rrggbb` is used, gradients take their
/// first colour ([`css_colours`] gives them all).
pub fn css_colour(css: &str) -> Option<gpui::Hsla> {
    let hash = css.find('#')?;
    let hex: String = css[hash + 1..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    let v = match hex.len() {
        6 => u32::from_str_radix(&hex, 16).ok()?,
        3 => {
            let c: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
            (c[0] * 17) << 16 | (c[1] * 17) << 8 | (c[2] * 17)
        }
        _ => return None,
    };
    Some(gpui::rgb(v).into())
}

/// `mediaSize.ts` `fitMessageMedia`: at least 160×120, at most 420 a side.
pub(crate) fn fit_message_media(meta: &v0::Metadata) -> (f32, f32) {
    let (w, h) = match meta {
        v0::Metadata::Image { width, height, .. } => (*width as f32, *height as f32),
        v0::Metadata::Video { width, height, .. } => (*width as f32, *height as f32),
        _ => return (160., 120.),
    };
    if w <= 0. || h <= 0. {
        return (160., 120.);
    }
    let minimum = 1f32.max(160. / w).max(120. / h);
    let scale = minimum.min(420. / w).min(420. / h);
    (w * scale, h * scale)
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `appearance:compact_mode` (settings > Advanced)
fn compact_mode() -> bool {
    crate::logic::stores()
        .lock()
        .settings
        .get_bool("appearance:compact_mode")
        .unwrap_or(false)
}

fn human_size(bytes: isize) -> String {
    composer_files::human_size(bytes.max(0) as u64)
}

fn system_text(s: &AppState, m: &v0::SystemMessage, server: Option<&str>) -> String {
    use v0::SystemMessage as S;
    let n = |id: &str| crate::ui::people::name_in(&s.store, id, server);
    match m {
        S::Text { content } => content.clone(),
        S::UserAdded { id, by } => tf("{0} was added by {1}", &[arg(n(id)), arg(n(by))]),
        S::UserRemove { id, by } => tf("{0} was removed by {1}", &[arg(n(id)), arg(n(by))]),
        S::UserJoined { id } => tf("{0} joined", &[arg(n(id))]),
        S::UserLeft { id } => tf("{0} left", &[arg(n(id))]),
        S::UserKicked { id } => tf("{0} was kicked", &[arg(n(id))]),
        S::UserBanned { id } => tf("{0} was banned", &[arg(n(id))]),
        S::ChannelRenamed { by, .. } => tf("{0} renamed the channel", &[arg(n(by))]),
        S::ChannelDescriptionChanged { by } => {
            tf("{0} changed the channel description", &[arg(n(by))])
        }
        S::ChannelIconChanged { by } => tf("{0} changed the channel icon", &[arg(n(by))]),
        _ => String::new(),
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = gpui_component::WindowExt::has_active_dialog(window, cx);
        crate::ui::messages::scroll_perf::frame_start();
        // the cards get smaller in a small room: measured again
        let room = super::embeds::card_room(self.view_w.get());
        super::embeds::set_chat_room(room);
        let scale = super::embeds::card_scale(room);
        if std::mem::replace(&mut self.card_scale, scale) != scale {
            self.list.remeasure();
        }
        // (scrolling) the scrollbar and the keys move the list without a wheel
        // event: near the top the older page loads, as when scrolled there
        // (not again after a failed page: that waits for "Try again")
        if !self.rows.is_empty()
            && self.list.logical_scroll_top().item_ix < 5
            && self
                .channel
                .as_deref()
                .is_none_or(|c| crate::ui::messages::load_failure::get(c).is_none())
        {
            self.load_older(cx);
        }
        let p = colors(cx);
        // lane msgx: the voice recorder sends through this view (sendVoice)
        crate::ui::messages::recorder::register(cx.weak_entity(), cx);
        // (members) the server's member list loads when its channel opens
        // (TextChannel.tsx `syncMembers`), here too for a side window's
        // channel and again after a reconnect
        if let Some(ch) = self.channel.clone()
            && self.state.read(cx).member_sync_wanted(&ch).is_some()
        {
            self.state.update(cx, |s, _| s.sync_members_for(&ch));
        }
        let viewer = self.viewer.as_ref().map(|v| {
            let weak = cx.weak_entity();
            image_viewer::render(v, &self.viewer_focus, &p, window, move |window, cx| {
                weak.update(cx, |this, cx| this.close_viewer(window, cx))
                    .ok();
            })
        });
        let Some(channel) = self.channel.clone() else {
            return v_flex().size_full().bg(p.bg_chat).into_any_element();
        };
        // a mature channel the person has not confirmed: the age gate only
        if let Some(g) = crate::ui::gates::age_gate(&self.state, &channel, window, cx) {
            return g;
        }
        // the header's search field (SearchBox.tsx), kept on the channel
        match &self.search {
            Some(b) => b.update(cx, |b, _| b.set_channel(channel.clone())),
            None => {
                let (st, ch) = (self.state.clone(), channel.clone());
                self.search = Some(cx.new(|cx| {
                    crate::ui::panels::search::SearchBox::new(st, ch, String::new(), window, cx)
                }));
            }
        }
        // a forum channel shows its posts in place of the messages
        let is_forum = matches!(
            self.state.read(cx).store.channels.get(&channel),
            Some(v0::Channel::TextChannel { forum: Some(_), .. })
        );
        let forum = if is_forum {
            if self.forum.as_ref().is_none_or(|(c, _)| c != &channel) {
                let (st, ch) = (self.state.clone(), channel.clone());
                self.forum = Some((
                    channel.clone(),
                    cx.new(|cx| crate::ui::forum::ForumView::new(st, ch, window, cx)),
                ));
            }
            self.forum.as_ref().map(|(_, v)| v.clone())
        } else {
            self.forum = None;
            None
        };
        // (dev) `skeleton-hold on` keeps the placeholders up for a look
        let loading = self.state.read(cx).store.messages.get(&channel).is_none()
            || crate::ui::kit::skeleton::held();
        // (G-043) a page that failed: "Couldn't load messages." and "Try again"
        let failure = crate::ui::messages::load_failure::get(&channel);
        let initial_failure = (failure == Some(crate::ui::messages::load_failure::Side::Initial))
            .then(|| crate::ui::messages::load_failure::element(&self.state, &channel, true));
        let older_failure =
            (failure == Some(crate::ui::messages::load_failure::Side::Older)).then(|| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bg(p.bg_chat)
                    .child(crate::ui::messages::load_failure::element(
                        &self.state,
                        &channel,
                        false,
                    ))
            });
        let header = self.render_header(&p, window, cx);
        let server = self.state.read(cx).current_server().map(str::to_owned);
        // MessageBox's neighbours: the rules gate, a bot's Start bar, the
        // command list, a message request; a selection or a stopped bot
        // takes the box's place
        let rules_locked = server
            .as_deref()
            .is_some_and(|sv| crate::ui::gates::must_accept_rules(self.state.read(cx), sv));
        let rules = server
            .as_deref()
            .and_then(|sv| crate::ui::gates::rules_gate(&self.state, sv, cx));
        let start_bar = crate::ui::interactions::bot_start_bar(&self.state, &channel, cx);
        // CommandPicker / CommandBar over the message box (interactions/picker.rs);
        // a clicked command mention starts there too
        let picker = crate::ui::interactions::picker::render(
            &self.state,
            &channel,
            &self.composer,
            window,
            cx,
        );
        // `isUnder18()`: the account's age from `GET /auth/account/`
        // (`age.mature_access` "minor"; the native app has no `band`)
        if dm_like_request(&self.state, &channel, cx) && !self.age_asked {
            self.age_asked = true;
            crate::ui::gates::refresh_age(&self.state, cx);
        }
        let minor = crate::ui::gates::mature_access(cx) == crate::ui::gates::Mature::Minor;
        ensure_scheduled(&self.state, false, cx);
        // (lane functest) only for a pending request, as the web's
        // `<Show when={isPendingRequest(channel)}>` (was: on every DM, friends
        // included, with the message box replaced by Accept/Block/Report)
        let pending = {
            let s = self.state.read(cx);
            s.store
                .channels
                .get(&channel)
                .is_some_and(|c| crate::ui::requests::is_pending_request(s, c))
        };
        let request = if pending {
            crate::ui::message_extras::message_request_banner(&self.state, &channel, minor, cx)
        } else {
            None
        };
        // (lane e2ee) `EncryptionBar` above the message box of an encrypted chat while locked
        let e2ee_bar = crate::e2ee::bar(&self.state, &channel, cx);
        let replaced = crate::ui::message_extras::selection_bar(&self.state, &channel, cx)
            .or_else(|| crate::ui::interactions::bot_stopped(&self.state, &channel, cx));
        let composer = match replaced {
            Some(el) => el,
            // (Maher 2026-12-15) a message request takes the message box's
            // place: no typing until Accept, the Shield box sits where the
            // box was
            None if request.is_some() => div().into_any_element(),
            None if rules_locked => div().into_any_element(),
            None if self.box_off.is_some() => {
                box_notice(self.box_off.clone().unwrap_or_default(), 16.)
            }
            // VoiceRecorder docked in the message box's place (messages/recorder.rs)
            None if crate::ui::messages::recorder::is_open(&channel, cx) => {
                crate::ui::messages::recorder::dock(&self.state, &channel, &p, cx)
                    .unwrap_or_else(|| div().into_any_element())
            }
            None => self.render_composer(&p, dialog, window, cx),
        };
        // the bots' private answers and commands on their way are rows at the
        // end of the list (`Row::Interaction`): built again when they change
        {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            crate::ui::interactions::timeline_entries(&channel, cx).hash(&mut h);
            let seen = h.finish();
            if self.ix_seen != seen {
                self.ix_seen = seen;
                self.rebuild(cx);
            }
        }
        let beside = crate::ui::panels::beside(&channel, cx);
        // (lane screens) TextChannel.tsx `overlaySidebar`: below the desktop
        // layout (or in a narrow view) the panels lie over the conversation
        let overlay = crate::ui::screens::overlay_panels(self.view_w.get());
        // TextChannel.tsx `split`: on desktop a thread, pins, threads or
        // search open as a card of their own on the right, from the top of
        // the window, and take the member list's place (`!besidePanel()`)
        let split = beside.is_some() && !overlay && !self.bare;
        let want_members = if overlay {
            crate::ui::screens::members_overlay()
        } else {
            members_shown(cx) && !split && !is_forum
        };
        // (lane motion) MotionPresence area "panels", appear=false: it
        // slides in and out from the end when toggled, not on arrival
        let members = crate::ui::kit::presence::presence(
            "members-panel-motion",
            want_members.then_some(()),
            crate::ui::kit::motion::MotionArea::Panels,
            false,
            window,
            cx,
        )
        .and_then(|(_, frame)| {
            let panel = super::members::panel(&self.state, &channel, cx)?;
            Some(
                frame
                    .apply(div().flex_none().h_full().flex())
                    .child(panel)
                    .into_any_element(),
            )
        });
        let rtl = super::is_rtl();
        let dm_like = matches!(
            self.state.read(cx).store.channels.get(&channel),
            Some(v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. })
        );
        // (0072) an activity of this chat has the same fixed place, under the
        // call where there is one: the stage of the one you are in, else the line
        let playing = if self.bare {
            None
        } else {
            crate::ui::activity::chat::above(&self.state, &channel, cx.entity_id(), window, cx)
        };
        let (activity, low) = playing.map_or((None, false), |(el, stage)| (Some(el), stage));
        let call = if dm_like {
            crate::ui::voice::dm_call::render(&self.state, &channel, low, window, cx)
        } else {
            None
        };
        // JumpToBottom / NewMessages (messages/bars.rs)
        let (jump_bar, new_bar) = if is_forum || loading {
            (None, None)
        } else {
            (
                crate::ui::messages::bars::jump_to_bottom(
                    &self.state,
                    &channel,
                    &self.list,
                    &p,
                    cx,
                ),
                crate::ui::messages::bars::new_messages(&self.state, &channel, &self.list, &p, cx),
            )
        };
        // AutoComplete above the message box (messages/autocomplete.rs)
        // (the command bar suggests its values itself)
        let ac_popup = if crate::ui::interactions::picker::bar_open(&self.composer, cx) {
            crate::ui::messages::autocomplete::hide(cx);
            None
        } else {
            crate::ui::messages::autocomplete::popup(
                &self.state,
                &channel,
                &self.composer,
                window,
                cx,
            )
        };

        // TextChannel.tsx: the header over the whole width, then the
        // conversation and the member sidebar side by side
        let bare = self.bare;
        // nothing has the keys (a dialog closed, the app just opened): the
        // conversation takes them, so typing goes to the composer
        if window.focused(cx).is_none() && self.viewer.is_none() {
            self.chat_focus.focus(window, cx);
        }
        // (lane screens) the panels over the conversation, at its end side
        // (TextChannel.tsx `sidebar({ overlay: true })`, the whole width on phones)
        let phone = crate::ui::screens::phone();
        let over = |el: AnyElement| -> AnyElement {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .when(phone, |d| d.left_0().right_0())
                .when(!phone && rtl, |d| d.left_0())
                .when(!phone && !rtl, |d| d.right_0())
                .max_w_full()
                .flex()
                .when(phone, |d| d.justify_center())
                .bg(p.bg_chat)
                .shadow_lg()
                .overflow_hidden()
                .child(el)
                .into_any_element()
        };
        let (beside, members) = if overlay && !bare {
            (
                beside.map(|b| over(b.into_any_element())),
                members.map(over),
            )
        } else {
            (beside.map(|b| b.into_any_element()), members)
        };
        let view_w = self.view_w.clone();
        let view_probe = gpui::canvas(
            move |b, window, cx| {
                let w = f32::from(b.size.width);
                let old = view_w.replace(w);
                if (old > 0. && old < 720.) != (w > 0. && w < 720.)
                    || super::embeds::card_scale(super::embeds::card_room(old))
                        != super::embeds::card_scale(super::embeds::card_room(w))
                {
                    crate::ui::kit::remeasure::redraw(window, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        // with a panel beside it (`split`): the channel is a card of its own
        // (`Column beside`: rounded only where it meets the panel, the
        // shell's surface), the panel the other card, and the 8 px gap
        // between them in the rail's colour (`Split beside`)
        let (split_panel, beside) = if split {
            (beside, None)
        } else {
            (None, beside)
        };
        let kit_tokens = crate::ui::kit::tokens(cx);
        let column_radius = px(16.);
        // GPUI clips children to a rectangle, never to the card's rounded
        // corners: the header's fill painted the channel card's top corner
        // beside the panel square while the panel's facing corner was
        // round. A mask in the gap's colour, drawn over both cards, rounds
        // the two facing corners (top and bottom) the same way.
        let rail = kit_tokens.bg_rail;
        let facing_mask = move |left: bool| {
            const BLEED: f32 = 16.;
            let r = px(16. + BLEED);
            let mask = div()
                .absolute()
                .top(px(-BLEED))
                .left(px(-BLEED))
                .right(px(-BLEED))
                .bottom(px(-BLEED))
                .border(px(BLEED))
                .border_color(rail);
            if left {
                mask.rounded_tl(r).rounded_bl(r)
            } else {
                mask.rounded_tr(r).rounded_br(r)
            }
        };
        let split_panel = split_panel.map(|b| {
            // the panel sits at the end: its facing side is the start
            div()
                .relative()
                .flex_none()
                .h_full()
                .overflow_hidden()
                .child(b)
                .child(facing_mask(!rtl))
                .into_any_element()
        });
        let column = v_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(split, |d| {
                d.bg(kit_tokens.bg_shell)
                    .overflow_hidden()
                    .when(!rtl, |d| {
                        d.rounded_tr(column_radius).rounded_br(column_radius)
                    })
                    .when(rtl, |d| {
                        d.rounded_tl(column_radius).rounded_bl(column_radius)
                    })
            })
            .when(!bare, |d| d.child(header))
            .child(
                crate::ui::kit::hrow()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .children(call)
                            .children(activity)
                            .children(new_bar)
                            .child(if let Some(forum) = forum {
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .child(forum)
                                    .into_any_element()
                            } else if loading {
                                // HistoryScroller's Placeholders: rows of
                                // messages from the bottom, shimmering, laid
                                // out like the rows that replace them (their
                                // 12 px sides, the last row's 26 px below)
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .px(px(12.))
                                    .pb(px(26.))
                                    .child(crate::ui::kit::skeleton::messages(
                                        "history-skeleton",
                                        30,
                                        true,
                                        cx,
                                    ))
                                    .into_any_element()
                            } else {
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    // a press in the conversation takes the keys from the
                                    // composer (a browser blurs the editor the same way),
                                    // unless it went into the message being edited
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            let editing =
                                                this.edit_box.as_ref().is_some_and(|(ed, _)| {
                                                    ed.read(cx).focus_handle(cx).is_focused(window)
                                                });
                                            if !editing {
                                                this.chat_focus.focus(window, cx);
                                            }
                                        }),
                                    )
                                    .child(
                                        list(
                                            self.list.clone(),
                                            cx.processor(|this, ix, window, cx| {
                                                // the rows' pictures in the app's bounded cache (image_cache.rs)
                                                crate::ui::messages::scroll_perf::row(|| {
                                                    let row = this.render_row(ix, window, cx);
                                                    crate::image_cache::held(row, cx)
                                                })
                                            }),
                                        )
                                        .flex_1()
                                        .w_full(),
                                    )
                                    // (scrolling) the history's scrollbar: drag it through
                                    // the whole history held (ui/scrolling.rs)
                                    .child(crate::ui::scrolling::bar(&self.list, "chat-scrollbar"))
                                    .children(older_failure)
                                    .into_any_element()
                            })
                            .when(!is_forum, |d| {
                                d.children(rules)
                                    .children(start_bar)
                                    .children(picker)
                                    .children(request)
                                    // (lane motion, functest row 10) the bar floats over the
                                    // list's last 29 px instead of taking them: in the flow it
                                    // shrank the list when it appeared (a menu or the picker
                                    // opening ends tail-follow) and the messages jumped 29 px
                                    .children(jump_bar.map(|bar| {
                                        div().relative().w_full().h(px(0.)).child(
                                            div()
                                                .absolute()
                                                .bottom_0()
                                                .left_0()
                                                .right_0()
                                                .child(bar),
                                        )
                                    }))
                                    .children(ac_popup)
                                    .children(e2ee_bar)
                                    .children(initial_failure)
                                    .children(self.above_box.clone().map(|n| box_notice(n, 12.)))
                                    .child(composer)
                            }),
                    )
                    .children(beside.filter(|_| !bare))
                    .children(members.filter(|_| !bare)),
            )
            // the channel card's facing side is its end
            .when(split, |d| d.child(facing_mask(rtl)));
        crate::ui::kit::hrow()
            .relative()
            .child(view_probe)
            .size_full()
            .bg(if split { kit_tokens.bg_rail } else { p.bg_chat })
            .when(split, |d| d.gap(px(8.)))
            .track_focus(&self.chat_focus)
            .on_key_down(cx.listener(Self::on_key))
            .child(column)
            .children(split_panel)
            .children(viewer)
            // FileDropAnywhereCollector's dimmed screen (messages/drop.rs)
            .relative()
            .child(crate::ui::messages::drop::overlay(cx))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().to_vec(), cx)
            }))
            // the dimmed screen above is the only drag look, as the web
            .children(crate::ui::messages::scroll_perf::probe())
            .into_any_element()
    }
}

/// Drops the `<0>…</0>` marks of a rich catalogue text (bold names on the web).
fn untag(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j)
                if rest[i + 1..i + j]
                    .trim_start_matches('/')
                    .chars()
                    .all(|c| c.is_ascii_digit()) =>
            {
                rest = &rest[i + j + 1..]
            }
            _ => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// What can be done with one message, for its menu and toolbar.
#[derive(Clone)]
struct MessageActions {
    view: WeakEntity<ChatView>,
    state: Entity<AppState>,
    channel: String,
    id: String,
    text: String,
    mine: bool,
    can_delete: bool,
    can_react: bool,
    can_forward: bool,
    /// (lane features) the emoji picker is open: the tools show no tooltip
    /// (the web's tooltip closes when its popover opens)
    quiet: bool,
}

impl MessageActions {
    fn react(&self, window: &mut Window, cx: &mut gpui::App) {
        let id = self.id.clone();
        self.view
            .update(cx, |this, cx| {
                this.toggle_picker(PickerTarget::React(id), window, cx)
            })
            .ok();
    }

    /// (G-044) the Forward dialog (`forward_message`)
    fn forward(&self, window: &mut Window, cx: &mut gpui::App) {
        let dialog = crate::ui::menus::hooks::Dialog::ForwardMessage {
            channel: self.channel.clone(),
            message: self.id.clone(),
        };
        crate::ui::menus::hooks::open(dialog, window, cx, &self.state);
    }

    fn reply(&self, window: &mut Window, cx: &mut gpui::App) {
        let id = self.id.clone();
        self.view
            .update(cx, |this, cx| {
                this.reply_to = Some(id);
                this.composer.update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
            })
            .ok();
    }

    fn edit(&self, window: &mut Window, cx: &mut gpui::App) {
        let (id, text) = (self.id.clone(), self.text.clone());
        self.view
            .update(cx, |this, cx| this.start_edit(id, text, window, cx))
            .ok();
    }

    /// The web's `MessageContextMenu` (menus lane), at `at`.
    fn open_menu(
        &self,
        file: Option<crate::ui::menus::message::MenuFile>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        use crate::ui::menus::message::Action;
        let (a1, a2, a3) = (self.clone(), self.clone(), self.clone());
        let react: Option<Action> = self.can_react.then(|| {
            std::rc::Rc::new(move |w: &mut Window, cx: &mut gpui::App| a1.react(w, cx)) as Action
        });
        let reply: Action =
            std::rc::Rc::new(move |w: &mut Window, cx: &mut gpui::App| a2.reply(w, cx));
        let edit: Option<Action> = self.mine.then(|| {
            std::rc::Rc::new(move |w: &mut Window, cx: &mut gpui::App| a3.edit(w, cx)) as Action
        });
        crate::ui::menus::open_message_menu(
            &self.state,
            crate::ui::menus::MessageMenuTarget {
                channel: self.channel.clone(),
                message: Some(self.id.clone()),
                file,
                react,
                reply: Some(reply),
                edit,
                ..Default::default()
            },
            at,
            window,
            cx,
        );
    }

    fn delete(&self, cx: &mut gpui::App) {
        let (ch, id) = (self.channel.clone(), self.id.clone());
        self.state
            .update(cx, |s, cx| s.delete_message(&ch, &id, cx));
    }

    /// (lane functest) `MessageToolbar.tsx` `deleteMessage`: Shift deletes
    /// at once, otherwise the "Delete message" confirmation (was: deleted
    /// at once without asking)
    fn delete_or_ask(&self, now: bool, window: &mut Window, cx: &mut gpui::App) {
        if now {
            self.delete(cx);
        } else {
            crate::ui::modals::message::open_delete_message(
                window,
                cx,
                &self.state,
                &self.channel,
                &self.id,
            );
        }
    }
}

/// The hover toolbar (`MessageToolbar.tsx`): react, reply, forward, edit,
/// delete, more; 32 px tools in a popover-coloured box 16 px above the row.
fn message_toolbar(a: &MessageActions, p: &Palette) -> AnyElement {
    let _ = p;
    let tool = |name: &str, icon: &'static str, label: String, danger: bool| {
        let hover = if danger {
            p.danger
        } else {
            tokens::icon_active()
        };
        let btn = IconBtn::new(
            SharedString::from(format!("tool-{name}:{}", a.id)),
            icon,
            32.,
            20.,
        )
        .radius(8.)
        .colors(tokens::icon_muted(), hover)
        .hover_bg(tokens::nav_hover());
        let btn = if a.quiet { btn } else { btn.tooltip(label) };
        btn.build()
    };
    let (a1, a2, a3, a4, a5, a6) = (
        a.clone(),
        a.clone(),
        a.clone(),
        a.clone(),
        a.clone(),
        a.clone(),
    );
    let rtl = super::is_rtl();
    let more_group = SharedString::from(format!("tool-more:{}", a.id));
    let more = div().group(more_group.clone()).child(
        Button::new(SharedString::from(format!("tool-more-btn:{}", a.id)))
            .ghost()
            .w(px(32.))
            .h(px(32.))
            .rounded(px(8.))
            .tooltip(t("More").into_owned())
            .child(
                IconBtn::new(more_group, "dots-three", 20., 20.)
                    .colors(tokens::icon_muted(), tokens::icon_active())
                    .glyph(),
            )
            .on_click(move |_, window, cx| {
                let at = window.mouse_position();
                a5.open_menu(None, at, window, cx)
            }),
    );
    let bar_view = a.view.clone();
    let bar = crate::ui::kit::hrow()
        .id(SharedString::from(format!("tool-bar:{}", a.id)))
        // over the row above, the toolbar keeps the pointer (that row is not hovered)
        .block_mouse_except_scroll()
        .on_hover(move |inside, window, cx| {
            bar_view
                .update(cx, |this, cx| {
                    this.hover_track.bar(*inside);
                    if !*inside {
                        this.settle_hover(window, cx);
                    }
                })
                .ok();
        })
        .absolute()
        .top(px(-16.))
        .when(rtl, |d| d.left(px(16.)))
        .when(!rtl, |d| d.right(px(16.)))
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(8.))
        .border_1()
        .border_color(tokens::popover_border())
        .bg(tokens::sheen(tokens::popover_bg()))
        .shadow(crate::ui::frame::tok::current().popover_lift())
        .when(a.can_react, |d| {
            d.child(
                tool("react", "smiley", t("Add reaction").into_owned(), false)
                    .on_click(move |_, window, cx| a1.react(window, cx)),
            )
        })
        .child(
            tool(
                "reply",
                "arrow-bend-up-left",
                t("Reply").into_owned(),
                false,
            )
            .on_click(move |_, window, cx| a2.reply(window, cx)),
        )
        .when(a.can_forward, |d| {
            d.child(
                tool(
                    "forward",
                    "arrow-bend-up-right",
                    t("Forward").into_owned(),
                    false,
                )
                .on_click(move |_, window, cx| a6.forward(window, cx)),
            )
        })
        .when(a.mine, |d| {
            d.child(
                tool("edit", "pencil-simple", t("Edit").into_owned(), false)
                    .on_click(move |_, window, cx| a3.edit(window, cx)),
            )
        })
        .when(a.can_delete, |d| {
            d.child(
                tool(
                    "delete",
                    "trash",
                    t("Delete (Shift to skip confirmation)").into_owned(),
                    true,
                )
                .on_click(move |ev, w, cx| a4.delete_or_ask(ev.modifiers().shift, w, cx)),
            )
        })
        .child(more);
    // Container.tsx: the toolbar rises in when the pointer arrives
    // (zRiseIn 110ms cubic-bezier(0.2, 0, 0, 1); still on reduced motion)
    crate::ui::kit::presence::css_once(
        bar,
        SharedString::from(format!("tool-rise:{}", a.id)),
        110,
        crate::ui::kit::presence::Curve::Standard,
        |d, t| d.top(px(-16. + 4. * (1. - t))).opacity(t),
    )
}

// ------------------------------------------- send silently, scheduled

/// The draft's "Send silently" (`draft().silent`).
fn draft_silent(channel: &str) -> bool {
    crate::logic::stores()
        .lock()
        .draft
        .get_draft(channel)
        .silent
        .unwrap_or(false)
}

/// `setDraft(channel, { silent })`
fn set_draft_silent(channel: &str, on: bool) {
    let ch = channel.to_owned();
    crate::logic::stores().lock().update("draft", move |st| {
        st.draft.set_draft(
            &ch,
            Some(zrzur_logic::state::draft::DraftData {
                silent: Some(on),
                ..Default::default()
            }),
        )
    });
}

/// `scheduledStore`: every scheduled message of the account, as last fetched.
#[derive(Default)]
struct ScheduledList(zrzur_logic::text::scheduled_store::ScheduledStore);
impl gpui::Global for ScheduledList {}

/// `forChannel(...)`: how many are scheduled here, and how many failed.
fn scheduled_count(channel: &str, cx: &gpui::App) -> (usize, usize) {
    let Some(list) = cx.try_global::<ScheduledList>() else {
        return (0, 0);
    };
    let mine = zrzur_logic::text::scheduled_model::for_channel(&list.0.all, channel);
    let failed = mine
        .iter()
        .filter(|m| m.state == zrzur_logic::text::scheduled_model::ScheduledState::Failed)
        .count();
    (mine.len(), failed)
}

/// `File.isSpoiler`: uploaded as `SPOILER_<name>`.
fn is_spoiler(f: &v0::File) -> bool {
    f.filename.starts_with("SPOILER_")
}

/// The spoilers shown in this visit (`Spoiler`'s `shown`).
#[derive(Default)]
struct ShownSpoilers(std::collections::HashSet<String>);
impl gpui::Global for ShownSpoilers {}

/// `Spoiler`: covers the picture or video until clicked, the words on a
/// light pill (inverse surface) in the middle. GPUI has no backdrop blur:
/// the cover is a near-opaque dark layer (`brightness(.2)`).
fn spoiler_cover(file: &str, _kind: &str, cx: &gpui::App) -> AnyElement {
    if cx
        .try_global::<ShownSpoilers>()
        .is_some_and(|s| s.0.contains(file))
    {
        return div().into_any_element();
    }
    let file = file.to_owned();
    div()
        .id(SharedString::from(format!("spoiler:{file}")))
        .absolute()
        .inset_0()
        .rounded(px(10.))
        .bg(tokens::hex(0x0A0B12).opacity(0.96))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            cx.default_global::<ShownSpoilers>().0.insert(file.clone());
            window.refresh();
        })
        .child(
            div()
                .p(px(9.6))
                .rounded(px(12.))
                .bg(tokens::hex(0xE5E6EF))
                .text_color(tokens::hex(0x191B2A))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::black().opacity(0.27),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(8.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(t("Click to show spoiler").into_owned()),
        )
        .into_any_element()
}

/// `refreshScheduled`: after a scheduled message was made, edited, sent
/// now or cancelled (modals/schedule.rs calls it); the mark counts again.
pub fn refresh_scheduled(state: &Entity<AppState>, cx: &mut gpui::App) {
    ensure_scheduled(state, true, cx);
}

/// `loadScheduledOnce` (or, `force`, `refreshScheduled`).
fn ensure_scheduled(state: &Entity<AppState>, force: bool, cx: &mut gpui::App) {
    let me = state.read(cx).store.me.clone();
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    if !cx.has_global::<ScheduledList>() {
        cx.set_global(ScheduledList::default());
    }
    let go = {
        let list = &mut cx.global_mut::<ScheduledList>().0;
        if force {
            me.is_some()
        } else {
            list.should_load(me.as_deref())
        }
    };
    if !go {
        return;
    }
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move { api.scheduled_messages().await }).await;
        let _ = cx.update(|cx| {
            let answer = match r {
                Ok(Ok(v)) => {
                    serde_json::from_value::<zrzur_logic::text::scheduled_store::ScheduledAnswer>(v)
                        .ok()
                }
                _ => None,
            };
            let list = &mut cx.global_mut::<ScheduledList>().0;
            match answer {
                Some(a) => list.refreshed(&a),
                None if !force => list.load_failed(),
                None => {}
            }
            st.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}

/// A conversation that may be a message request (a direct message).
fn dm_like_request(state: &Entity<AppState>, channel: &str, cx: &gpui::App) -> bool {
    matches!(
        state.read(cx).store.channels.get(channel),
        Some(v0::Channel::DirectMessage { .. })
    )
}

/// The viewer for an image attachment, with its channel for the viewer's
/// right-click menu.
fn viewer_for(s: &AppState, f: &v0::File, channel: &str) -> Option<Viewer> {
    Viewer::file(s, f, Some(channel))
}

#[cfg(test)]
mod css_colour_tests {
    use super::{css_colour, css_colours};

    #[test]
    fn plain_and_gradient_role_colours() {
        assert_eq!(css_colours("#ff0000").len(), 1);
        let g = css_colours("linear-gradient(90deg, #ff0000 0%, #0f0 50%, #0000ff)");
        assert_eq!(g.len(), 3);
        assert_eq!(g[0], css_colour("#ff0000").unwrap());
        assert_eq!(g[1], css_colour("#00ff00").unwrap());
        assert!(css_colours("red").is_empty());
    }
}

#[cfg(test)]
mod composer_direction_tests {
    //! (Zrzur 2026-12-18) The direction rules every input follows: lines
    //! at the interface's edge, each read in its own direction
    //! (vendor/gpui-base/src/input/bidi_line.rs; the vendored crate is not a
    //! workspace member, so its rules are checked here).
    use gpui::TextAlign;
    use gpui_base::input::text_direction::*;

    #[test]
    fn direction_comes_from_the_first_strong_letter() {
        assert_eq!(first_strong_rtl("مرحبا Zrzur".chars()), Some(true));
        assert_eq!(first_strong_rtl("Hallo مرحبا".chars()), Some(false));
        assert_eq!(first_strong_rtl("Grüße aus Berlin".chars()), Some(false));
        // digits, emoji, punctuation, markdown marks are not letters
        assert_eq!(first_strong_rtl("123 😀 » **# > `".chars()), None);
        assert_eq!(first_strong_rtl("> **مرحبا** world".chars()), Some(true));
        assert_eq!(first_strong_rtl("12 שלום".chars()), Some(true));
        assert_eq!(first_strong_rtl("".chars()), None);
    }

    #[test]
    fn a_paragraph_without_letters_follows_the_whole_text() {
        assert_eq!(paragraph_align(Some(true), false), TextAlign::Right);
        assert_eq!(paragraph_align(Some(false), true), TextAlign::Left);
        assert_eq!(paragraph_align(None, true), TextAlign::Right);
        assert_eq!(paragraph_align(None, false), TextAlign::Left);
    }

    #[test]
    fn every_line_starts_at_the_interfaces_edge() {
        // (Maher 2026-12-18, evening) Arabic typed in the English interface
        // starts at the left edge, English in the Arabic one at the right
        // edge; each line is still read in its own order (paragraph_align)
        assert_eq!(start_edge(false), TextAlign::Left);
        assert_eq!(start_edge(true), TextAlign::Right);
        // the reading direction does not move the line
        assert_eq!(paragraph_align(Some(true), false), TextAlign::Right);
        assert_eq!(start_edge(false), TextAlign::Left);
    }

    #[test]
    fn neutrals_at_the_ends_of_a_right_to_left_run_go_on_its_sides() {
        let pieces = |t: &str| -> Vec<String> {
            rtl_pieces(t)
                .into_iter()
                .map(|(r, _)| t[r].to_string())
                .collect()
        };
        // "**مرحبا** " : the logical end on the left, the start on the right
        assert_eq!(pieces("**مرحبا** "), vec![" ", "*", "*", "مرحبا", "*", "*"]);
        // neutrals inside, between two letters, stay in the piece
        assert_eq!(pieces("# عنوان (نص) هنا"), vec!["عنوان (نص) هنا", " ", "#"]);
        // no letter at all: every grapheme apart, reversed; an emoji with a
        // skin tone stays whole
        assert_eq!(pieces("» 👍🏽"), vec!["👍🏽", " ", "»"]);
        // a mark after the last letter stays on it
        assert_eq!(pieces("مرحباً!"), vec!["!", "مرحباً"]);
        assert_eq!(mirrored('»'), '«');
        assert_eq!(mirrored('('), ')');
        assert_eq!(mirrored('→'), '→');
        assert_eq!(mirrored('»').len_utf8(), '»'.len_utf8());
    }

    #[test]
    fn tokens_are_neutral_and_pieces_come_in_visual_order() {
        // "مرحبا <tok> سلام": one right-to-left row, the token between
        let text = "مرحبا :01ABCDEF: سلام";
        let a = "مرحبا ".len();
        let tok = a..a + ":01ABCDEF:".len();
        let pieces = visual_pieces(text, &[tok.clone()], true);
        let ranges: Vec<_> = pieces.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![tok.end..text.len(), tok.clone(), 0..tok.start]);
        assert!(pieces.iter().all(|(_, rtl)| *rtl));
        // the token's Latin id does not make the paragraph left to right
        assert_eq!(
            first_strong_rtl(text.replace(":01ABCDEF:", "\u{FFFC}").chars()),
            Some(true)
        );
        // a Latin row with a token keeps logical order
        let latin = "hi :01ABCDEF: there";
        let tok = 3..3 + ":01ABCDEF:".len();
        let pieces = visual_pieces(latin, &[tok.clone()], false);
        assert_eq!(
            pieces,
            vec![
                (0..3, false),
                (tok.clone(), false),
                (tok.end..latin.len(), false)
            ]
        );
        // Latin inside an Arabic row stays left to right in its place
        let mixed = "مرحبا Zrzur :01ABCDEF:";
        let tok = mixed.len() - ":01ABCDEF:".len()..mixed.len();
        let pieces = visual_pieces(mixed, &[tok.clone()], true);
        assert_eq!(pieces.first().map(|p| p.0.clone()), Some(tok));
        assert!(
            pieces
                .iter()
                .any(|(r, rtl)| !rtl && &mixed[r.clone()] == "Zrzur")
        );
        assert_eq!(visual_pieces("", &[], true), vec![]);
    }

    #[test]
    fn a_command_typed_in_an_arabic_composer_row_keeps_its_slash() {
        // "اكتب /play <tok>": "/play" is one left-to-right piece, slash first
        // (alone the slash took the row's direction and read "play/")
        let text = "اكتب /play :01ABCDEF:";
        let tok = text.len() - ":01ABCDEF:".len()..text.len();
        let pieces = visual_pieces(text, &[tok], true);
        let slash = text.find('/').unwrap();
        let (range, rtl) = pieces.iter().find(|(r, _)| r.contains(&slash)).unwrap();
        assert!(!rtl, "{pieces:?}");
        assert!(text[range.clone()].starts_with("/play"), "{pieces:?}");
        // a path is not a command
        let path = "افتح a/b";
        let pieces = visual_pieces(path, &[], true);
        assert!(
            pieces
                .iter()
                .any(|(r, rtl)| !rtl && &path[r.clone()] == "a/b"),
            "{pieces:?}"
        );
    }
}

/// Puts `text` in a message box with the caret after it. A many-line box's
/// `set_value` leaves the caret at the very start, so a picked `/command`
/// (or a restored draft, a mention, an edited message) had the caret before
/// the `/` and typing went in front of it.
fn set_text_at_end(
    s: &mut TextareaState,
    text: impl Into<gpui_base::input::InputContent>,
    window: &mut Window,
    cx: &mut Context<TextareaState>,
) {
    s.set_value(text, window, cx);
    let end = s.value().len();
    s.set_selections(vec![(end..end, false)], cx);
}

//! `MessageComponents.tsx`, `MediaBlocks.tsx` and `restriction.ts`: the
//! buttons, menus and blocks a bot puts under its message.
//!
//! Buttons send a `Component` interaction; a link button opens its site
//! after the link warning; a menu opens its list under it and sends the
//! chosen value(s). Text blocks are markdown (never HTML); pictures load
//! only from `https` addresses or the message's own files.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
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
    picked: HashMap<String, HashSet<String>>,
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
    (div().flex().when(r, |d| d.flex_row_reverse()).when(!r, |d| d.flex_row()), r)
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
        Opt { value, label, description, mark: Mark::None }
    }
}

/// A unicode emoji as text, a custom emoji (its 26-letter id) as its
/// picture, at `size` px.
pub(super) fn emoji_element(e: &str, size: f32) -> Option<AnyElement> {
    let e = e.trim();
    if e.is_empty() {
        return None;
    }
    if e.len() == 26 && e.chars().all(|c| c.is_ascii_alphanumeric()) {
        let url = crate::ui::markdown::custom_emoji_url(e)?;
        return Some(gpui::StyledImage::object_fit(img(SharedString::from(url)), gpui::ObjectFit::Contain).size(px(size)).flex_none().into_any_element());
    }
    // a square of `size`: labels after emoji of other widths line up
    Some(
        div()
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .text_size(px(size * 0.9))
            .line_height(px(size))
            .child(e.to_owned())
            .into_any_element(),
    )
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
                blocks(state, &message.channel, &message.id, list, server.as_deref(), cx)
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
    let p = colors(cx);
    match b {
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
            .max_w(px(520.))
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
            .children(
                thumbnail
                    .as_ref()
                    .and_then(|m| media(state, message, m, 80., cx)),
            )
            .into_any_element(),
        v0::ComponentBlock::Gallery { items } => at_start(row())
            .flex_wrap()
            .gap(px(4.))
            .max_w(px(520.))
            .children(items.iter().filter_map(|m| {
                media(
                    state,
                    message,
                    m,
                    if items.len() == 1 { 400. } else { 168. },
                    cx,
                )
            }))
            .into_any_element(),
        v0::ComponentBlock::File {
            attachment,
            spoiler,
        } => {
            let name = file_of(state, message, attachment, cx)
                .map(|f| f.filename)
                .unwrap_or_else(|| attachment.clone());
            at_start(row())
                .items_center()
                .gap(px(8.))
                .max_w(px(400.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(z::border_subtle())
                .bg(z::bg_raised())
                .text_size(px(14.))
                .text_color(p.fg_primary)
                .child(icon("copy", 18., z::icon_muted()))
                .child(div().truncate().child(if *spoiler {
                    t("Spoiler").into_owned()
                } else {
                    name
                }))
                .into_any_element()
        }
        v0::ComponentBlock::Separator { divider, spacing } => {
            let gap = if matches!(spacing, v0::SeparatorSpacing::Large) {
                16.
            } else {
                8.
            };
            div()
                .w_full()
                .max_w(px(520.))
                .py(px(gap / 2.))
                .when(*divider, |d| d.child(div().h(px(1.)).bg(z::border_soft())))
                .into_any_element()
        }
        v0::ComponentBlock::Container {
            components, accent, ..
        } => {
            let colour = accent
                .as_deref()
                .and_then(crate::ui::chat::css_colour)
                .unwrap_or(z::border_strong());
            let rtl = rtl();
            // the web's `Card`: the box with its border, the accent a 4 px
            // strip on the start edge in the box's rounded corners
            at_start(v_flex())
                .relative()
                .gap(px(8.))
                .max_w(px(520.))
                .p(px(12.))
                .when(rtl, |d| d.pr(px(16.)))
                .when(!rtl, |d| d.pl(px(16.)))
                .rounded(px(8.))
                .bg(z::box_bg())
                .border_1()
                .border_color(z::box_border())
                .child(crate::ui::kit::shape::start_stripe_dir(4., colour, 8., 1., rtl))
                .children(
                    components
                        .iter()
                        .map(|c| block(state, channel, message, c, server, cx)),
                )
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
    at_start(div()).max_w(px(520.)).child(el).into_any_element()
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

/// A picture of a gallery or section (`MediaBlocks`): `https` only, or a
/// file of the same message.
fn media(
    state: &Entity<AppState>,
    message: &str,
    m: &v0::MediaItem,
    size: f32,
    cx: &App,
) -> Option<AnyElement> {
    let url = match (&m.url, &m.attachment) {
        // (privacy lane) a bot's outside picture only through the media proxy
        (Some(u), _) if u.to_ascii_lowercase().starts_with("https://") => crate::ui::avatar::proxy_file(state.read(cx), u),
        (_, Some(a)) => file_of(state, message, a, cx)
            .and_then(|f| crate::ui::avatar::file_url(state.read(cx), &f)),
        _ => None,
    };
    let frame = div()
        .size(px(size))
        .rounded(px(8.))
        .overflow_hidden()
        .bg(z::bg_raised());
    Some(
        match url {
            Some(u) if !m.spoiler => frame.child(img(SharedString::from(u)).size_full().rounded(px(8.))),
            Some(_) => frame
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(z::fg_secondary())
                .child(t("Spoiler").into_owned()),
            None => frame
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(z::fg_muted())
                .child(t("Image not available").into_owned()),
        }
        .into_any_element(),
    )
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
                _ => (z::rgba(0x2a, 0x2c, 0x40, 1.), z::fg_primary()),
            };
            let link = matches!(style, v0::ButtonStyle::Link)
                .then(|| url.clone())
                .flatten();
            let square = label.as_deref().is_none_or(str::is_empty);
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
            let native_server = server.filter(|_| {
                s.store
                    .messages
                    .get(channel)
                    .and_then(|l| l.by_id.get(message))
                    .is_some_and(|m| m.author == "00000000000000000000000000")
            })
            .map(str::to_owned);
            let button = row()
                .id(id)
                .h(px(32.))
                .min_w(px(60.))
                .when(square, |d| d.w(px(60.)).justify_center().text_size(px(20.)))
                .when(!square, |d| d.px(px(11.)).text_size(px(14.)))
                .py(px(3.))
                .gap(px(6.))
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(bg)
                .text_color(fg)
                .font_weight(FontWeight::MEDIUM)
                .when(off, |d| d.opacity(0.5).cursor_not_allowed())
                .when(!off, |d| d.cursor_pointer().hover(|s| s.opacity(0.92)))
                // a custom emoji shows its picture, as Discord
                .children(emoji.as_deref().and_then(|e| emoji_element(e, if square { 22. } else { 18. })))
                .children(label.clone())
                .when(link.is_some(), |d| {
                    d.child(icon("arrow-square-out", 16., fg)) // (lane icons) LinkButton: 16
                })
                .when(!off, move |d| {
                    d.on_click(move |_, window, cx| match &link {
                        Some(u) => super::open_link(u, window, cx),
                        None => {
                            if let Some(cid) = &cid {
                                match native_server.as_deref() {
                                    Some(srv) if cid == "za:apply" || cid.starts_with("za:apply:") => {
                                        let form = cid.strip_prefix("za:apply:").filter(|f| !f.is_empty());
                                        crate::ui::pages::applications::apply::apply(&st2, srv, form, Some(&ch), window, cx);
                                    }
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
            max_values,
            disabled,
            restrict,
            ..
        } => {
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
                max_values.unwrap_or(1),
                *disabled || !allowed(s, restrict, server),
                cx,
            )
        }
        v0::Component::UserSelect { custom_id, placeholder, max_values, disabled, restrict, .. }
        | v0::Component::MentionableSelect { custom_id, placeholder, max_values, disabled, restrict, .. }
        | v0::Component::RoleSelect { custom_id, placeholder, max_values, disabled, restrict, .. }
        | v0::Component::ChannelSelect { custom_id, placeholder, max_values, disabled, restrict, .. } => select(
            state,
            channel,
            message,
            custom_id,
            entity_options(s, server, c),
            placeholder.clone(),
            max_values.unwrap_or(1),
            *disabled || !allowed(s, restrict, server),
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
        v0::Component::UserSelect { .. } | v0::Component::MentionableSelect { .. } => server
            .map(|sv| {
                let mut v: Vec<Opt> = s
                    .store
                    .members
                    .keys()
                    .filter(|(x, _)| x == sv)
                    .map(|(_, u)| Opt {
                        value: u.clone(),
                        label: crate::ui::people::name_in(&s.store, u, Some(sv)),
                        // the username under the name, when it says something else
                        description: s
                            .store
                            .users
                            .get(u)
                            .map(|x| x.username.clone())
                            .filter(|n| !n.eq_ignore_ascii_case(&crate::ui::people::name_in(&s.store, u, Some(sv)))),
                        mark: Mark::Picture(crate::ui::avatar::user_avatar(s, u, Some(sv))),
                    })
                    .collect();
                v.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
                v.truncate(100);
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
                            (r.rank, Opt { value: id.clone(), label: r.name.clone(), description: None, mark: Mark::Colour(colour) })
                        })
                        .collect()
                })
                .unwrap_or_default();
            roles.sort_by_key(|(rank, _)| *rank);
            roles.into_iter().map(|(_, o)| o).collect()
        }
        v0::Component::ChannelSelect { .. } => server
            .and_then(|sv| s.store.servers.get(sv))
            .map(|srv| {
                srv.channels
                    .iter()
                    .filter_map(|c| match s.store.channels.get(c) {
                        Some(v0::Channel::TextChannel { name, .. }) => {
                            Some(Opt { value: c.clone(), label: name.clone(), description: None, mark: Mark::Channel })
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => vec![],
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
    max: u8,
    disabled: bool,
    cx: &App,
) -> AnyElement {
    const WIDTH: f32 = 400.;
    let key = format!("{message}:{custom_id}");
    let m = cx.try_global::<Menus>();
    let open = m.is_some_and(|m| m.open.as_deref() == Some(key.as_str()));
    let picked: HashSet<String> = m.and_then(|m| m.picked.get(&key).cloned()).unwrap_or_default();
    let busy = store(cx).is_some_and(|x| x.busy.contains(&key));
    let error = store(cx).and_then(|x| x.component_errors.get(&key).cloned());
    let off = disabled || busy;
    let multi = max > 1;

    // the field: what is chosen (with its mark), or the placeholder
    let chosen: Vec<&Opt> = options.iter().filter(|o| picked.contains(&o.value)).collect();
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
            .child(div().min_w_0().truncate().text_color(z::fg_primary()).child(one.label.clone()))
            .into_any_element(),
        many => div()
            .min_w_0()
            .truncate()
            .text_color(z::fg_primary())
            .child(many.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join(", "))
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
        .when(!off && !open, |d| d.hover(|s| s.border_color(z::border_strong())))
        .when(!off, |d| {
            d.cursor_pointer().on_click(move |_, _, cx| {
                let m = menus(cx);
                // the click that closed it from outside is not a new one
                let just_closed = m
                    .closed_at
                    .take()
                    .is_some_and(|(k, at)| k == k1 && at.elapsed() < std::time::Duration::from_millis(300));
                m.open = if just_closed || m.open.as_deref() == Some(k1.as_str()) { None } else { Some(k1.clone()) };
                cx.refresh_windows();
            })
        })
        .child(shown)
        .child({
            let kr = key.clone();
            gpui::canvas(
                move |bounds, window, cx| {
                    let room = window.viewport_size().height - bounds.bottom();
                    menus(cx).room.insert(kr, f32::from(room));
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
        let rows = options.iter().map(|o| {
            let (st, ch, msg, cid, k, v) =
                (state.clone(), channel.to_owned(), message.to_owned(), custom_id.to_owned(), key.clone(), o.value.clone());
            let on = picked.contains(&o.value);
            let (line, r) = text_row(&o.label);
            line
                .id(SharedString::from(format!("option-{key}-{}", o.value)))
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(if on { z::accent() } else { gpui::transparent_black() })
                .when(on, |d| d.bg(z::accent_muted()))
                .when(!on, |d| d.hover(|s| s.bg(z::float_hover())))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let m = menus(cx);
                    if multi {
                        let set = m.picked.entry(k.clone()).or_default();
                        if !set.remove(&v) && set.len() < max as usize {
                            set.insert(v.clone());
                        }
                    } else {
                        m.picked.insert(k.clone(), HashSet::from([v.clone()]));
                        m.open = None;
                        use_component(&st, &ch, &msg, &cid, Some(vec![v.clone()]), cx);
                    }
                    cx.refresh_windows();
                })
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
                                .child(crate::ui::dir_text::auto_line(&o.label)),
                        )
                        .children(o.description.clone().map(|d| {
                            div().truncate().text_size(px(12.)).text_color(z::fg_muted()).child(crate::ui::dir_text::auto_line(&d))
                        })),
                )
        });
        let empty = options.is_empty().then(|| {
            div().px(px(10.)).py(px(8.)).text_size(px(14.)).text_color(z::fg_muted()).child(t("No results").into_owned())
        });
        let done = multi.then(|| {
            let (st, ch, msg, cid, k) = (state.clone(), channel.to_owned(), message.to_owned(), custom_id.to_owned(), key.clone());
            row().justify_end().pt(px(4.)).child(panels::button(
                SharedString::from(format!("select-done-{key}")),
                panels::Variant::Filled,
                panels::Size::Xs,
                false,
                t("Done").into_owned(),
                move |_, _, cx| {
                    let m = menus(cx);
                    m.open = None;
                    let values: Vec<String> = m.picked.get(&k).map(|s| s.iter().cloned().collect()).unwrap_or_default();
                    use_component(&st, &ch, &msg, &cid, Some(values), cx);
                    cx.refresh_windows();
                },
            ))
        });
        // about how tall the list is: a row is 38 px, 54 with a description
        let tall = (options.iter().map(|o| if o.description.is_some() { 56. } else { 40. }).sum::<f32>()
            + if multi { 40. } else { 0. }
            + 10.)
            .clamp(46., 320.);
        let up = cx
            .try_global::<Menus>()
            .and_then(|m| m.room.get(&key))
            .is_some_and(|room| *room < tall + 16.);
        gpui::deferred(
            // under the 40 px field, or above it when the window ends first
            gpui::anchored()
                .position_mode(gpui::AnchoredPositionMode::Local)
                .when(up, |a| a.anchor(gpui::Anchor::BottomLeft).position(gpui::point(px(0.), px(0.))))
                .when(!up, |a| a.position(gpui::point(px(0.), px(40.))))
                .snap_to_window_with_margin(px(8.))
                .child(
                v_flex()
                    .id(SharedString::from(format!("select-list-{key}")))
                    .occlude()
                    .w(px(WIDTH))
                    .when(up, |d| d.mb(px(4.)))
                    .when(!up, |d| d.mt(px(4.)))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .p(px(4.))
                    .gap(px(2.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(z::popover_border())
                    .bg(z::popover_bg())
                    .shadow_lg()
                    .on_mouse_down_out(move |_, _, cx| {
                        let m = menus(cx);
                        if m.open.as_deref() == Some(k_out.as_str()) {
                            m.open = None;
                            m.closed_at = Some((k_out.clone(), std::time::Instant::now()));
                            cx.refresh_windows();
                        }
                    })
                    .children(rows)
                    .children(empty)
                    .children(done),
            ),
        )
        .with_priority(1)
    });
    v_flex()
        .w(px(WIDTH))
        .max_w_full()
        .child(trigger)
        .children(list)
        .children(error.map(|e| div().mt(px(4.)).text_size(px(12.)).text_color(z::danger()).child(super::error_text(Some(&e)))))
        .into_any_element()
}

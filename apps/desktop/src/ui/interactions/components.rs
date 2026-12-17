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
use crate::ui::panels::{self, icon, row, z};

thread_local! {
    /// Parsed text blocks, by content (parsing is the slow part)
    static DOCS: RefCell<HashMap<String, Rc<zrzur_markdown::Document>>> = RefCell::new(HashMap::new());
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
            .children(blocks(
                state,
                &message.channel,
                &message.id,
                list,
                server.as_deref(),
                cx,
            ))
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
        } => row()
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
        v0::ComponentBlock::Gallery { items } => row()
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
            row()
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
            let rtl = panels::rtl();
            v_flex()
                .gap(px(8.))
                .max_w(px(520.))
                .p(px(12.))
                .rounded(px(8.))
                .bg(z::box_bg())
                .border_1()
                .border_color(z::box_border())
                .when(rtl, |d| d.border_r_4())
                .when(!rtl, |d| d.border_l_4())
                .border_color(colour)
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
                panels::start_text(div())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(z::fg_secondary())
                    .child(label.clone()),
            )
            .children(description.as_ref().map(|d| {
                panels::start_text(div())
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
    div()
        .max_w(px(520.))
        .child(crate::ui::markdown::render(&ctx, &d))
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
                .children(
                    emoji
                        .as_ref()
                        .filter(|e| !e.is_empty() && !e.chars().all(|c| c.is_ascii_alphanumeric()))
                        .cloned(),
                )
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
            let opts: Vec<(String, String, Option<String>)> = options
                .iter()
                .map(|o| (o.value.clone(), o.label.clone(), o.description.clone()))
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
        v0::Component::UserSelect {
            custom_id,
            placeholder,
            max_values,
            disabled,
            restrict,
            ..
        }
        | v0::Component::MentionableSelect {
            custom_id,
            placeholder,
            max_values,
            disabled,
            restrict,
            ..
        } => {
            let opts = server
                .map(|sv| {
                    let mut v: Vec<(String, String, Option<String>)> = s
                        .store
                        .members
                        .keys()
                        .filter(|(x, _)| x == sv)
                        .map(|(_, u)| (u.clone(), crate::ui::people::name_in(&s.store, u, Some(sv)), None))
                        .collect();
                    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                    v.truncate(100);
                    v
                })
                .unwrap_or_default();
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
        v0::Component::RoleSelect {
            custom_id,
            placeholder,
            max_values,
            disabled,
            restrict,
            ..
        } => {
            let mut opts: Vec<(i64, String, String)> = server
                .and_then(|sv| s.store.servers.get(sv))
                .map(|srv| {
                    srv.roles
                        .iter()
                        .map(|(id, r)| (r.rank, id.clone(), r.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            opts.sort();
            let opts = opts.into_iter().map(|(_, id, n)| (id, n, None)).collect();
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
        v0::Component::ChannelSelect {
            custom_id,
            placeholder,
            max_values,
            disabled,
            restrict,
            ..
        } => {
            let opts = server
                .and_then(|sv| s.store.servers.get(sv))
                .map(|srv| {
                    srv.channels
                        .iter()
                        .filter_map(|c| match s.store.channels.get(c) {
                            Some(v0::Channel::TextChannel { name, .. }) => {
                                Some((c.clone(), format!("#{name}"), None))
                            }
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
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
        // form fields only appear in a bot's form (modal.rs)
        _ => div().into_any_element(),
    }
}

/// The choices of a user, role or channel select (`UserSelect` …), as
/// `(value, label, description)`; also used by a bot's form (modal.rs).
pub(super) fn entity_options(s: &AppState, server: Option<&str>, c: &v0::Component) -> Vec<(String, String, Option<String>)> {
    match c {
        v0::Component::UserSelect { .. } | v0::Component::MentionableSelect { .. } => server
            .map(|sv| {
                let mut v: Vec<(String, String, Option<String>)> = s
                    .store
                    .members
                    .keys()
                    .filter(|(x, _)| x == sv)
                    .map(|(_, u)| (u.clone(), crate::ui::people::name_in(&s.store, u, Some(sv)), None))
                    .collect();
                v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                v.truncate(100);
                v
            })
            .unwrap_or_default(),
        v0::Component::RoleSelect { .. } => {
            let mut opts: Vec<(i64, String, String)> = server
                .and_then(|sv| s.store.servers.get(sv))
                .map(|srv| srv.roles.iter().map(|(id, r)| (r.rank, id.clone(), r.name.clone())).collect())
                .unwrap_or_default();
            opts.sort();
            opts.into_iter().map(|(_, id, n)| (id, n, None)).collect()
        }
        v0::Component::ChannelSelect { .. } => server
            .and_then(|sv| s.store.servers.get(sv))
            .map(|srv| {
                srv.channels
                    .iter()
                    .filter_map(|c| match s.store.channels.get(c) {
                        Some(v0::Channel::TextChannel { name, .. }) => Some((c.clone(), format!("#{name}"), None)),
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
    options: Vec<(String, String, Option<String>)>,
    placeholder: Option<String>,
    max: u8,
    disabled: bool,
    cx: &App,
) -> AnyElement {
    let key = format!("{message}:{custom_id}");
    let m = cx.try_global::<Menus>();
    let open = m.is_some_and(|m| m.open.as_deref() == Some(key.as_str()));
    let picked: HashSet<String> = m
        .and_then(|m| m.picked.get(&key).cloned())
        .unwrap_or_default();
    let busy = store(cx).is_some_and(|x| x.busy.contains(&key));
    let error = store(cx).and_then(|x| x.component_errors.get(&key).cloned());
    let shown = if picked.is_empty() {
        placeholder.unwrap_or_else(|| t("Make a selection").into_owned())
    } else {
        options
            .iter()
            .filter(|o| picked.contains(&o.0))
            .map(|o| o.1.clone())
            .collect::<Vec<_>>()
            .join(", ")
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
        .text_color(if picked.is_empty() {
            z::fg_muted()
        } else {
            z::fg_primary()
        })
        .when(disabled || busy, |d| d.opacity(0.5).cursor_not_allowed())
        .when(!disabled && !busy, |d| {
            d.cursor_pointer().on_click(move |_, _, cx| {
                let m = menus(cx);
                m.open = if m.open.as_deref() == Some(k1.as_str()) {
                    None
                } else {
                    Some(k1.clone())
                };
                cx.refresh_windows();
            })
        })
        .child(div().truncate().child(shown))
        .child(icon("caret-down", 16., z::icon_muted()));
    let list = open.then(|| {
        let multi = max > 1;
        v_flex()
            .id(SharedString::from(format!("select-list-{key}")))
            .mt(px(4.))
            .max_h(px(280.))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(z::popover_border())
            .bg(z::popover_bg())
            .children(options.iter().map(|(value, label, description)| {
                let (st, ch, msg, cid, k, v) = (
                    state.clone(),
                    channel.to_owned(),
                    message.to_owned(),
                    custom_id.to_owned(),
                    key.clone(),
                    value.clone(),
                );
                let ticked = picked.contains(value);
                row()
                    .id(SharedString::from(format!("option-{key}-{value}")))
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(z::float_hover()))
                    .when(ticked, |d| d.bg(z::accent_muted()))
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
                    // (lane icons) MessageComponents.tsx OptionRow: a picked
                    // option ends with a 16 px accent check (no box), in
                    // single and multi select alike
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(z::fg_primary())
                                    .child(label.clone()),
                            )
                            .children(description.clone().map(|d| {
                                div().text_size(px(12.)).text_color(z::fg_muted()).child(d)
                            })),
                    )
                    .when(ticked, |d| d.child(icon("check", 16., z::accent())))
            }))
            .when(multi, |d| {
                let (st, ch, msg, cid, k) = (
                    state.clone(),
                    channel.to_owned(),
                    message.to_owned(),
                    custom_id.to_owned(),
                    key.clone(),
                );
                d.child(row().justify_end().p(px(4.)).child(panels::button(
                    SharedString::from(format!("select-done-{key}")),
                    panels::Variant::Filled,
                    panels::Size::Xs,
                    false,
                    t("Done").into_owned(),
                    move |_, _, cx| {
                        let m = menus(cx);
                        m.open = None;
                        let values: Vec<String> = m
                            .picked
                            .get(&k)
                            .map(|s| s.iter().cloned().collect())
                            .unwrap_or_default();
                        use_component(&st, &ch, &msg, &cid, Some(values), cx);
                        cx.refresh_windows();
                    },
                )))
            })
    });
    v_flex()
        .w(px(400.))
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

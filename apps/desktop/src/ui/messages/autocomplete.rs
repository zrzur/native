//! `floating/AutoComplete.tsx` with the matching of
//! `directives/autoComplete.ts`: typing `@name`, `:emoji`, `#channel` or
//! `%role` in the message box offers up to ten matches above it; Up / Down
//! move, Enter or Tab puts the chosen one in (`<@id>`, the emoji, `<#id>`,
//! `<%id>`, then a space), Escape closes. A click picks one too.
//!
//! The keys are caught by an app-wide keystroke interceptor (installed once)
//! while the box has the focus and matches show, so the message box's own
//! Enter (send) does not run.

use gpui::Focusable as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity,
    Window, deferred, div, px,
};
use gpui_component::input::TextareaState;
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_logic::common::arabic_fold::{compare_names, text_matches};

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::chat::tokens;
use crate::ui::menus::icons;
use crate::ui::{colors, is_rtl};

#[derive(Clone, Debug)]
enum Entry {
    Unicode {
        emoji: String,
        shortcode: String,
    },
    Custom {
        id: String,
        shortcode: String,
    },
    User {
        id: String,
        name: String,
        handle: Option<String>,
        avatar: Option<String>,
    },
    Role {
        name: String,
        colour: Option<String>,
    },
    Channel {
        name: String,
        glyph: &'static str,
    },
}

#[derive(Clone)]
struct Match {
    entry: Entry,
    replacement: String,
}

#[derive(Default)]
struct Ac {
    composer: Option<WeakEntity<TextareaState>>,
    /// byte range of `@query` before the cursor
    range: std::ops::Range<usize>,
    matches: Vec<Match>,
    selection: usize,
    /// the text and cursor the matches were made for
    key: (String, usize),
    /// Escape closed the matches for this text
    dismissed: Option<(String, usize)>,
    _interceptor: Option<Subscription>,
}
impl gpui::Global for Ac {}

/// The message box the popup last served (for the `msgx-type` dev command).
pub fn composer(cx: &App) -> Option<gpui::Entity<TextareaState>> {
    cx.try_global::<Ac>()
        .and_then(|g| g.composer.as_ref())
        .and_then(|w| w.upgrade())
}

fn ac(cx: &mut App) -> &mut Ac {
    if !cx.has_global::<Ac>() {
        cx.set_global(Ac::default());
    }
    if cx.global::<Ac>()._interceptor.is_none() {
        let sub = cx.intercept_keystrokes(|ev, window, cx| {
            on_key(&ev.keystroke.key, &ev.keystroke.modifiers, window, cx)
        });
        cx.global_mut::<Ac>()._interceptor = Some(sub);
    }
    cx.global_mut::<Ac>()
}

fn on_key(key: &str, mods: &gpui::Modifiers, window: &mut Window, cx: &mut App) {
    let Some(g) = cx.try_global::<Ac>() else {
        return;
    };
    if g.matches.is_empty() || mods.control || mods.alt || mods.platform {
        return;
    }
    let Some(composer) = g.composer.as_ref().and_then(|w| w.upgrade()) else {
        return;
    };
    if !composer.read(cx).focus_handle(cx).is_focused(window) {
        return;
    }
    let n = g.matches.len();
    match key {
        "up" => {
            let g = cx.global_mut::<Ac>();
            g.selection = if g.selection == 0 {
                n - 1
            } else {
                g.selection - 1
            };
        }
        "down" => {
            let g = cx.global_mut::<Ac>();
            g.selection = (g.selection + 1) % n;
        }
        "enter" | "tab" if !mods.shift => {
            let ix = g.selection;
            select(ix, window, cx);
        }
        "escape" => {
            let g = cx.global_mut::<Ac>();
            g.dismissed = Some(g.key.clone());
            g.matches.clear();
        }
        _ => return,
    }
    cx.stop_propagation();
    cx.refresh_windows();
}

/// Closes the matches (the command bar suggests values itself).
pub fn hide(cx: &mut App) {
    if cx.has_global::<Ac>() && !cx.global::<Ac>().matches.is_empty() {
        let g = cx.global_mut::<Ac>();
        g.matches.clear();
        g.key = (String::new(), usize::MAX);
    }
}

/// `select(index)`: the typed `@query` becomes the replacement and a space.
fn select(ix: usize, window: &mut Window, cx: &mut App) {
    let g = cx.global_mut::<Ac>();
    let Some(m) = g.matches.get(ix).cloned() else {
        return;
    };
    let range = g.range.clone();
    g.matches.clear();
    let Some(composer) = g.composer.as_ref().and_then(|w| w.upgrade()) else {
        return;
    };
    composer.update(cx, |s, cx| {
        s.set_selected_range(range, cx);
        s.replace(format!("{} ", m.replacement), window, cx);
        s.focus(window, cx);
    });
}

/// The operator and query before the cursor (`onKeyUp`), as a byte range
/// starting at the operator.
fn current(text: &str) -> Option<(char, usize, String)> {
    for op in ['@', ':', '#', '%'] {
        let Some(ix) = text.rfind(op) else { continue };
        let q = &text[ix + op.len_utf8()..];
        if q.chars()
            .any(|c| c.is_whitespace() || c == '@' || c == ':' || c == '#')
        {
            continue;
        }
        if (op == ':' || op == '%') && q.is_empty() {
            continue;
        }
        return Some((op, ix, q.to_lowercase()));
    }
    None
}

fn search(s: &AppState, channel: &str, op: char, query: &str) -> Vec<Match> {
    let server = s.store.channels.get(channel).and_then(|c| match c {
        v0::Channel::TextChannel { server, .. } => Some(server.clone()),
        _ => None,
    });
    match op {
        ':' => {
            // `MAPPED_EMOJI_KEYS` and the custom emoji, by name
            let mut space: Vec<(String, Entry, String)> = Vec::new();
            for (emoji, names, _) in crate::ui::emoji_data::EMOJI {
                for n in names.split(' ') {
                    space.push((
                        n.to_owned(),
                        Entry::Unicode {
                            emoji: (*emoji).to_owned(),
                            shortcode: n.to_owned(),
                        },
                        (*emoji).to_owned(),
                    ));
                }
            }
            for e in s.store.emojis.values() {
                space.push((
                    e.name.clone(),
                    Entry::Custom {
                        id: e.id.clone(),
                        shortcode: e.name.clone(),
                    },
                    format!(":{}:", e.id),
                ));
            }
            space.sort_by(|a, b| a.0.cmp(&b.0));
            space
                .into_iter()
                .filter(|(n, _, _)| n.contains(query))
                .take(10)
                .map(|(_, entry, replacement)| Match { entry, replacement })
                .collect()
        }
        '@' => {
            let mut people: Vec<(String, String, Option<String>)> = match &server {
                Some(sv) => s
                    .store
                    .members
                    .keys()
                    .filter(|(srv, _)| srv == sv)
                    .map(|(_, u)| {
                        let name = crate::ui::people::name_in(&s.store, u, Some(sv));
                        let username = s.store.users.get(u).map(|x| x.username.clone());
                        (u.clone(), name, username)
                    })
                    .collect(),
                None => s
                    .store
                    .users
                    .values()
                    .map(|u| {
                        (
                            u.id.clone(),
                            crate::ui::people::name_in(&s.store, &u.id, None),
                            None,
                        )
                    })
                    .collect(),
            };
            people.sort_by(|a, b| compare_names(&a.1, &b.1));
            people
                .into_iter()
                .filter(|(_, name, user)| {
                    text_matches(Some(name), query) || text_matches(user.as_deref(), query)
                })
                .take(10)
                .map(|(id, name, username)| {
                    let handle = username.filter(|u| *u != name).map(|u| {
                        let disc = s
                            .store
                            .users
                            .get(&id)
                            .map(|x| x.discriminator.clone())
                            .unwrap_or_default();
                        if disc.is_empty() {
                            u
                        } else {
                            format!("{u}#{disc}")
                        }
                    });
                    Match {
                        replacement: format!("<@{id}>"),
                        entry: Entry::User {
                            avatar: user_avatar(s, &id, server.as_deref()),
                            id,
                            name,
                            handle,
                        },
                    }
                })
                .collect()
        }
        '%' => {
            let Some(srv) = server.as_ref().and_then(|sv| s.store.servers.get(sv)) else {
                return vec![];
            };
            let mut roles: Vec<(&String, &v0::Role)> = srv.roles.iter().collect();
            roles.sort_by(|a, b| a.1.name.cmp(&b.1.name));
            roles
                .into_iter()
                .filter(|(_, r)| text_matches(Some(&r.name), query))
                .take(10)
                .map(|(id, r)| Match {
                    replacement: format!("<%{id}>"),
                    entry: Entry::Role {
                        name: r.name.clone(),
                        colour: r.colour.clone(),
                    },
                })
                .collect()
        }
        '#' => {
            let ids: Vec<String> = match server.as_ref().and_then(|sv| s.store.servers.get(sv)) {
                Some(srv) => srv.channels.clone(),
                None => s.store.channels.keys().cloned().collect(),
            };
            let mut chans: Vec<(String, String, &'static str)> = ids
                .iter()
                .filter_map(|id| match s.store.channels.get(id)? {
                    v0::Channel::TextChannel { name, .. } => Some((
                        id.clone(),
                        name.clone(),
                        crate::ui::channel_glyph::channel_glyph(s, id),
                    )),
                    v0::Channel::Group { name, .. } => Some((id.clone(), name.clone(), "hash")),
                    _ => None,
                })
                .collect();
            chans.sort_by(|a, b| a.1.cmp(&b.1));
            chans
                .into_iter()
                .filter(|(_, n, _)| text_matches(Some(n), query))
                .take(10)
                .map(|(id, name, glyph)| Match {
                    replacement: format!("<#{id}>"),
                    entry: Entry::Channel { name, glyph },
                })
                .collect()
        }
        _ => vec![],
    }
}

/// Works out the matches for the box's text and draws them above it.
pub fn popup(
    state: &Entity<AppState>,
    channel: &str,
    composer: &Entity<TextareaState>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (text, cursor, focused, collapsed) = {
        let c = composer.read(cx);
        let range = c.selected_range();
        (
            c.value().to_string(),
            c.cursor(),
            c.focus_handle(cx).is_focused(window),
            range.start == range.end,
        )
    };
    let key = (text.clone(), cursor);
    let found = (focused && collapsed && cursor <= text.len() && text.is_char_boundary(cursor))
        .then(|| current(&text[..cursor]))
        .flatten();
    let changed = cx.try_global::<Ac>().is_none_or(|g| g.key != key);
    if changed {
        let matches = match &found {
            Some((op, _, q)) => search(state.read(cx), channel, *op, q),
            None => vec![],
        };
        let g = ac(cx);
        g.composer = Some(composer.downgrade());
        g.key = key.clone();
        g.selection = 0;
        g.range = found.as_ref().map(|(_, ix, _)| *ix..cursor).unwrap_or(0..0);
        g.matches = if g.dismissed.as_ref() == Some(&key) {
            vec![]
        } else {
            matches
        };
    } else if !focused {
        ac(cx).matches.clear();
    }
    let g = cx.try_global::<Ac>()?;
    if g.matches.is_empty() {
        return None;
    }
    let p = colors(cx);
    let rtl = is_rtl();
    let rows: Vec<AnyElement> = g
        .matches
        .iter()
        .enumerate()
        .map(|(i, m)| entry(i, m, i == g.selection, &p, state, cx))
        .collect();
    Some(
        // a zero-high strip right above the message box; the list grows up
        div()
            .relative()
            .w_full()
            .h(px(0.))
            .child(
                deferred(
                    div()
                        .absolute()
                        .bottom(px(4.))
                        .left(px(12.))
                        .right(px(12.))
                        .child(
                            v_flex()
                                .id("autocomplete")
                                .occlude()
                                .py(px(8.))
                                .rounded(px(4.))
                                .bg(tokens::popover_bg())
                                .border_1()
                                .border_color(tokens::popover_border())
                                .shadow_md()
                                .text_color(p.fg_primary)
                                .when(rtl, |d| d.items_end())
                                .children(rows),
                        ),
                )
                .with_priority(2),
            )
            .into_any_element(),
    )
}

fn entry(
    i: usize,
    m: &Match,
    selected: bool,
    p: &Palette,
    state: &Entity<AppState>,
    cx: &App,
) -> AnyElement {
    let rtl = is_rtl();
    let name = |s: String| div().text_size(px(14.4)).child(s);
    let body: Vec<AnyElement> = match &m.entry {
        Entry::Unicode { emoji, shortcode } => vec![
            crate::ui::emoji_box::unicode(emoji, 22.4),
            name(format!(":{shortcode}:")).into_any_element(),
        ],
        Entry::Custom { id, shortcode } => vec![
            crate::ui::poll::emoji(state.read(cx), id, 22.4),
            name(format!(":{shortcode}:")).into_any_element(),
        ],
        Entry::User {
            id,
            name: n,
            handle,
            avatar: a,
        } => {
            let mut v = vec![
                avatar(a.clone(), 24., p, None),
                name(n.clone()).into_any_element(),
            ];
            // `ServerTag userId inert spaced`: the server tag they wear
            if let Some(w) = state
                .read(cx)
                .store
                .users
                .get(id)
                .and_then(|u| u.server_tag.as_ref())
                .filter(|w| !w.tag.is_empty())
            {
                let look = crate::ui::settings::server::server_tag::Look {
                    tag: w.tag.clone(),
                    badge: w.badge.clone(),
                    colour: w.colour.clone(),
                };
                v.push(crate::ui::settings::server::server_tag::pill(p, &look).into_any_element());
            }
            if let Some(h) = handle {
                v.push(
                    div()
                        .text_size(px(14.4))
                        .text_color(p.fg_muted)
                        .child(format!("@{h}"))
                        .into_any_element(),
                );
            }
            v
        }
        Entry::Role { name: n, colour } => {
            let c = colour
                .as_deref()
                .and_then(crate::ui::chat::css_colour)
                .unwrap_or(p.fg_primary);
            vec![
                name(n.clone())
                    .text_color(c)
                    .font_weight(FontWeight::MEDIUM)
                    .into_any_element(),
            ]
        }
        Entry::Channel { name: n, glyph } => vec![
            div()
                .w(px(20.))
                .flex_none()
                .when(!rtl, |d| d.mr(px(8.)))
                .when(rtl, |d| d.ml(px(8.)))
                .child(crate::ui::menus::icons::icon(glyph, 20., p.fg_muted))
                .into_any_element(),
            name(n.clone()).into_any_element(),
        ],
    };
    let hover = p.fg_primary.opacity(0.08);
    crate::ui::kit::hrow()
        .id(SharedString::from(format!("ac:{i}")))
        .w_full()
        .gap(px(6.))
        .py(px(4.))
        .px(px(8.))
        .cursor_pointer()
        .when(selected, |d| d.bg(hover))
        .on_hover(move |h, _, cx| {
            if *h {
                ac(cx).selection = i;
                cx.refresh_windows();
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            select(i, window, cx);
        })
        .children(body)
        .into_any_element()
}

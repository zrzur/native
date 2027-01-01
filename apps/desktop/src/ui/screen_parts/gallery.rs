//! (lane tall) What can be added to the arrangement, and the box that
//! chooses the places of a shortcuts widget. Two of the app's usual boxes.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission;
use zrzur_i18n::t;

use super::{arrange, board, grid};
use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::kit::hrow;
use crate::ui::menus::icons::icon;
use crate::ui::modals::frame::{self, Action, Frame, Size};
use crate::ui::settings::screen_layout::{self as store, MAX_PARTS, Part};

/// One thing to add: its kind, its icon, its name, a place it opens with
struct Offer {
    kind: &'static str,
    glyph: &'static str,
    name: String,
    path: Option<String>,
}

/// The same thing twice is only useful where each shows something else
fn many(kind: &str) -> bool {
    matches!(kind, "place" | "picture" | "shortcuts")
}

fn there(parts: &[Part], offer: &Offer) -> bool {
    match &offer.path {
        Some(path) => parts.iter().any(|p| p.path.as_ref() == Some(path)),
        None => !many(offer.kind) && parts.iter().any(|p| p.kind == offer.kind),
    }
}

fn offers(s: &AppState) -> [Vec<Offer>; 2] {
    let o = |kind, glyph, name: std::borrow::Cow<'static, str>| Offer {
        kind,
        glyph,
        name: name.into_owned(),
        path: None,
    };
    let widgets = vec![
        o("clock", "clock", t("Clock and date")),
        o("picture", "image", t("Picture")),
        o("shortcuts", "squares-four", t("Shortcuts")),
        o("voice", "speaker-high", t("In voice now")),
        o("friends", "users", t("Friends online")),
        o("chats", "chat-circle", t("Conversations")),
        o("events", "calendar", t("Coming events")),
        o("mentions", "at", t("Mentions")),
    ];
    let mut parts = vec![
        o("chips", "dots-three", t("Channels in one line")),
        o("channels", "list", t("Channel list")),
        o("members", "users-three", t("Members")),
        o("place", "compass", t("A place of its own")),
        o("call", "waveform", t("The call")),
        o("stage", "monitor", t("Screen share")),
        o("callchat", "chat-centered-text", t("Call chat")),
        Offer {
            path: Some("/video".into()),
            ..o("place", "play", t("Video"))
        },
    ];
    let notes = s.store.channels.values().find_map(|c| match c {
        v0::Channel::SavedMessages { id, .. } => Some(id.clone()),
        _ => None,
    });
    if let Some(id) = notes {
        parts.push(Offer {
            path: Some(format!("/channel/{id}")),
            ..o("place", "notebook", t("Saved notes"))
        });
    }
    [widgets, parts]
}

struct Gallery {
    state: Entity<AppState>,
}

pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let st = state.clone();
    let view = cx.new(|_| Gallery { state: st });
    frame::open(window, cx, Size::Px(474), false, view);
}

fn add(
    state: &Entity<AppState>,
    kind: &str,
    path: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let own = path.is_none();
    let Some((parts, id)) = grid::add(&store::get().parts, kind, path, board::area().w) else {
        return;
    };
    arrange::commit(parts, cx);
    frame::close(window, cx);
    if own && matches!(kind, "place" | "picture" | "shortcuts") {
        // what it shows is asked at once
        let st = state.clone();
        window.defer(cx, move |window, cx| {
            if let Some(part) = store::get().parts.into_iter().find(|p| p.id == id) {
                super::change_content(&st, &part, window, cx);
            }
        });
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = store::get().parts;
        let full = parts.len() >= MAX_PARTS;
        let [widgets, own] = offers(self.state.read(cx));
        let mut body = v_flex().w_full().gap(px(14.));
        for (title, list) in [(t("Widgets"), widgets), (t("Parts of Zrzur"), own)] {
            let mut rows = v_flex().w_full().gap(px(4.));
            let mut list = list.into_iter().peekable();
            while list.peek().is_some() {
                let mut line = hrow().w_full().gap(px(8.));
                for _ in 0..2 {
                    let Some(offer) = list.next() else {
                        line = line.child(div().flex_1());
                        continue;
                    };
                    let off = full || there(&parts, &offer);
                    let (st, kind, path) = (self.state.clone(), offer.kind, offer.path.clone());
                    line = line.child(
                        hrow()
                            .id(SharedString::from(format!(
                                "add-{}-{}",
                                offer.kind, offer.glyph
                            )))
                            .flex_1()
                            .min_w_0()
                            .h(px(40.))
                            .px(px(10.))
                            .gap(px(10.))
                            .rounded(px(8.))
                            .when(off, |d| d.opacity(0.4))
                            .when(!off, |d| {
                                d.cursor_pointer()
                                    .hover(|d| d.bg(tok::nav_hover()))
                                    .active(|d| d.bg(tok::nav_selected()))
                                    .on_click(move |_, window, cx| {
                                        add(&st, kind, path.clone(), window, cx)
                                    })
                            })
                            .child(icon(offer.glyph, 20., tok::fg_secondary()))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .text_color(tok::fg_primary())
                                    .child(offer.name),
                            ),
                    );
                }
                rows = rows.child(line);
            }
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(
                        hrow().px(px(10.)).child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(tok::fg_muted())
                                .child(title.into_owned()),
                        ),
                    )
                    .child(rows),
            );
        }
        let frame = Frame::new("parts-gallery").title(t("Add to your arrangement").into_owned());
        if full {
            frame.description(t("It is full. Remove a part to add another.").into_owned())
        } else {
            frame
        }
        .child(body)
    }
}

// ---------------------------------------------------------------- shortcuts

/// The most places one shortcuts widget holds
pub const MAX_SHORTCUTS: usize = 24;

struct Shortcuts {
    state: Entity<AppState>,
    part: String,
    find: Entity<InputState>,
}

pub fn open_shortcuts(state: &Entity<AppState>, part: &str, window: &mut Window, cx: &mut App) {
    let (st, part) = (state.clone(), part.to_owned());
    let view = cx.new(|cx| {
        let find = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Find a channel, a server or a conversation").into_owned())
        });
        cx.subscribe(&find, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Shortcuts {
            state: st,
            part,
            find,
        }
    });
    // the choice is saved as it is made: remember what was there for Undo
    arrange::remember(store::get().parts);
    frame::open(window, cx, Size::Px(474), false, view);
}

#[derive(Clone)]
enum Line {
    Head(String),
    Place {
        path: String,
        name: String,
        glyph: &'static str,
    },
}

fn lines(s: &AppState, find: &str) -> Vec<Line> {
    let find = find.trim().to_lowercase();
    let hit = |name: &str| find.is_empty() || name.to_lowercase().contains(&find);
    let mut out = vec![];
    let group = |head: String, places: Vec<Line>, out: &mut Vec<Line>| {
        if !places.is_empty() {
            out.push(Line::Head(head));
            out.extend(places);
        }
    };
    let pages = ["/", "/friends", "/events", "/discover", "/video"]
        .into_iter()
        .map(|path| {
            let l = crate::ui::tabs::label(s, path, false);
            Line::Place {
                path: path.to_owned(),
                name: l.name,
                glyph: l.icon.unwrap_or("compass"),
            }
        })
        .filter(|l| matches!(l, Line::Place { name, .. } if hit(name)))
        .collect();
    group(t("Pages").into_owned(), pages, &mut out);
    let conversations = s
        .store
        .conversations()
        .into_iter()
        .map(super::channel_id)
        .map(|id| {
            let path = format!("/channel/{id}");
            let l = crate::ui::tabs::label(s, &path, false);
            Line::Place {
                path,
                name: l.name,
                glyph: l.icon.unwrap_or("chat-circle"),
            }
        })
        .filter(|l| matches!(l, Line::Place { name, .. } if !name.is_empty() && hit(name)))
        .collect();
    group(t("Conversations").into_owned(), conversations, &mut out);
    for server in s.store.ordered_servers() {
        let whole = hit(&server.name);
        let mut places = vec![];
        if whole {
            places.push(Line::Place {
                path: format!("/server/{}", server.id),
                name: server.name.clone(),
                glyph: "house",
            });
        }
        for id in s
            .store
            .server_layout(server)
            .into_iter()
            .flat_map(|(_, l)| l)
        {
            if let Some(v0::Channel::TextChannel {
                name, parent: None, ..
            }) = s.store.channels.get(&id)
                && (whole || hit(name))
                && zrzur_core::permissions::can(&s.store, &id, Permission::ViewChannel)
            {
                let glyph = if crate::ui::voice_channel::is_voice(s, &id) {
                    "speaker-high"
                } else {
                    "hash"
                };
                places.push(Line::Place {
                    path: format!("/server/{}/channel/{id}", server.id),
                    name: name.clone(),
                    glyph,
                });
            }
        }
        group(server.name.clone(), places, &mut out);
    }
    out
}

/// A place chosen or taken back; no more than [`MAX_SHORTCUTS`]
pub fn toggle(items: &mut Vec<String>, path: &str) {
    match items.iter().position(|p| p == path) {
        Some(i) => {
            items.remove(i);
        }
        None if items.len() < MAX_SHORTCUTS => items.push(path.to_owned()),
        None => {}
    }
}

impl Render for Shortcuts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = lines(self.state.read(cx), &self.find.read(cx).value());
        let chosen = store::get()
            .parts
            .into_iter()
            .find(|p| p.id == self.part)
            .map(|p| p.items)
            .unwrap_or_default();
        let count = chosen.len();
        let part = self.part.clone();
        let view = cx.entity().downgrade();
        let state = self.state.clone();
        let rows = gpui::uniform_list("shortcut-places", list.len(), move |range, _, cx| {
            range
                .map(|i| -> AnyElement {
                    match list[i].clone() {
                        Line::Head(name) => hrow()
                            .w_full()
                            .h(px(34.))
                            .px(px(10.))
                            .items_end()
                            .pb(px(4.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tok::fg_muted())
                                    .child(crate::ui::dir_text::auto_one(&name)),
                            )
                            .into_any_element(),
                        Line::Place { path, name, glyph } => {
                            use crate::ui::sidebar::Attention;
                            let on = chosen.contains(&path);
                            let (part, view) = (part.clone(), view.clone());
                            // whose conversation it is: its own picture
                            let face = if path.starts_with("/channel/") {
                                super::widgets::place_face(
                                    state.read(cx),
                                    &crate::ui::colors(cx),
                                    &path,
                                    20.,
                                )
                                .0
                            } else {
                                icon(glyph, 18., tok::fg_muted()).into_any_element()
                            };
                            crate::ui::sidebar::menu_button(
                                SharedString::from(format!("shortcut-pick-{path}")),
                                if on {
                                    Attention::Selected
                                } else {
                                    Attention::Normal
                                },
                                div()
                                    .flex_none()
                                    .w(px(20.))
                                    .flex()
                                    .justify_center()
                                    .child(face),
                                true,
                            )
                            .mx_0()
                            .w_full()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(crate::ui::is_rtl(), |d| d.text_right())
                                    .child(crate::ui::dir_text::auto_one(&name)),
                            )
                            .on_click(move |_, _, cx| {
                                store::change(|l| {
                                    if let Some(p) = l.parts.iter_mut().find(|p| p.id == part) {
                                        toggle(&mut p.items, &path);
                                    }
                                });
                                cx.refresh_windows();
                                let _ = view.update(cx, |_, cx| cx.notify());
                            })
                            .into_any_element()
                        }
                    }
                })
                .collect()
        });
        let high = (f32::from(window.viewport_size().height) - 330.).clamp(160., 440.);
        Frame::new("shortcuts-box")
            .title(t("Shortcuts").into_owned())
            .description(crate::ui::tf(
                "{0} of {1} chosen",
                &[
                    crate::ui::arg(count.to_string()),
                    crate::ui::arg(MAX_SHORTCUTS.to_string()),
                ],
            ))
            .show_close(false)
            .action(
                Action::new(t("Done").into_owned()).on_click(|window, cx| frame::close(window, cx)),
            )
            .child(
                crate::ui::kit::TextField::new("shortcuts-find", &self.find)
                    .start_icon("magnifying-glass"),
            )
            .child(
                div()
                    .w_full()
                    .h(px(high))
                    .pt(px(8.))
                    .child(rows.size_full()),
            )
    }
}

/// `screen-parts gallery`, `screen-parts shut` (the open box), `screen-parts set <n>`
#[cfg(debug_assertions)]
pub fn dev(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    let part = arg
        .strip_prefix("set ")
        .and_then(|n| n.trim().parse::<usize>().ok())
        .and_then(|n| store::get().parts.into_iter().nth(n));
    let state = state.clone();
    for handle in cx.windows() {
        let (state, part) = (state.clone(), part.clone());
        if handle
            .update(cx, |_, window, cx| match part {
                Some(part) => super::change_content(&state, &part, window, cx),
                None if arg == "shut" => frame::close(window, cx),
                None => open(&state, window, cx),
            })
            .is_ok()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_chosen_and_taken_back() {
        let mut items = vec![];
        toggle(&mut items, "/friends");
        toggle(&mut items, "/events");
        toggle(&mut items, "/friends");
        assert_eq!(items, ["/events"]);
        for i in 0..40 {
            toggle(&mut items, &format!("/channel/{i}"));
        }
        assert_eq!(items.len(), MAX_SHORTCUTS);
    }

    #[test]
    fn one_of_each_but_places_and_pictures() {
        let parts = vec![
            store::make("clock", 10., None),
            store::make("place", 10., Some("/video".into())),
            store::make("picture", 10., None),
        ];
        let o = |kind, path: Option<&str>| Offer {
            kind,
            glyph: "x",
            name: String::new(),
            path: path.map(str::to_owned),
        };
        assert!(there(&parts, &o("clock", None)));
        assert!(there(&parts, &o("place", Some("/video"))));
        assert!(!there(&parts, &o("place", None)));
        assert!(!there(&parts, &o("picture", None)));
        assert!(!there(&parts, &o("voice", None)));
    }
}

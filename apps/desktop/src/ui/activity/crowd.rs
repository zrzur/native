//! The people under the activity: one row of a fixed height however many are
//! in the room. Who speaks has a place in it, then who plays, then who has a
//! camera on; the rest are a number that opens the whole list. Only the
//! people in the row are drawn, so only their cameras are received.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, uniform_list,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::v_flex;
use zrzur_i18n::t;
use zrzur_voice::VideoSource;

use super::shown;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::user_avatar;
use crate::ui::dir_text::name_one;
use crate::ui::frame::tok;
use crate::ui::kit::hrow;
use crate::ui::modals::frame::{self, Frame};
use crate::ui::voice::tile::{self, TileData};
use crate::voice;

pub const TILE: (f32, f32) = (128., 72.);
const GAP: f32 = 8.;
/// The speaking ring reaches so far outside a tile
const RING: f32 = 4.;
pub const HEIGHT: f32 = TILE.1 + 2. * RING;
/// Somebody who spoke keeps a place this long, so that a talk between
/// several people does not move the row
const HEARD: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Row {
    room: String,
    seats: Vec<String>,
    heard: HashMap<String, Instant>,
}

thread_local! {
    static ROW: RefCell<Row> = RefCell::default();
}

/// How many tiles stand side by side in `width`
fn places(width: f32) -> usize {
    (((width - 2. * RING + GAP) / (TILE.0 + GAP)).floor() as usize).max(1)
}

/// Who sits in the `n` seats. `all`: everybody in order, with how much they
/// are wanted there (0 the most). Who stays keeps their seat; who comes takes
/// one that is free.
fn seat(was: &[String], all: &[(String, u8)], n: usize) -> Vec<String> {
    let mut wanted: Vec<(u8, bool, usize)> = all.iter().enumerate().map(|(i, (id, rank))| (*rank, !was.contains(id), i)).collect();
    wanted.sort_unstable();
    wanted.truncate(n);
    let mut come: Vec<&String> = wanted.iter().map(|w| &all[w.2].0).collect();
    let mut seats: Vec<Option<String>> = was
        .iter()
        .take(n)
        .map(|id| {
            let at = come.iter().position(|c| *c == id)?;
            Some(come.remove(at).clone())
        })
        .collect();
    // somebody of the row that got shorter is as good as new
    let mut come = come.into_iter().cloned();
    for s in seats.iter_mut().filter(|s| s.is_none()) {
        *s = come.next();
    }
    seats.into_iter().flatten().chain(come).collect()
}

fn id_of(d: &TileData) -> String {
    if d.is_screen() { format!("{}:screen", d.key.0) } else { d.key.0.clone() }
}

/// The row under the activity, always [`HEIGHT`] high
pub fn row(state: &Entity<AppState>, room: &str, list: &[TileData], width: f32, p: &Palette) -> AnyElement {
    let n = places(width);
    let shown: Vec<&TileData> = if list.len() <= n {
        ROW.with_borrow_mut(|r| r.seats.clear());
        list.iter().collect()
    } else {
        let now = Instant::now();
        let all: Vec<(String, u8)> = ROW.with_borrow_mut(|r| {
            if r.room != room {
                *r = Row { room: room.to_owned(), ..Default::default() };
            }
            for d in list.iter().filter(|d| d.speaking) {
                r.heard.insert(d.key.0.clone(), now);
            }
            r.heard.retain(|_, at| now.duration_since(*at) < HEARD);
            list.iter()
                .map(|d| {
                    let rank = if d.is_screen() || r.heard.contains_key(&d.key.0) {
                        0
                    } else if shown::plays(room, &d.key.0) {
                        1
                    } else if d.camera {
                        2
                    } else {
                        3
                    };
                    (id_of(d), rank)
                })
                .collect()
        });
        // the last place says how many more there are
        let seats = ROW.with_borrow_mut(|r| {
            r.seats = seat(&r.seats, &all, n.saturating_sub(1));
            r.seats.clone()
        });
        let by: HashMap<String, &TileData> = list.iter().map(|d| (id_of(d), d)).collect();
        seats.iter().filter_map(|id| by.get(id).copied()).collect()
    };
    let more = list.len() - shown.len();
    let st = state.clone();
    hrow()
        .id("activity-people")
        .flex_none()
        .w_full()
        .h(px(HEIGHT))
        .p(px(RING))
        .gap(px(GAP))
        .justify_center()
        .children(shown.into_iter().map(|d| tile::render(d, TILE.0, TILE.1, p)))
        .when(more > 0, |r| {
            r.child(
                div()
                    .id("activity-people-all")
                    .role(gpui::Role::Button)
                    .aria_label(t("In the room").into_owned())
                    .flex_none()
                    .w(px(TILE.0))
                    .h(px(TILE.1))
                    .rounded(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(tok::bg_sidebar())
                    .border_1()
                    .border_color(tok::border_subtle())
                    .hover(|d| d.border_color(tok::border_strong()).bg(tok::nav_hover()))
                    .active(|d| d.opacity(0.85))
                    .cursor_pointer()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Show everyone").into_owned()))
                    .child(format!("+{more}"))
                    .on_click(move |_, window, cx| open(&st, window, cx)),
            )
        })
        .into_any_element()
}

// ------------------------------------------------------------- everybody

const LINE: f32 = 44.;

struct Everyone {
    state: Entity<AppState>,
    query: Entity<InputState>,
    _subs: Vec<Subscription>,
}

/// Everybody in the room, with a search
pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search").into_owned()));
        let mut subs = vec![cx.subscribe(&query, |_: &mut Everyone, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })];
        subs.extend(voice::get(cx).map(|v| cx.observe(&v, |_, _, cx| cx.notify())));
        Everyone { state: state.clone(), query, _subs: subs }
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    let query = view.read(cx).query.clone();
    query.update(cx, |s, cx| s.focus(window, cx));
    #[cfg(debug_assertions)]
    crate::ui::modals::dev_view(cx, &view, |this, cmd, arg, window, cx| {
        if cmd == "search" {
            this.query.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx));
        }
    });
}

impl Everyone {
    /// Who matches, those who play first
    fn list(&self, room: &str, cx: &App) -> (usize, Vec<TileData>) {
        let Some(v) = voice::get(cx) else { return Default::default() };
        let mut all: Vec<TileData> = crate::ui::voice::room::everyone(&self.state, v.read(cx), cx).into_iter().filter(|d| d.key.1 == VideoSource::Camera).collect();
        let count = all.len();
        let query = self.query.read(cx).value().to_string();
        all.retain(|d| zrzur_logic::common::arabic_fold::any_text_matches(&[Some(d.name.as_str())], &query));
        all.sort_by_cached_key(|d| (!shown::plays(room, &d.key.0), !d.camera));
        (count, all)
    }

    fn line(&self, room: &str, d: &TileData, p: &Palette, cx: &App) -> AnyElement {
        let server = super::view::server_of(self.state.read(cx), room);
        let (st, who) = (self.state.clone(), d.key.0.clone());
        let picture = crate::ui::kit::avatar::Avatar::new(user_avatar(self.state.read(cx), &d.key.0, server.as_deref()), d.name.clone(), 32.);
        div()
            .h(px(LINE))
            .w_full()
            .child(
                hrow()
                    .id(SharedString::from(format!("in-room:{}", d.key.0)))
                    .size_full()
                    .gap(px(12.))
                    .px(px(8.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .text_color(p.fg_primary)
                    .hover(|d| d.bg(tok::nav_hover()))
                    .on_click(move |ev, window, cx| crate::ui::profile::open_card(window, cx, &st, &who, server.clone(), ev.position()))
                    .child(picture)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .when(d.speaking, |n| n.text_color(tok::presence_online()))
                            .child(name_one(d.name.clone())),
                    )
                    .child(
                        hrow()
                            .flex_none()
                            .gap(px(8.))
                            .children(tile::user_icons(d, tok::fg_muted()))
                            .children(shown::plays(room, &d.key.0).then(|| crate::ui::kit::icon(crate::ui::room_apps::SIGN, 16., tok::fg_muted()))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for Everyone {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = voice::current_channel(cx).unwrap_or_default();
        let (count, all) = self.list(&room, cx);
        let p = crate::ui::colors(cx);
        let n = all.len();
        let all = std::rc::Rc::new(all);
        let list = uniform_list(
            "in-room-list",
            n,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let p = crate::ui::colors(cx);
                let rows = range.filter_map(|i| all.get(i)).map(|d| this.line(&room, d, &p, cx)).collect();
                crate::image_cache::held_rows(rows, cx)
            }),
        )
        .size_full();
        Frame::new("in-room").title(format!("{} · {count}", t("In the room"))).child(
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(frame::text_field(window, cx, None, &self.query, None))
                .child(
                    div().h(px(LINE * 8.)).w_full().child(if n == 0 {
                        div().w_full().pt(px(24.)).text_center().text_size(px(14.)).text_color(p.fg_secondary).child(t("Nobody").into_owned()).into_any_element()
                    } else {
                        list.into_any_element()
                    }),
                ),
        )
    }
}

/// Development builds: `activity crowd <people> <playing> <cameras> [burst]`:
/// so many made-up people in the call, some of them speaking; `burst`: twenty
/// leave and come back within a second, again and again; `crowd 0` ends it.
#[cfg(debug_assertions)]
pub fn dev(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    thread_local! {
        static TURN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let words: Vec<&str> = arg.split_whitespace().collect();
    let n = |i: usize| words.get(i).and_then(|w| w.parse::<usize>().ok()).unwrap_or(0);
    let (people, playing, cameras, burst) = (n(0), n(1), n(2), words.contains(&"burst"));
    let turn = TURN.get() + 1;
    TURN.set(turn);
    let id = |i: usize| format!("crowd-{i:03}");
    let Some(call) = voice::get(cx) else { return };
    let Some(room) = call.read(cx).channel.clone() else { return };
    state.update(cx, |s, _| {
        let Some(me) = s.store.me().and_then(|u| serde_json::to_value(u).ok()) else { return };
        for i in 0..people {
            let name = match i % 5 {
                0 => format!("Lina {i}"),
                1 => format!("سامي {i}"),
                2 => format!("Alexander von Hohenstein {i}"),
                3 => format!("يوسف عبد الرحمن الدمشقي {i}"),
                _ => format!("Bird{i}"),
            };
            let mut u = me.clone();
            u["_id"] = id(i).into();
            u["username"] = format!("crowd{i}").into();
            u["display_name"] = name.into();
            match serde_json::from_value(u) {
                Ok(u) => drop(s.store.users.insert(id(i), u)),
                Err(e) => log::warn!("crowd: {e}"),
            }
        }
    });
    let there = move |v: &mut voice::VoiceState, i: usize, on: bool| v.dev_person(&id(i), on, i % 7 == 3 && i / 7 < cameras, false);
    call.update(cx, |v, cx| {
        (0..300).for_each(|i| there(v, i, i < people));
        cx.notify();
    });
    let play = move |n: usize| {
        super::ui(|u| {
            if let Some(a) = u.rooms.get_mut(&room) {
                a.people.retain(|p| !p.starts_with("crowd-"));
                a.people.extend((0..n).map(|i| format!("crowd-{i:03}")));
            }
        })
    };
    play(playing);
    cx.refresh_windows();
    if people == 0 {
        return;
    }
    let call = call.downgrade();
    cx.spawn(async move |cx| {
        let mut n = 0u32;
        loop {
            cx.background_executor().timer(Duration::from_millis(66)).await;
            n += 1;
            let on = call.update(cx, |v, cx| {
                if TURN.get() != turn {
                    return false;
                }
                // six voices, one of them changing every half second
                if n % 8 == 0 {
                    let k = (n / 8) as usize;
                    v.dev_speaks(&id((k * 37) % people), true);
                    v.dev_speaks(&id((k.saturating_sub(6) * 37) % people), false);
                    cx.notify();
                }
                let seen = crate::ui::voice::views::on_screen(1.).unwrap_or_default();
                for i in (0..people).filter(|i| i % 7 == 3 && i / 7 < cameras) {
                    if n < 3 || seen.contains_key(&(id(i), VideoSource::Camera)) {
                        v.dev_picture(&id(i), n, cx);
                        cx.notify();
                    }
                }
                if burst {
                    let k = (n % 60) as usize;
                    if k < 40 && people > 40 {
                        there(v, people - 1 - k % 20, k >= 20);
                        cx.notify();
                    }
                }
                true
            });
            if !matches!(on, Ok(true)) {
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(s: &str) -> Vec<String> {
        s.chars().map(|c| c.to_string()).collect()
    }
    fn all(s: &str, rank: impl Fn(char) -> u8) -> Vec<(String, u8)> {
        s.chars().map(|c| (c.to_string(), rank(c))).collect()
    }

    #[test]
    fn who_speaks_gets_a_place_and_nobody_else_moves() {
        let first = seat(&[], &all("abcdef", |_| 3), 3);
        assert_eq!(first, ids("abc"));
        // e speaks: the last one of the least wanted makes room
        assert_eq!(seat(&first, &all("abcdef", |c| if c == 'e' { 0 } else { 3 }), 3), ids("abe"));
        // who plays goes before a camera, a camera before the rest
        assert_eq!(seat(&[], &all("abcdef", |c| match c { 'f' => 0, 'd' => 1, 'b' => 2, _ => 3 }), 3), ids("fdb"));
        // quiet again: everybody keeps their seat
        assert_eq!(seat(&ids("abe"), &all("abcdef", |_| 3), 3), ids("abe"));
    }

    #[test]
    fn leaving_and_a_narrower_window() {
        assert_eq!(seat(&ids("abc"), &all("acdef", |_| 3), 3), ids("adc"));
        assert_eq!(seat(&ids("abc"), &all("abcdef", |_| 3), 2), ids("ab"));
        // who speaks stays when the row gets shorter
        assert_eq!(seat(&ids("abc"), &all("abcdef", |c| if c == 'c' { 0 } else { 3 }), 2), ids("ac"));
        assert_eq!(seat(&ids("abc"), &all("a", |_| 3), 3), ids("a"));
    }

    #[test]
    fn a_row_is_never_wider_than_its_place() {
        for w in [100., 280., 640., 1180., 1900.] {
            let n = places(w);
            assert!(n == 1 || n as f32 * TILE.0 + (n - 1) as f32 * GAP + 2. * RING <= w, "{w}");
        }
        assert_eq!(places(280.), 2);
    }
}

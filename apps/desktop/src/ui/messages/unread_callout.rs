//! `navigation/UnreadCallout.tsx`: in the server's channel list, a pill at
//! the top or the bottom when unread channels are scrolled out of sight —
//! "New unreads", or "# new mentions" in the mention colour when any of
//! them mention you (then only those count). A click scrolls the nearest
//! one to the middle.
//!
//! The web watches rows with an IntersectionObserver. Here each unread row
//! carries an invisible canvas that writes its bounds at paint time
//! ([`mark`]); the next frame compares them with the list's own bounds
//! (its [`ScrollHandle`], one per server).

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, InteractiveElement, IntoElement,
    ParentElement, Pixels, ScrollHandle, StatefulInteractiveElement, Styled, canvas, div, point,
    px,
};
use zrzur_i18n::t;

use crate::theme::Palette;
use crate::ui::menus::icons;
use crate::ui::tf;

#[derive(Default)]
struct Rows {
    /// the render count; a row's bounds count when written after the last render
    generation: u64,
    rows: HashMap<String, (Bounds<Pixels>, usize, u64)>,
    handles: HashMap<String, ScrollHandle>,
    /// the pill's row per server (for the dev click)
    targets: HashMap<String, String>,
}

thread_local! {
    static ROWS: RefCell<Rows> = RefCell::new(Rows::default());
}

/// The scroll handle of a server's channel list (`.track_scroll(&handle)`).
pub fn handle(server: &str) -> ScrollHandle {
    ROWS.with(|r| {
        r.borrow_mut()
            .handles
            .entry(server.to_owned())
            .or_default()
            .clone()
    })
}

/// An unread channel's row, marked so the callout knows where it is
/// (`data-unread`, `data-mentions`).
pub fn mark(channel: &str, unread: bool, mentions: usize, row: AnyElement) -> AnyElement {
    if !unread {
        return row;
    }
    let id = channel.to_owned();
    div()
        .relative()
        .child(row)
        .child(
            canvas(
                move |bounds, window, _| {
                    let moved = ROWS.with(|r| {
                        let mut r = r.borrow_mut();
                        let g = r.generation;
                        r.rows
                            .insert(id, (bounds, mentions, g))
                            .is_none_or(|(old, m, _)| old != bounds || m != mentions)
                    });
                    // the pill reads these bounds while drawing: draw once
                    // more when a row moved (a scroll), so it is not a frame late
                    if moved {
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Above,
    OnScreen,
    Below,
}

/// `calloutFor`: the pill for `server`'s list, or none.
pub fn callout(server: &str, p: &Palette, cx: &App) -> Option<AnyElement> {
    let (above, mentions, target) = ROWS.with(|r| {
        let mut r = r.borrow_mut();
        let g = r.generation;
        r.generation += 1;
        r.targets.remove(server);
        let view = r.handles.get(server)?.bounds();
        if view.size.height <= px(0.) {
            return None;
        }
        r.rows.retain(|_, (_, _, at)| *at + 1 >= g);
        let rows: Vec<(String, Bounds<Pixels>, usize)> = r
            .rows
            .iter()
            .filter(|(_, (_, _, at))| *at == g)
            .map(|(id, (b, m, _))| (id.clone(), *b, *m))
            .collect();
        // `selectRelevantRows`: the mentioned ones when there are any
        let any_mention = rows.iter().any(|(_, _, m)| *m > 0);
        let relevant: Vec<&(String, Bounds<Pixels>, usize)> = rows
            .iter()
            .filter(|(_, _, m)| !any_mention || *m > 0)
            .collect();
        let side = |b: &Bounds<Pixels>| {
            if b.bottom() <= view.top() {
                Side::Above
            } else if b.top() >= view.bottom() {
                Side::Below
            } else {
                Side::OnScreen
            }
        };
        if relevant.iter().any(|(_, b, _)| side(b) == Side::OnScreen) {
            return None;
        }
        let up: Vec<_> = relevant
            .iter()
            .filter(|(_, b, _)| side(b) == Side::Above)
            .collect();
        let down: Vec<_> = relevant
            .iter()
            .filter(|(_, b, _)| side(b) == Side::Below)
            .collect();
        let (above, off) = if !up.is_empty() {
            (true, up)
        } else {
            (false, down)
        };
        if off.is_empty() {
            return None;
        }
        let mentions: usize = off.iter().map(|(_, _, m)| *m).sum();
        // the nearest: the lowest above, the highest below
        let nearest = if above {
            off.iter().max_by(|a, b| {
                a.1.top()
                    .partial_cmp(&b.1.top())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        } else {
            off.iter().min_by(|a, b| {
                a.1.top()
                    .partial_cmp(&b.1.top())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        }
        .map(|(id, _, _)| id.clone());
        let nearest = nearest?;
        r.targets.insert(server.to_owned(), nearest.clone());
        Some((above, mentions, nearest))
    })?;
    let label = if mentions > 0 {
        tf(
            "{0, plural, one {# new mention} other {# new mentions}}",
            &[(mentions as u64).into()],
        )
    } else {
        t("New unreads").into_owned()
    };
    // `--md-sys-color-error` / `-primary` with their `on-` colours: dark
    // text on the light tones of dark themes, white on the deep ones
    let bg = if mentions > 0 { p.error } else { p.accent };
    let fg = if bg.l > 0.6 {
        gpui::hsla(bg.h, 0.6, 0.12, 1.)
    } else {
        gpui::white()
    };
    let server = server.to_owned();
    let pill = crate::ui::kit::hrow()
        .id("unread-callout")
        .gap(px(4.))
        .py(px(4.))
        .px(px(8.))
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor_pointer()
        .child(icons::icon(
            if above { "caret-up" } else { "caret-down" },
            16.,
            fg,
        ))
        .child(label)
        .on_click(move |_, _, cx| scroll_to(&server, &target, cx));
    let pill: AnyElement = if crate::ui::kit::motion::reduced(cx) {
        pill.into_any_element()
    } else {
        pill.with_animation(
            "unread-callout-in",
            Animation::new(Duration::from_millis(100)),
            |d, t| d.opacity(t),
        )
        .into_any_element()
    };
    Some(
        crate::ui::kit::hrow()
            .absolute()
            .left_0()
            .right_0()
            .justify_center()
            .map(|d| {
                if above {
                    d.top(px(4.))
                } else {
                    d.bottom(px(4.))
                }
            })
            .child(pill)
            .into_any_element(),
    )
}

/// `scrollToUnread`: bring `target` to the middle of the list.
fn scroll_to(server: &str, target: &str, cx: &mut App) {
    let h = handle(server);
    let row = ROWS.with(|r| r.borrow().rows.get(target).map(|(b, _, _)| *b));
    if let Some(b) = row {
        let view = h.bounds();
        let delta = b.center().y - view.center().y;
        let off = h.offset();
        let max = h.max_offset().y;
        let mut y = off.y - delta;
        if y > px(0.) {
            y = px(0.);
        }
        if y < -max {
            y = -max;
        }
        h.set_offset(point(off.x, y));
        cx.refresh_windows();
    }
}

/// Dev (`msgx-callout-click`): press the pill of `server`'s list, if shown;
/// logs the row and the scroll offset before and after.
pub fn dev_click(server: &str, cx: &mut App) {
    let Some(target) = ROWS.with(|r| r.borrow_mut().targets.remove(server)) else {
        log::warn!("msgx-callout-click: no pill");
        return;
    };
    let before = handle(server).offset().y;
    scroll_to(server, &target, cx);
    log::warn!(
        "msgx-callout-click: row {target}, offset {before:?} -> {:?}",
        handle(server).offset().y
    );
}

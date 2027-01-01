//! `bars/FloatingIndicator.tsx`, `bars/JumpToBottom.tsx` and
//! `bars/NewMessages.tsx`: the slim tab on the message box that leads back
//! to the newest message, and the accent strip under the channel header
//! that leads to the first unread one.
//!
//! The chat keeps its own `ListState`; these read it (`is_following_tail`)
//! to know whether the reader is away from the newest message. The last
//! read message of a channel as it was when the channel opened is noted by
//! `AppState::ack_current` through [`note_last_read`], before it marks the
//! channel read (`TextChannel.tsx` `lastId`).

use std::collections::HashMap;
use std::ops::Bound;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement,
    ListOffset, ListState, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    deferred, div, px,
};
use gpui_component::ActiveTheme as _;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::menus::icons;
use crate::ui::{arg, is_rtl, tf, time};
use zrzur_core::store::ChannelMessages;
use zrzur_i18n::t;

#[derive(Default)]
struct Bars {
    /// The channel the last read mark belongs to, and the mark (`lastId`):
    /// set once when a channel opens with unread messages
    opened: Option<String>,
    last_read: Option<String>,
    /// Per channel: the newest message when the reader left the bottom
    away: HashMap<String, String>,
}
impl gpui::Global for Bars {}

fn bars(cx: &mut App) -> &mut Bars {
    if !cx.has_global::<Bars>() {
        cx.set_global(Bars::default());
    }
    cx.global_mut::<Bars>()
}

/// `TextChannel.tsx`: "Store last unread message id". Called each time the
/// open channel is about to be marked read; only the first call after the
/// channel opened keeps the mark (later calls are the reader catching up).
pub fn note_last_read(channel: &str, unread: bool, last_id: Option<String>, cx: &mut App) {
    let b = bars(cx);
    if b.opened.as_deref() == Some(channel) {
        return;
    }
    b.opened = Some(channel.to_owned());
    b.last_read = if unread { last_id } else { None };
}

/// (lane chatfx) The last read message as it was when `channel` opened,
/// while it stands: the chat's inline "New" divider follows it.
pub fn last_read_mark(channel: &str, cx: &App) -> Option<String> {
    let b = cx.try_global::<Bars>()?;
    (b.opened.as_deref() == Some(channel))
        .then(|| b.last_read.clone())
        .flatten()
}

/// (lane chatfx) `CHAT_JUMP_END`: "Clear the last unread id".
pub fn clear_last_read_mark(cx: &mut App) {
    bars(cx).last_read = None;
}

/// The row of the chat's list where a message is (the chat's rows: the
/// start, a day line before each new day, the messages), for "jump to".
fn row_of(list: &ChannelMessages, target: &str) -> usize {
    let mut ix = usize::from(list.reached_start);
    let mut prev: Option<&str> = None;
    for id in list.by_id.keys() {
        let new_day = prev.is_none_or(|p| !time::same_day(p, id));
        if new_day && (prev.is_some() || list.reached_start) {
            if id.as_str() > target {
                return ix;
            }
            ix += 1;
        }
        if id.as_str() > target {
            return ix;
        }
        ix += 1;
        prev = Some(id);
    }
    ix
}

/// `floatingIndicator()` base: 13/20, weight 500, popover colours, 10 px
/// corners, a 120 ms fade in.
fn floating(id: impl Into<SharedString>, p: &Palette) -> gpui::Stateful<gpui::Div> {
    crate::ui::kit::hrow()
        .id(id.into())
        .relative()
        .min_h(px(36.))
        .gap(px(8.))
        .py(px(8.))
        .px(px(12.))
        .rounded(px(10.))
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.fg_primary)
        .bg(tokens::popover_bg())
        .border_1()
        .border_color(tokens::popover_border())
}

/// `JumpToBottom.tsx`: shown while the reader is away from the newest
/// message; says how many arrived meanwhile.
pub fn jump_to_bottom(
    state: &Entity<AppState>,
    channel: &str,
    list: &ListState,
    p: &Palette,
    cx: &mut App,
) -> Option<AnyElement> {
    let away = list.item_count() > 0
        && !list.is_following_tail()
        && list.is_scrolled_to_end() != Some(true);
    let newest = state
        .read(cx)
        .store
        .messages
        .get(channel)
        .and_then(|l| l.newest())
        .map(str::to_owned);
    let since = {
        let b = bars(cx);
        if !away {
            b.away.remove(channel);
            return None;
        }
        b.away
            .entry(channel.to_owned())
            .or_insert_with(|| newest.clone().unwrap_or_default())
            .clone()
    };
    let unseen = state
        .read(cx)
        .store
        .messages
        .get(channel)
        .map(|l| {
            l.by_id
                .range::<str, _>((Bound::Excluded(since.as_str()), Bound::Unbounded))
                .count()
        })
        .unwrap_or(0);
    let rtl = is_rtl();
    let words = if unseen > 0 {
        tf(
            "{0, plural, one {# new message} other {# new messages}}",
            &[(unseen as u64).into()],
        )
    } else {
        t("Viewing older messages").into_owned()
    };
    let hover = p.float_hover;
    let (st, ch, l) = (state.clone(), channel.to_owned(), list.clone());
    let still = crate::ui::kit::motion::reduced(cx);
    let bar = floating(SharedString::from(format!("jump-to-present:{channel}")), p)
        .mx(px(24.))
        .mb(px(-1.))
        .min_h(px(30.))
        .py(px(4.))
        .px(px(12.))
        .gap(px(12.))
        .rounded_tl(px(8.))
        .rounded_tr(px(8.))
        .rounded_bl(px(0.))
        .rounded_br(px(0.))
        .border_0()
        .border_t_1()
        .border_l_1()
        .border_r_1()
        .bg(p.boxed)
        .overflow_hidden()
        .whitespace_nowrap()
        .hover(move |d| d.bg(hover))
        .active(|d| d.opacity(0.85))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .font_weight(FontWeight::NORMAL)
                .text_color(p.fg_secondary)
                .when(rtl, |d| d.text_right())
                .child(words),
        )
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .child(t("Jump to present").into_owned()),
        )
        .child(icons::icon("caret-down", 16., p.fg_secondary))
        .on_click(move |_, _, cx| {
            // (lane routes) a history opened by a jump fetches the present again (ui/jump.rs)
            crate::ui::jump::to_present(&st, &ch, cx);
            l.set_follow_mode(gpui::FollowMode::Tail);
            l.scroll_to_end();
            bars(cx).away.remove(&ch);
            st.update(cx, |s, cx| s.ack_current(cx));
            cx.refresh_windows();
        });
    if still {
        return Some(bar.into_any_element());
    }
    // zFadeIn 120ms ease-out
    Some(
        bar.with_animation(
            SharedString::from(format!("jump-fade:{channel}")),
            Animation::new(Duration::from_millis(120))
                .with_easing(crate::ui::kit::motion::cubic_bezier(0., 0., 0.58, 1.)),
            |d, t| d.opacity(t),
        )
        .into_any_element(),
    )
}

/// `NewMessages.tsx`: the accent strip under the header, "New messages
/// since …", jump to the first unread message, or dismiss. Never shown with
/// the jump bar (one bar at a time). Floats over the top of the list.
pub fn new_messages(
    state: &Entity<AppState>,
    channel: &str,
    list: &ListState,
    p: &Palette,
    cx: &mut App,
) -> Option<AnyElement> {
    let last = {
        let b = bars(cx);
        if b.opened.as_deref() != Some(channel) {
            return None;
        }
        b.last_read.clone()?
    };
    // the newest message is your own: caught up
    {
        let s = state.read(cx);
        let newest_mine = s
            .store
            .messages
            .get(channel)
            .and_then(|l| l.by_id.values().next_back())
            .is_some_and(|m| Some(&m.author) == s.store.me.as_ref());
        if newest_mine {
            bars(cx).last_read = None;
            return None;
        }
    }
    let away = list.item_count() > 0
        && !list.is_following_tail()
        && list.is_scrolled_to_end() != Some(true);
    if away {
        return None;
    }
    let rtl = is_rtl();
    let on_accent = gpui::white();
    let since = time::from_now(time::ulid_ms(&last) / 1000);
    let words = tf("New messages since {0}", &[arg(since)]);
    let accent = tokens::accent_fill();
    let accent_hover = p.accent_hover;
    let (st, ch, l, target) = (
        state.clone(),
        channel.to_owned(),
        list.clone(),
        last.clone(),
    );
    let jump = crate::ui::kit::hrow()
        .id("new-messages-jump")
        .relative()
        .flex_1()
        .min_w_0()
        .self_stretch()
        .py(px(4.))
        .when(!rtl, |d| d.pl(px(14.)).pr(px(12.)))
        .when(rtl, |d| d.pr(px(14.)).pl(px(12.)))
        .gap(px(12.))
        .whitespace_nowrap()
        .active(|d| d.opacity(0.85))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .when(rtl, |d| d.text_right())
                .child(words),
        )
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(4.))
                .when(!rtl, |d| d.pl(px(12.)).border_l_1())
                .when(rtl, |d| d.pr(px(12.)).border_r_1())
                .border_color(on_accent.opacity(0.35))
                .child(t("Jump to the beginning").into_owned())
                .child(icons::icon("caret-up", 16., on_accent)),
        )
        .on_click(move |_, _, cx| {
            let ix = st
                .read(cx)
                .store
                .messages
                .get(&ch)
                .map(|m| row_of(m, &target))
                .unwrap_or(0);
            l.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: px(0.),
            });
            // (lane motion) the message jumped to flashes (zJumpFlash)
            let first = st.read(cx).store.messages.get(&ch).and_then(|m| {
                m.by_id
                    .keys()
                    .find(|id| id.as_str() > target.as_str())
                    .cloned()
            });
            if let Some(first) = first {
                crate::ui::kit::presence::flash(&first);
            }
            cx.refresh_windows();
        });
    let close_hover = on_accent.opacity(0.14);
    let close = crate::ui::kit::hrow()
        .id("new-messages-dismiss")
        .flex_none()
        .self_stretch()
        .justify_center()
        .min_w(px(36.))
        .px(px(10.))
        .hover(move |d| d.bg(close_hover))
        .active(|d| d.opacity(0.85))
        .child(icons::icon("x", 16., on_accent))
        .on_click(|_, _, cx| {
            bars(cx).last_read = None;
            cx.refresh_windows();
        });
    let strip = crate::ui::kit::hrow()
        .id("new-messages")
        .w_full()
        .min_h(px(30.))
        .overflow_hidden()
        .rounded_bl(px(8.))
        .rounded_br(px(8.))
        .bg(accent)
        .hover(move |d| d.bg(accent_hover))
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(on_accent)
        .font_family(cx.theme().font_family.clone())
        .child(jump)
        .child(close);
    // it comes down from under the header (zDropIn 220ms
    // cubic-bezier(0.2, 0, 0, 1))
    let strip = if crate::ui::kit::motion::reduced(cx) {
        strip.into_any_element()
    } else {
        strip
            .with_animation(
                SharedString::from(format!("new-messages-drop:{channel}")),
                Animation::new(Duration::from_millis(220))
                    .with_easing(crate::ui::kit::motion::cubic_bezier(0.2, 0., 0., 1.)),
                |d, t| d.mt(px(-30. * (1. - t))).opacity(t),
            )
            .into_any_element()
    };
    // `BelowFloatingHeader`: over the list, flush with the header
    Some(
        div()
            .relative()
            .w_full()
            .h(px(0.))
            .child(
                deferred(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(12.))
                        .right(px(12.))
                        .child(strip),
                )
                .with_priority(1),
            )
            .into_any_element(),
    )
}

use gpui::prelude::FluentBuilder as _;

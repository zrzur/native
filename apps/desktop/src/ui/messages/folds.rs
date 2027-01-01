//! `elements/BlockedMessage.tsx` and `elements/IgnoredMessage.tsx`, with
//! the folding of `Messages.tsx`: a run of messages from someone the reader
//! blocked shows as one "# blocked messages" row; a run from someone the
//! reader ignores shows as one "# ignored messages" row that shows or hides
//! them (`toggleIgnoredRun`).

use std::collections::HashSet;
use std::ops::Bound;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ListState, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::menus::icons;
use crate::ui::{is_rtl, tf};

/// What the chat draws for one message row.
pub enum Fold {
    /// the message as it is
    Message,
    /// nothing: the message is folded into a row above it
    Hide,
    /// this row in place of the message (the first of a folded run)
    Row(AnyElement),
    /// this row, then the message (the first of a run that is shown)
    Above(AnyElement),
}

/// The ignored runs the reader opened, by the id of their first message.
#[derive(Default)]
struct Shown(HashSet<String>);
impl gpui::Global for Shown {}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Blocked,
    Ignored,
}

fn kind_of(s: &AppState, m: &v0::Message, cx: &App) -> Kind {
    if m.system.is_some() || m.webhook.is_some() {
        return Kind::Plain;
    }
    if s.store
        .users
        .get(&m.author)
        .is_some_and(|u| u.relationship == v0::RelationshipStatus::Blocked)
    {
        Kind::Blocked
    } else if crate::ui::menus::prefs::is_ignored(cx, &m.author) {
        Kind::Ignored
    } else {
        Kind::Plain
    }
}

/// How the message `id` of `channel` shows. `list` is measured again when
/// an ignored run opens or closes.
pub fn fold(
    state: &Entity<AppState>,
    channel: &str,
    id: &str,
    list: &ListState,
    p: &Palette,
    cx: &App,
) -> Fold {
    let s = state.read(cx);
    let Some(msgs) = s.store.messages.get(channel) else {
        return Fold::Message;
    };
    let Some(m) = msgs.by_id.get(id) else {
        return Fold::Message;
    };
    let kind = kind_of(s, m, cx);
    if kind == Kind::Plain {
        return Fold::Message;
    }
    // the run: same kind of message right before and after
    let before = msgs
        .by_id
        .range::<str, _>((Bound::Unbounded, Bound::Excluded(id)))
        .next_back()
        .map(|(_, m)| kind_of(s, m, cx));
    let first = before != Some(kind);
    let run_id = if first {
        id.to_owned()
    } else {
        msgs.by_id
            .range::<str, _>((Bound::Unbounded, Bound::Excluded(id)))
            .rev()
            .take_while(|(_, m)| kind_of(s, m, cx) == kind)
            .last()
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| id.to_owned())
    };
    let shown = kind == Kind::Ignored
        && cx
            .try_global::<Shown>()
            .is_some_and(|g| g.0.contains(&run_id));
    if !first {
        return if shown { Fold::Message } else { Fold::Hide };
    }
    let count = msgs
        .by_id
        .range::<str, _>((Bound::Included(id), Bound::Unbounded))
        .take_while(|(_, m)| kind_of(s, m, cx) == kind)
        .count() as u64;
    match kind {
        Kind::Blocked => Fold::Row(blocked_message(count, p)),
        _ => {
            let row = ignored_message(&run_id, count, shown, list, p);
            if shown {
                Fold::Above(row)
            } else {
                Fold::Row(row)
            }
        }
    }
}

/// `BlockedMessage.tsx`: 12.8 px outline text, a close mark, 4/64 padding,
/// 8 px above.
pub fn blocked_message(count: u64, p: &Palette) -> AnyElement {
    let _rtl = is_rtl();
    crate::ui::kit::hrow()
        .mt(px(8.))
        .py(px(4.))
        .px(px(64.))
        .gap(px(6.))
        .rounded(px(10.))
        .text_size(px(12.8))
        .text_color(p.fg_muted)
        .hover(|d| d.bg(tokens::message_hover()))
        .child(icons::icon("x", 16., p.fg_muted))
        .child(crate::ui::dir_text::says(tf(
            "{0, plural, one {# blocked message} other {# blocked messages}}",
            &[count.into()],
        )))
        .into_any_element()
}

/// `IgnoredMessage.tsx`: the blocked row's look as a button, the count and
/// "Show" / "Hide" in the accent colour.
pub fn ignored_message(
    run: &str,
    count: u64,
    shown: bool,
    list: &ListState,
    p: &Palette,
) -> AnyElement {
    let _rtl = is_rtl();
    let (run, list) = (run.to_owned(), list.clone());
    crate::ui::kit::hrow()
        .id(SharedString::from(format!("ignored-run:{run}")))
        .w_full()
        .mt(px(8.))
        .py(px(4.))
        .px(px(64.))
        .gap(px(6.))
        .rounded(px(10.))
        .cursor_pointer()
        .text_size(px(12.8))
        .text_color(p.fg_muted)
        .hover(|d| d.bg(tokens::message_hover()))
        .child(icons::icon("eye-slash", 16., p.fg_muted))
        .child(crate::ui::dir_text::says(tf(
            "{0, plural, one {# ignored message} other {# ignored messages}}",
            &[count.into()],
        )))
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.accent_text)
                .child(if shown {
                    t("Hide").into_owned()
                } else {
                    t("Show").into_owned()
                }),
        )
        .on_click(move |_, _, cx| {
            if !cx.has_global::<Shown>() {
                cx.set_global(Shown::default());
            }
            let g = cx.global_mut::<Shown>();
            if !g.0.remove(&run) {
                g.0.insert(run.clone());
            }
            list.remeasure();
            cx.refresh_windows();
        })
        .into_any_element()
}

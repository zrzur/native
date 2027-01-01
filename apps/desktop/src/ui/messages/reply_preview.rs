//! `composition/MessageReplyPreview.tsx`: the strip above the message box
//! while replying, "Replying to", the message (`MessageReply` without its
//! elbow: a 14 px avatar, the name, the text cut at 128 characters), the
//! mention toggle ("@ On" / "@ Off", not for your own message) and the
//! dismiss mark.

use std::collections::HashSet;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use zrzur_i18n::t;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::avatar;
use crate::ui::is_rtl;
use crate::ui::menus::icons;

/// Replies whose author is not to be pinged (the toggle turned off).
#[derive(Default)]
struct Quiet(HashSet<String>);
impl gpui::Global for Quiet {}

/// Whether the reply to `message` pings its author (the `mention` sent).
pub fn mention(message: &str, cx: &App) -> bool {
    !cx.try_global::<Quiet>()
        .is_some_and(|q| q.0.contains(message))
}

pub fn toggle(message: &str, cx: &mut App) {
    if !cx.has_global::<Quiet>() {
        cx.set_global(Quiet::default());
    }
    let q = cx.global_mut::<Quiet>();
    if !q.0.remove(message) {
        q.0.insert(message.to_owned());
    }
    cx.refresh_windows();
}

/// The strip for a reply to `message` in `channel`; `dismiss` cancels it.
pub fn preview(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    p: &Palette,
    dismiss: impl Fn(&mut gpui::Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let _rtl = is_rtl();
    let server = s.store.channels.get(channel).and_then(|c| match c {
        zrzur_core::models::Channel::TextChannel { server, .. } => Some(server.clone()),
        _ => None,
    });
    let m = s
        .store
        .messages
        .get(channel)
        .and_then(|l| l.by_id.get(message));
    let me = s.store.me.clone().unwrap_or_default();
    let mine = m.is_some_and(|m| m.author == me);
    let on = mention(message, cx);
    // MessageReply (noDecorations)
    let reply: AnyElement = match m {
        None => div()
            .child(t("Message not loaded, click to jump").into_owned())
            .into_any_element(),
        Some(m)
            if s.store.users.get(&m.author).is_some_and(|u| {
                u.relationship == zrzur_core::models::RelationshipStatus::Blocked
            }) =>
        {
            div()
                .child(t("Blocked user").into_owned())
                .into_any_element()
        }
        Some(m) => {
            // `Message.username` / `Message.avatarURL`: masquerade, webhook, person
            let name = crate::ui::people::message_name(&s.store, m, server.as_deref());
            let pic = crate::ui::avatar::message_avatar(s, m, server.as_deref());
            // drawn as simple markdown, as the line above a reply
            let text = m.content.clone().unwrap_or_default();
            let text_el = (!text.trim().is_empty()).then(|| {
                let key = format!("preview>{message}");
                let ctx = crate::ui::markdown::Ctx {
                    store: &s.store,
                    server: server.as_deref(),
                    p,
                    key: &key,
                };
                crate::ui::markdown::reply_line(&ctx, &text)
            });
            let files = m.attachments.as_ref().filter(|a| !a.is_empty()).map(|a| {
                crate::ui::kit::hrow()
                    .flex_none()
                    .gap(px(4.))
                    .italic()
                    .child(icons::filled("file", 16., p.fg_secondary))
                    .child(if a.len() > 1 {
                        t("Sent multiple attachments").into_owned()
                    } else {
                        t("Sent an attachment").into_owned()
                    })
            });
            crate::ui::kit::hrow()
                .min_w_0()
                .gap(px(8.))
                .child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .gap(px(4.))
                        .child(avatar(pic, 14., p, None))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.fg_primary)
                                .child(if on && !mine {
                                    format!("@{name}")
                                } else {
                                    name
                                }),
                        ),
                )
                .children(files)
                .when_some(text_el, |d, el| {
                    d.child(div().min_w_0().h(px(20.)).overflow_hidden().child(el))
                })
                .into_any_element()
        }
    };
    let outline = p.fg_muted;
    let msg = message.to_owned();
    crate::ui::kit::hrow()
        .w_full()
        .min_h(px(36.))
        .mb(px(8.))
        .py(px(8.))
        .px(px(12.))
        .gap(px(8.))
        .rounded(px(10.))
        .bg(p.boxed)
        .border_1()
        .border_color(p.border_soft)
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(p.fg_secondary)
        .child(div().flex_none().child(t("Replying to").into_owned()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .max_h(px(20.))
                .overflow_hidden()
                .child(reply),
        )
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(15.))
                .when(!mine, |d| {
                    let color = if on { p.fg_secondary } else { outline };
                    d.child(
                        crate::ui::kit::hrow()
                            .id(SharedString::from(format!("reply-mention:{msg}")))
                            .gap(px(4.))
                            .cursor_pointer()
                            .text_color(color)
                            .hover(|d| d.opacity(0.85))
                            .child(icons::icon("at", 16., color))
                            .child(if on {
                                t("On").into_owned()
                            } else {
                                t("Off").into_owned()
                            })
                            .on_click({
                                let msg = msg.clone();
                                move |_, _, cx| toggle(&msg, cx)
                            }),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("reply-dismiss:{msg}")))
                        .cursor_pointer()
                        .hover(|d| d.opacity(0.85))
                        .child(icons::icon("x", 16., p.fg_secondary))
                        .on_click(move |_, window, cx| dismiss(window, cx)),
                ),
        )
        .into_any_element()
}
